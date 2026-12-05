//! 标准 WebDAV 客户端（兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud）。
use super::{
    apply_sync_bundle, decode_bundle_bytes, encode_bundle_gz, export_sync_bundle,
    resolve_existing_media_path, resolve_media_path, scan_media_manifest, SyncConfig, SyncManifest,
    SyncReport,
};
use crate::models::db::Db;
use reqwest::{Client, Method, StatusCode};
use std::path::Path;
use std::time::Duration;

fn build_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("kedai-sync/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

fn normalized_base(raw: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err("请先填写 WebDAV 地址".into());
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("WebDAV 地址必须以 http:// 或 https:// 开头".into());
    }
    Ok(url.to_string())
}

async fn ensure_dir(client: &Client, url: &str, user: &str, pass: &str) -> Result<(), String> {
    let mkcol = Method::from_bytes(b"MKCOL").map_err(|e| e.to_string())?;
    let mut req = client.request(mkcol, url);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("连接 WebDAV 目录失败: {e}"))?;
    let code = resp.status();
    // 201 创建成功，405/301/200/409 通常表示目录已存在
    if code.is_success()
        || code == StatusCode::METHOD_NOT_ALLOWED
        || code == StatusCode::MOVED_PERMANENTLY
        || code == StatusCode::CONFLICT
    {
        Ok(())
    } else if code == StatusCode::UNAUTHORIZED || code == StatusCode::FORBIDDEN {
        Err(format!("WebDAV 鉴权失败（HTTP {}），请检查账号或应用专用密码", code.as_u16()))
    } else {
        Err(format!("创建 WebDAV 目录失败（HTTP {}）", code.as_u16()))
    }
}

async fn get_bytes(client: &Client, url: &str, user: &str, pass: &str) -> Result<Option<Vec<u8>>, String> {
    let mut req = client.get(url);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req.send().await.map_err(|e| format!("拉取 WebDAV 文件失败: {e}"))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("拉取 WebDAV 文件返回 HTTP {}", resp.status().as_u16()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    Ok(Some(bytes.to_vec()))
}

async fn put_bytes(
    client: &Client,
    url: &str,
    user: &str,
    pass: &str,
    body: Vec<u8>,
    content_type: &str,
) -> Result<(), String> {
    let mut req = client.put(url).header("Content-Type", content_type).body(body);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req.send().await.map_err(|e| format!("上传 WebDAV 文件失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("上传 WebDAV 文件返回 HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

/// 探测 WebDAV 连通性与写入权限（不留垃圾文件）。
pub async fn test_webdav(cfg: &SyncConfig) -> Result<String, String> {
    let base = normalized_base(&cfg.webdav_url)?;
    let pass = cfg.decrypt_password()?;
    let client = build_client()?;
    ensure_dir(&client, &base, &cfg.webdav_username, &pass).await?;
    let probe_url = format!("{base}/.kedai-probe.txt");
    put_bytes(
        &client,
        &probe_url,
        &cfg.webdav_username,
        &pass,
        b"kedai-sync-ok".to_vec(),
        "text/plain",
    )
    .await?;
    let mut del = client.delete(&probe_url);
    if !cfg.webdav_username.is_empty() {
        del = del.basic_auth(&cfg.webdav_username, Some(&pass));
    }
    let _ = del.send().await;
    Ok("WebDAV 连接与读写权限验证通过".into())
}

/// 执行 WebDAV 增量同步（push / pull / both）。
pub async fn run_webdav_sync(
    db: &Db,
    data_dir: &Path,
    images_dir: &Path,
    cfg: &SyncConfig,
    direction: &str,
) -> Result<SyncReport, String> {
    let base = normalized_base(&cfg.webdav_url)?;
    let pass = cfg.decrypt_password()?;
    let client = build_client()?;
    let dir_mode = match direction {
        "push" | "pull" | "both" => direction,
        _ => "both",
    };

    ensure_dir(&client, &base, &cfg.webdav_username, &pass).await?;
    if cfg.sync_media {
        ensure_dir(&client, &format!("{base}/media"), &cfg.webdav_username, &pass).await?;
        ensure_dir(&client, &format!("{base}/media/avatars"), &cfg.webdav_username, &pass).await?;
        ensure_dir(&client, &format!("{base}/media/images"), &cfg.webdav_username, &pass).await?;
    }

    let manifest_url = format!("{base}/manifest.json");
    let bundle_url = format!("{base}/bundle.json.gz");
    let remote_manifest: SyncManifest = match get_bytes(&client, &manifest_url, &cfg.webdav_username, &pass).await? {
        Some(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        None => SyncManifest::default(),
    };

    let mut report = SyncReport {
        direction: dir_mode.to_string(),
        ..Default::default()
    };

    // 1. Pull / Merge 阶段（both 与 pull 执行）
    if dir_mode == "pull" || dir_mode == "both" {
        if let Some(bytes) = get_bytes(&client, &bundle_url, &cfg.webdav_username, &pass).await? {
            let remote_bundle = decode_bundle_bytes(&bytes)?;
            let merged = apply_sync_bundle(db, data_dir, &remote_bundle)?;
            report.characters_merged = merged.characters_merged;
            report.sessions_merged = merged.sessions_merged;
            report.messages_merged = merged.messages_merged;
            report.world_books_merged = merged.world_books_merged;
            report.configs_updated = merged.configs_updated;
            report.backup_created = merged.backup_created;
        }
        if cfg.sync_media {
            let local_manifest = scan_media_manifest(data_dir, images_dir, &cfg.device_name);
            for (rel, r_entry) in &remote_manifest.media {
                let need = local_manifest
                    .media
                    .get(rel)
                    .is_none_or(|l| l.sha256 != r_entry.sha256);
                if !need {
                    continue;
                }
                let Ok(dest) = resolve_media_path(data_dir, images_dir, rel) else {
                    continue;
                };
                if let Some(bytes) = get_bytes(&client, &format!("{base}/media/{rel}"), &cfg.webdav_username, &pass).await? {
                    if let Some(parent) = dest.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::write(&dest, &bytes).is_ok() {
                        report.media_downloaded += 1;
                    }
                }
            }
        }
    }

    // 2. Push 阶段（both 与 push 执行：上传合并后最新包与增量媒体）
    if dir_mode == "push" || dir_mode == "both" {
        let local_bundle = export_sync_bundle(db, data_dir, &cfg.device_name)?;
        let gz = encode_bundle_gz(&local_bundle)?;
        put_bytes(&client, &bundle_url, &cfg.webdav_username, &pass, gz, "application/gzip").await?;

        let local_manifest = scan_media_manifest(data_dir, images_dir, &cfg.device_name);
        if cfg.sync_media {
            for (rel, l_entry) in &local_manifest.media {
                let need = remote_manifest
                    .media
                    .get(rel)
                    .is_none_or(|r| r.sha256 != l_entry.sha256);
                if !need {
                    continue;
                }
                let Ok(src) = resolve_existing_media_path(data_dir, images_dir, rel) else {
                    continue;
                };
                if let Ok(bytes) = std::fs::read(&src) {
                    put_bytes(
                        &client,
                        &format!("{base}/media/{rel}"),
                        &cfg.webdav_username,
                        &pass,
                        bytes,
                        "application/octet-stream",
                    )
                    .await?;
                    report.media_uploaded += 1;
                }
            }
        }
        let m_bytes = serde_json::to_vec_pretty(&local_manifest).map_err(|e| e.to_string())?;
        put_bytes(&client, &manifest_url, &cfg.webdav_username, &pass, m_bytes, "application/json").await?;
    }

    report.summary = format!(
        "WebDAV（{}）完成：合并 {} 角色 / {} 会话 / {} 消息 / {} 配置，媒体上传 {} / 下载 {}",
        dir_mode,
        report.characters_merged,
        report.sessions_merged,
        report.messages_merged,
        report.configs_updated,
        report.media_uploaded,
        report.media_downloaded
    );
    Ok(report)
}
