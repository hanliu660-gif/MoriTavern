// Kedai 独立后端入口:Rust + axum + SQLite + SSE(命令行按需模式)
// 桌面/Android 场景请使用 src-tauri(Tauri 壳复用 mori_server::run_server)
use mori_server::config;

#[tokio::main]
async fn main() {
    mori_server::register_assets(mori_server::EmbeddedAssets {
        get_file: mori_assets::get_file,
        first_asset_path: mori_assets::first_asset_path,
        dist_hash: mori_assets::dist_hash,
        build_time: mori_assets::build_time,
    });

    let config = config::AppConfig::from_env();

    if let Some(url) = probe_existing(&config).await {
        tracing::info!(url = url.as_str(), "检测到已有 Kedai 服务在运行,直接退出");
        println!("[OK] Kedai 服务已在运行 → {url}");
        return;
    }

    if let Err(e) = mori_server::run_server(config).await {
        eprintln!("[错误] {e}");
        std::process::exit(1);
    }
}

/// 探测本机是否已有 Kedai 服务在跑(最多 3 次,间隔 500ms,响应体须含 ok:true)。
async fn probe_existing(config: &config::AppConfig) -> Option<String> {
    let url = format!("http://{}:{}/api/health", config.host, config.port);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(1200))
        .build()
        .ok()?;
    for attempt in 0..3 {
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(body) = resp.json::<serde_json::Value>().await {
                    if body.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                        return Some(url);
                    }
                }
            }
            // 未监听的本地端口会直接拒绝 TCP 连接。已有进程正在初始化、超时和
            // 其他错误仍按原策略重试。并发启动最终由 run_server 的 bind 裁决。
            Err(e) if e.is_connect() && local_refusal(&config.host, &e) => return None,
            _ => {}
        }
        if attempt < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }
    None
}

fn local_refusal(host: &str, error: &(dyn std::error::Error + 'static)) -> bool {
    if !host
        .parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
    {
        return false;
    }
    let mut cause = Some(error);
    while let Some(e) = cause {
        if e.downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::ConnectionRefused)
        {
            return true;
        }
        cause = e.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn only_definitive_local_refusal_skips_retry() {
        let refused = Error::from(ErrorKind::ConnectionRefused);
        assert!(local_refusal("127.0.0.1", &refused));
        assert!(local_refusal("::1", &refused));
        assert!(!local_refusal("0.0.0.0", &refused));
        for kind in [
            ErrorKind::TimedOut,
            ErrorKind::ConnectionReset,
            ErrorKind::Interrupted,
        ] {
            assert!(!local_refusal("127.0.0.1", &Error::from(kind)));
        }
    }
}
