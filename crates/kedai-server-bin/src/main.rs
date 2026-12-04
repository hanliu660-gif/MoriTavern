// Kedai 独立后端入口:Rust + axum + SQLite + SSE(命令行按需模式)
// 桌面/Android 场景请使用 src-tauri(Tauri 壳复用 kedai_server::run_server)
use kedai_server::config;

#[tokio::main]
async fn main() {
    kedai_server::register_assets(kedai_server::EmbeddedAssets {
        get_file: kedai_assets::get_file,
        first_asset_path: kedai_assets::first_asset_path,
        dist_hash: kedai_assets::dist_hash,
        build_time: kedai_assets::build_time,
    });

    let config = config::AppConfig::from_env();

    if let Some(url) = probe_existing(&config).await {
        tracing::info!(url = url.as_str(), "检测到已有 Kedai 服务在运行,直接退出");
        println!("[OK] Kedai 服务已在运行 → {url}");
        return;
    }

    if let Err(e) = kedai_server::run_server(config).await {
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
    for _ in 0..3 {
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(body) = resp.json::<serde_json::Value>().await {
                    if body.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                        return Some(url);
                    }
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    None
}
