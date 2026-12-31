use super::*;
use mori_test_support::TempDataDir;
use std::time::Duration;
use tokio::sync::oneshot;

fn isolated_config(dir: &TempDataDir) -> config::AppConfig {
    config::AppConfig {
        host: "127.0.0.1".into(),
        port: 0,
        log_dir: dir.path().join("logs"),
        data_dir: dir.path().join("data"),
        ..config::test_config()
    }
}

#[tokio::test]
async fn a_busy_port_does_not_open_the_library_or_announce_readiness() {
    let dir = TempDataDir::new("busy-reader");
    let mut config = isolated_config(&dir);
    let data = config.data_dir.clone();
    let busy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    config.port = busy.local_addr().unwrap().port();
    let (tx, rx) = oneshot::channel();
    let result = run_server_with_ready(config, Some(tx)).await;
    assert!(result.is_err());
    assert!(rx.await.is_err());
    assert!(!data.join("kedai.db").exists());
    assert!(busy.local_addr().is_ok());
}

#[tokio::test]
async fn requested_libraries_must_open_before_readiness() {
    let dir = TempDataDir::new("blocked-library");
    let config = isolated_config(&dir);
    std::fs::write(&config.data_dir, b"keep this file").unwrap();
    let (tx, rx) = oneshot::channel();
    let result = run_server_with_ready(config.clone(), Some(tx)).await;
    assert!(result.is_err());
    assert!(rx.await.is_err());
    assert_eq!(std::fs::read(config.data_dir).unwrap(), b"keep this file");
}

#[tokio::test]
async fn reported_dynamic_port_serves_the_initialized_database() {
    let dir = TempDataDir::new("live-library");
    let config = isolated_config(&dir);
    let (tx, rx) = oneshot::channel();
    let server = tokio::spawn(run_server_with_ready(config.clone(), Some(tx)));
    let (port, opened) = tokio::time::timeout(Duration::from_secs(15), rx)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(port, 0);
    assert_eq!(opened, config.data_dir);
    assert!(config.data_dir.join("kedai.db").is_file());
    let body: serde_json::Value = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(6))
        .build()
        .unwrap()
        .get(format!("http://127.0.0.1:{port}/api/health"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(body["dependencies"]["db"], "ok");
    assert_eq!(body["data_dir"], config.data_dir.to_string_lossy().as_ref());
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}
