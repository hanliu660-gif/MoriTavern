//! MoriTavern 零知识端到端加密（E2EE）多端同步服务端入口与管理员 CLI。
//!
//! 用法：
//! - `mori-sync-server` / `mori-sync-server serve`：启动 HTTP 同步服务
//! - `mori-sync-server invite [--quota 100M] [--uses 1] [--note "亲友码"] [--code CUSTOM]`
//! - `mori-sync-server invites`：列出所有邀请码及剩余次数
//! - `mori-sync-server quota <username> <size 如 500M / 1G>`：在线调整账号配额
//! - `mori-sync-server users`：查看账号空间占用（零明文用户数据）
//! - `mori-sync-server delete-user <username>`：注销账号并删除对应密文块

mod app;
mod crypto;
mod db;

use crate::app::{build_router, AppState, ServerConfig};
use crate::crypto::{generate_invite_code, load_or_create_secret};
use crate::db::SyncStore;
use std::path::PathBuf;
use std::sync::Arc;

fn data_dir_from_env() -> PathBuf {
    std::env::var("MORI_SYNC_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/data"))
}

fn parse_size_bytes(raw: &str) -> Result<u64, String> {
    let s = raw.trim().to_ascii_uppercase();
    if let Some(num) = s.strip_suffix("GB").or_else(|| s.strip_suffix('G')) {
        let v: f64 = num.trim().parse().map_err(|_| format!("无效大小: {raw}"))?;
        return Ok((v * 1024.0 * 1024.0 * 1024.0).max(1.0) as u64);
    }
    if let Some(num) = s.strip_suffix("MB").or_else(|| s.strip_suffix('M')) {
        let v: f64 = num.trim().parse().map_err(|_| format!("无效大小: {raw}"))?;
        return Ok((v * 1024.0 * 1024.0).max(1.0) as u64);
    }
    if let Some(num) = s.strip_suffix("KB").or_else(|| s.strip_suffix('K')) {
        let v: f64 = num.trim().parse().map_err(|_| format!("无效大小: {raw}"))?;
        return Ok((v * 1024.0).max(1.0) as u64);
    }
    s.parse::<u64>().map_err(|_| format!("无效大小: {raw}"))
}

fn human_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn run_cli(args: &[String]) -> Result<(), String> {
    let data_dir = data_dir_from_env();
    let store = SyncStore::open(&data_dir)?;
    let cfg = ServerConfig::from_env();

    match args[0].as_str() {
        "invite" => {
            let mut quota = cfg.default_quota_bytes;
            let mut uses: i64 = 1;
            let mut note = String::new();
            let mut custom_code: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--quota" | "-q" => {
                        i += 1;
                        let val = args.get(i).ok_or("--quota 缺少参数")?;
                        quota = parse_size_bytes(val)?;
                    }
                    "--uses" | "-u" => {
                        i += 1;
                        let val = args.get(i).ok_or("--uses 缺少参数")?;
                        uses = val.parse::<i64>().map_err(|_| "无效使用次数")?;
                    }
                    "--note" | "-n" => {
                        i += 1;
                        note = args.get(i).ok_or("--note 缺少参数")?.clone();
                    }
                    "--code" | "-c" => {
                        i += 1;
                        custom_code = Some(args.get(i).ok_or("--code 缺少参数")?.trim().to_string());
                    }
                    other => return Err(format!("未知参数: {other}")),
                }
                i += 1;
            }
            let code = match custom_code {
                Some(c) if !c.is_empty() => c,
                _ => generate_invite_code()?,
            };
            let inv = store.create_invite(&code, quota, uses.max(1), &note)?;
            println!(
                "已生成邀请码: {}  |  配额: {}  |  可用次数: {}  |  备注: {}",
                inv.code,
                human_bytes(inv.quota_bytes),
                inv.uses_left,
                if inv.note.is_empty() { "-" } else { &inv.note }
            );
            Ok(())
        }
        "invites" => {
            let list = store.list_invites()?;
            if list.is_empty() {
                println!("暂无邀请码");
            } else {
                println!("{:<22} {:<10} {:<10} 备注", "邀请码", "配额", "剩余/总次");
                for inv in list {
                    println!(
                        "{:<22} {:<10} {:<10} {}",
                        inv.code,
                        human_bytes(inv.quota_bytes),
                        format!("{}/{}", inv.uses_left, inv.max_uses),
                        inv.note
                    );
                }
            }
            Ok(())
        }
        "quota" => {
            let username = args.get(1).ok_or("用法: quota <username> <size 如 500M>")?;
            let size_str = args.get(2).ok_or("用法: quota <username> <size 如 500M>")?;
            let bytes = parse_size_bytes(size_str)?;
            if store.set_user_quota(username, bytes)? {
                println!("已更新用户 {username} 配额为 {}", human_bytes(bytes));
                Ok(())
            } else {
                Err(format!("未找到用户: {username}"))
            }
        }
        "users" => {
            let users = store.list_users()?;
            let total = store.total_storage_bytes()?;
            println!(
                "总用户数: {}  |  全站总占用: {} / {}",
                users.len(),
                human_bytes(total),
                human_bytes(cfg.max_total_bytes)
            );
            if !users.is_empty() {
                println!(
                    "{:<20} {:<12} {:<12} {:<8} {:<20} 创建时间",
                    "用户名", "已用", "配额", "版本", "最近更新"
                );
                for u in users {
                    println!(
                        "{:<20} {:<12} {:<12} {:<8} {:<20} {}",
                        u.username,
                        human_bytes(u.snapshot_bytes + u.media_bytes),
                        human_bytes(u.quota_bytes),
                        format!("r{}", u.current_rev),
                        u.updated_at,
                        u.created_at
                    );
                }
            }
            Ok(())
        }
        "delete-user" => {
            let username = args.get(1).ok_or("用法: delete-user <username>")?;
            if store.delete_user(username)? {
                println!("已注销用户 {username} 并清理其全部密文数据");
                Ok(())
            } else {
                Err(format!("未找到用户: {username}"))
            }
        }
        other => Err(format!(
            "未知子命令: {other}（支持: serve | invite | invites | quota | users | delete-user）"
        )),
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() && args[0] != "serve" {
        if let Err(e) = run_cli(&args) {
            eprintln!("错误: {e}");
            std::process::exit(1);
        }
        return;
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mori_sync_server=info".into()),
        )
        .init();

    let data_dir = data_dir_from_env();
    let cfg = ServerConfig::from_env();
    let bind_addr = std::env::var("MORI_SYNC_BIND").unwrap_or_else(|_| "0.0.0.0:8787".to_string());

    let store = SyncStore::open(&data_dir).expect("初始化 SyncStore 失败");
    let jwt_secret = load_or_create_secret(&data_dir).expect("初始化 jwt.secret 失败");

    tracing::info!(
        data_dir = %store.data_dir().display(),
        bind = %bind_addr,
        register_mode = cfg.register_mode.as_str(),
        default_quota_mb = cfg.default_quota_bytes / (1024 * 1024),
        max_total_gb = cfg.max_total_bytes / (1024 * 1024 * 1024),
        "MoriTavern 零知识 E2EE 同步服务端启动"
    );

    let state = Arc::new(AppState::new(store, jwt_secret, cfg));
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .expect("绑定监听地址失败");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("HTTP 服务运行异常");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
