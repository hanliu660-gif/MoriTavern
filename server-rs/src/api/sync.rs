//! 多端增量同步 HTTP 接口（Phase 2.2：局域网直连配对 + 标准 WebDAV）。
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{err_with_code, validation, ErrorCode};
use crate::services::sync_service::{
    self, decode_bundle_bytes, detect_lan_ipv4_candidates, discover_lan_peers, encode_bundle_gz,
    export_sync_bundle, normalize_http_url, prune_orphan_media, resolve_existing_media_path,
    resolve_media_path, scan_media_manifest, spawn_lan_discovery_responder, LanHostHandle,
    SyncManifest, SyncReport, UpdateSyncConfigInput,
};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

const PAIR_HEADER: &str = "x-kedai-pair-code";
const SYNC_MODE_HEADER: &str = "x-kedai-sync-mode";
const MAX_SYNC_BODY_BYTES: usize = 64 * 1024 * 1024;

/// 同步合并落盘后刷新内存中的便携配置服务，确保用户无需重启即可看到最新面具/规则。
fn reload_memory_configs(state: &AppState) {
    let dir = state.config.data_dir.clone();
    if let Ok(mut s) = state.user_persona.lock() {
        *s = crate::services::user_persona_service::UserPersonaService::new(dir.clone());
    }
    if let Ok(mut s) = state.route_guard.lock() {
        *s = crate::services::route_guard_service::RouteGuardService::new(dir.clone());
    }
    if let Ok(mut s) = state.prompt_inject.lock() {
        *s = crate::services::prompt_inject_service::PromptInjectService::new(dir.clone());
    }
    if let Ok(mut s) = state.regex.lock() {
        *s = crate::services::regex_service::RegexScriptService::new(dir.clone());
    }
    if let Ok(mut s) = state.group_chat.lock() {
        *s = crate::services::group_chat_service::GroupChatService::load(&dir);
    }
}

pub async fn get_config(State(state): State<Arc<AppState>>) -> Response {
    let (config, lan) = {
        let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = svc.config().to_view();
        let lan = svc.lan_status();
        (cfg, lan)
    };
    Json(json!({ "ok": true, "config": config, "lan": lan })).into_response()
}

pub async fn update_config(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<UpdateSyncConfigInput>,
) -> Response {
    let res = {
        let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
        svc.update_config(body)
    };
    match res {
        Ok(config) => Json(json!({ "ok": true, "config": config })).into_response(),
        Err(e) => validation(e),
    }
}

pub async fn test_webdav(State(state): State<Arc<AppState>>) -> Response {
    let cfg = {
        state
            .sync
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config()
            .clone()
    };
    match sync_service::webdav::test_webdav(&cfg).await {
        Ok(message) => Json(json!({ "ok": true, "message": message })).into_response(),
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

#[derive(Debug, Deserialize)]
pub struct RunSyncBody {
    #[serde(default = "default_both")]
    pub direction: String,
    #[serde(default = "default_merge")]
    pub mode: String,
}

fn default_both() -> String {
    "both".to_string()
}

fn default_merge() -> String {
    "merge".to_string()
}

pub async fn run_webdav(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<RunSyncBody>,
) -> Response {
    let cfg = {
        state
            .sync
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config()
            .clone()
    };
    let db = state.db.clone();
    let dir = state.config.data_dir.clone();
    let images_dir = state.config.images_dir.clone();
    match sync_service::webdav::run_webdav_sync(
        &db,
        &dir,
        &images_dir,
        &cfg,
        &body.direction,
        &body.mode,
    )
    .await
    {
        Ok(report) => {
            if report.configs_updated > 0 {
                reload_memory_configs(&state);
            }
            if let Ok(mut svc) = state.sync.lock() {
                svc.record_sync_result(report.summary.clone());
            }
            Json(json!({ "ok": true, "report": report })).into_response()
        }
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

// ===== 零知识 E2EE 自建云账号同步接口 =====

#[derive(Debug, Deserialize)]
pub struct CloudInfoQuery {
    #[serde(default)]
    pub cloud_url: Option<String>,
}

pub async fn cloud_info(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<CloudInfoQuery>,
) -> Response {
    let url = q
        .cloud_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            state
                .sync
                .lock()
                .map(|s| s.config().cloud_url.clone())
                .unwrap_or_default()
        });
    match sync_service::cloud::fetch_cloud_info(&url).await {
        Ok(info) => Json(json!({ "ok": true, "info": info })).into_response(),
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

#[derive(Debug, Deserialize)]
pub struct CloudRegisterBody {
    pub cloud_url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub invite_code: Option<String>,
}

pub async fn cloud_register(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CloudRegisterBody>,
) -> Response {
    match sync_service::cloud::register_cloud(
        &body.cloud_url,
        &body.username,
        &body.password,
        body.invite_code.as_deref(),
    )
    .await
    {
        Ok(outcome) => {
            let cfg_res = {
                let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
                svc.save_cloud_session(
                    outcome.cloud_url.clone(),
                    outcome.user_id.clone(),
                    outcome.username.clone(),
                    &outcome.access_token,
                    &outcome.vault_key,
                    outcome.rev,
                )
            };
            match cfg_res {
                Ok(config) => Json(json!({
                    "ok": true,
                    "config": config,
                    "recovery_key": outcome.recovery_key,
                    "quota": {
                        "quota_bytes": outcome.quota_bytes,
                        "used_bytes": outcome.used_bytes,
                        "snapshot_bytes": outcome.snapshot_bytes,
                        "media_bytes": outcome.media_bytes,
                        "rev": outcome.rev,
                    }
                }))
                .into_response(),
                Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        Err(e) => validation(e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CloudLoginBody {
    pub cloud_url: String,
    pub username: String,
    pub password: String,
}

pub async fn cloud_login(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CloudLoginBody>,
) -> Response {
    match sync_service::cloud::login_cloud(&body.cloud_url, &body.username, &body.password).await {
        Ok(outcome) => {
            let cfg_res = {
                let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
                svc.save_cloud_session(
                    outcome.cloud_url.clone(),
                    outcome.user_id.clone(),
                    outcome.username.clone(),
                    &outcome.access_token,
                    &outcome.vault_key,
                    outcome.rev,
                )
            };
            match cfg_res {
                Ok(config) => Json(json!({
                    "ok": true,
                    "config": config,
                    "quota": {
                        "quota_bytes": outcome.quota_bytes,
                        "used_bytes": outcome.used_bytes,
                        "snapshot_bytes": outcome.snapshot_bytes,
                        "media_bytes": outcome.media_bytes,
                        "rev": outcome.rev,
                    }
                }))
                .into_response(),
                Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        Err(e) => validation(e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CloudRecoverBody {
    pub cloud_url: String,
    pub username: String,
    pub recovery_key: String,
    pub new_password: String,
}

pub async fn cloud_recover(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CloudRecoverBody>,
) -> Response {
    match sync_service::cloud::recover_cloud(
        &body.cloud_url,
        &body.username,
        &body.recovery_key,
        &body.new_password,
    )
    .await
    {
        Ok(outcome) => {
            let cfg_res = {
                let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
                svc.save_cloud_session(
                    outcome.cloud_url.clone(),
                    outcome.user_id.clone(),
                    outcome.username.clone(),
                    &outcome.access_token,
                    &outcome.vault_key,
                    outcome.rev,
                )
            };
            match cfg_res {
                Ok(config) => Json(json!({
                    "ok": true,
                    "config": config,
                    "quota": {
                        "quota_bytes": outcome.quota_bytes,
                        "used_bytes": outcome.used_bytes,
                        "snapshot_bytes": outcome.snapshot_bytes,
                        "media_bytes": outcome.media_bytes,
                        "rev": outcome.rev,
                    }
                }))
                .into_response(),
                Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        Err(e) => validation(e),
    }
}

pub async fn cloud_logout(State(state): State<Arc<AppState>>) -> Response {
    let res = {
        let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
        svc.clear_cloud_session()
    };
    match res {
        Ok(config) => Json(json!({ "ok": true, "config": config })).into_response(),
        Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

pub async fn cloud_meta(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state
        .sync
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .config()
        .clone();
    match sync_service::cloud::get_cloud_meta(&cfg).await {
        Ok(meta) => Json(json!({ "ok": true, "meta": meta })).into_response(),
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

pub async fn cloud_clear_media(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state
        .sync
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .config()
        .clone();
    match sync_service::cloud::clear_cloud_media(&cfg).await {
        Ok(res) => Json(json!({ "ok": true, "result": res })).into_response(),
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

pub async fn cloud_run(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<RunSyncBody>,
) -> Response {
    let cfg = state
        .sync
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .config()
        .clone();
    let db = state.db.clone();
    let dir = state.config.data_dir.clone();
    let images_dir = state.config.images_dir.clone();
    match sync_service::cloud::run_cloud_sync(
        &db,
        &dir,
        &images_dir,
        &cfg,
        &body.direction,
        &body.mode,
    )
    .await
    {
        Ok((report, new_rev, meta)) => {
            if report.configs_updated > 0 || body.mode == "mirror" {
                reload_memory_configs(&state);
            }
            if let Ok(mut svc) = state.sync.lock() {
                svc.update_cloud_rev(new_rev);
                svc.record_sync_result(report.summary.clone());
            }
            Json(json!({ "ok": true, "report": report, "meta": meta })).into_response()
        }
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

// ===== 局域网直连同步（临时 10 分钟配对服务器 + 对端增量同步客户端） =====

#[derive(Clone)]
struct LanPeerState {
    app: Arc<AppState>,
    pair_code: String,
}

fn verify_pair(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get(PAIR_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .is_some_and(|got| {
            got.len() == expected.len()
                && got
                    .bytes()
                    .zip(expected.bytes())
                    .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                    == 0
        })
}

async fn lan_manifest(State(st): State<LanPeerState>, headers: HeaderMap) -> Response {
    if !verify_pair(&headers, &st.pair_code) {
        return (StatusCode::UNAUTHORIZED, "配对码错误").into_response();
    }
    let device_name = st
        .app
        .sync
        .lock()
        .map(|s| s.config().device_name.clone())
        .unwrap_or_else(|_| "Kedai".into());
    let manifest = scan_media_manifest(
        &st.app.config.data_dir,
        &st.app.config.images_dir,
        &device_name,
    );
    Json(manifest).into_response()
}

async fn lan_get_bundle(State(st): State<LanPeerState>, headers: HeaderMap) -> Response {
    if !verify_pair(&headers, &st.pair_code) {
        return (StatusCode::UNAUTHORIZED, "配对码错误").into_response();
    }
    let device_name = st
        .app
        .sync
        .lock()
        .map(|s| s.config().device_name.clone())
        .unwrap_or_else(|_| "Kedai".into());
    match export_sync_bundle(&st.app.db, &st.app.config.data_dir, &device_name)
        .and_then(|b| encode_bundle_gz(&b))
    {
        Ok(gz) => ([(axum::http::header::CONTENT_TYPE, "application/gzip")], gz).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn lan_post_bundle(
    State(st): State<LanPeerState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !verify_pair(&headers, &st.pair_code) {
        return (StatusCode::UNAUTHORIZED, "配对码错误").into_response();
    }
    let bundle = match decode_bundle_bytes(&body) {
        Ok(b) => b,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    let is_mirror = headers
        .get(SYNC_MODE_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("mirror"));
    let apply_res = if is_mirror {
        sync_service::apply_sync_bundle_mirror(&st.app.db, &st.app.config.data_dir, &bundle)
    } else {
        sync_service::apply_sync_bundle(&st.app.db, &st.app.config.data_dir, &bundle)
    };
    match apply_res {
        Ok(report) => {
            if report.configs_updated > 0 || is_mirror {
                reload_memory_configs(&st.app);
            }
            if let Ok(mut svc) = st.app.sync.lock() {
                let msg = if is_mirror {
                    format!(
                        "局域网镜像接收：对齐 {} 角色 / {} 会话，清理 {} 角色 / {} 会话 / {} 世界书",
                        report.characters_merged,
                        report.sessions_merged,
                        report.characters_deleted,
                        report.sessions_deleted,
                        report.world_books_deleted
                    )
                } else {
                    format!(
                        "局域网接收合并：{} 角色 / {} 会话 / {} 消息",
                        report.characters_merged, report.sessions_merged, report.messages_merged
                    )
                };
                svc.record_sync_result(msg);
            }
            Json(json!({ "ok": true, "report": report })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn lan_get_media(
    State(st): State<LanPeerState>,
    headers: HeaderMap,
    AxumPath((folder, file)): AxumPath<(String, String)>,
) -> Response {
    if !verify_pair(&headers, &st.pair_code) {
        return (StatusCode::UNAUTHORIZED, "配对码错误").into_response();
    }
    let rel = format!("{folder}/{file}");
    let Ok(path) =
        resolve_existing_media_path(&st.app.config.data_dir, &st.app.config.images_dir, &rel)
    else {
        return (StatusCode::BAD_REQUEST, "非法路径").into_response();
    };
    match tokio::fs::read(&path).await {
        Ok(bytes) => bytes.into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "不存在").into_response(),
    }
}

async fn lan_put_media(
    State(st): State<LanPeerState>,
    headers: HeaderMap,
    AxumPath((folder, file)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    if !verify_pair(&headers, &st.pair_code) {
        return (StatusCode::UNAUTHORIZED, "配对码错误").into_response();
    }
    let rel = format!("{folder}/{file}");
    let Ok(path) = resolve_media_path(&st.app.config.data_dir, &st.app.config.images_dir, &rel)
    else {
        return (StatusCode::BAD_REQUEST, "非法路径").into_response();
    };
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    match tokio::fs::write(&path, &body).await {
        Ok(()) => (StatusCode::OK, "ok").into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn lan_delete_media(
    State(st): State<LanPeerState>,
    headers: HeaderMap,
    AxumPath((folder, file)): AxumPath<(String, String)>,
) -> Response {
    if !verify_pair(&headers, &st.pair_code) {
        return (StatusCode::UNAUTHORIZED, "配对码错误").into_response();
    }
    let rel = format!("{folder}/{file}");
    let Ok(path) =
        resolve_existing_media_path(&st.app.config.data_dir, &st.app.config.images_dir, &rel)
    else {
        return (StatusCode::NOT_FOUND, "不存在").into_response();
    };
    match tokio::fs::remove_file(&path).await {
        Ok(()) => (StatusCode::OK, "deleted").into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "不存在").into_response(),
    }
}

fn generate_pair_code() -> String {
    let raw = uuid::Uuid::new_v4().as_u128();
    let num = (raw % 900_000) + 100_000;
    format!("{num:06}")
}

/// POST /api/sync/lan/start：在本机启动临时局域网同步主机（10 分钟自动关闭，6 位一次性配对码，并开启 UDP 局域网自动发现）。
pub async fn start_lan_host(State(state): State<Arc<AppState>>) -> Response {
    let listener = match tokio::net::TcpListener::bind("0.0.0.0:0").await {
        Ok(l) => l,
        Err(e) => {
            return err_with_code(
                ErrorCode::Internal,
                format!("无法启动局域网监听: {e}"),
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let ips = detect_lan_ipv4_candidates();
    let lan_urls: Vec<String> = ips.iter().map(|ip| format!("http://{ip}:{port}")).collect();
    let lan_url = lan_urls
        .first()
        .cloned()
        .unwrap_or_else(|| format!("http://127.0.0.1:{port}"));
    let host_id = uuid::Uuid::new_v4().to_string();
    let device_name = state
        .sync
        .lock()
        .map(|s| s.config().device_name.clone())
        .unwrap_or_else(|_| "Kedai".into());
    let pair_code = generate_pair_code();
    let expires_at = (chrono::Utc::now() + chrono::Duration::minutes(10)).to_rfc3339();
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);

    // 同步开启局域网 UDP 自动发现应答（不广播配对码），让手机/另一台电脑免输 IP 直接搜到本机
    spawn_lan_discovery_responder(host_id.clone(), device_name, port, shutdown_tx.subscribe());

    let peer_state = LanPeerState {
        app: state.clone(),
        pair_code: pair_code.clone(),
    };
    let router = Router::new()
        .route("/sync/manifest", get(lan_manifest))
        .route("/sync/bundle", get(lan_get_bundle).post(lan_post_bundle))
        .route(
            "/sync/media/{folder}/{file}",
            get(lan_get_media)
                .put(lan_put_media)
                .delete(lan_delete_media),
        )
        .layer(DefaultBodyLimit::max(MAX_SYNC_BODY_BYTES))
        .with_state(peer_state);

    tokio::spawn(async move {
        let server = axum::serve(listener, router).with_graceful_shutdown(async move {
            tokio::select! {
                _ = async {
                    while shutdown_rx.changed().await.is_ok() {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                } => {}
                _ = tokio::time::sleep(Duration::from_secs(600)) => {}
            }
        });
        let _ = server.await;
    });

    let status = {
        let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
        svc.set_lan_host(LanHostHandle {
            host_id,
            lan_url,
            lan_urls,
            pair_code,
            expires_at,
            shutdown: Some(shutdown_tx),
        })
    };
    Json(json!({ "ok": true, "lan": status })).into_response()
}

pub async fn stop_lan_host(State(state): State<Arc<AppState>>) -> Response {
    let status = {
        let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
        svc.stop_lan_host();
        svc.lan_status()
    };
    Json(json!({ "ok": true, "lan": status })).into_response()
}

/// GET /api/sync/lan/discover：扫描同一局域网内已开启同步主机的 Kedai 设备。
pub async fn discover_lan(State(state): State<Arc<AppState>>) -> Response {
    let self_id = state.sync.lock().ok().and_then(|s| s.active_lan_host_id());
    let peers = discover_lan_peers(self_id.as_deref(), 1550).await;
    Json(json!({ "ok": true, "peers": peers })).into_response()
}

#[derive(Debug, Deserialize)]
pub struct LanSyncRequest {
    pub lan_url: String,
    pub pair_code: String,
    #[serde(default = "default_both")]
    pub direction: String,
    #[serde(default = "default_merge")]
    pub mode: String,
    #[serde(default = "default_true_flag")]
    pub sync_media: bool,
}

fn default_true_flag() -> bool {
    true
}

/// POST /api/sync/lan/sync：作为客户端连接局域网主机，执行增量双向/单向同步或单向镜像同步。
pub async fn run_lan_sync(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<LanSyncRequest>,
) -> Response {
    let base = match normalize_http_url(&body.lan_url) {
        Ok(u) => u,
        Err(msg) => return validation(msg),
    };
    let code = body.pair_code.trim().to_string();
    if code.len() != 6 {
        return validation("请填写 6 位数字配对码");
    }
    let sync_mode = if body.mode == "mirror" {
        "mirror"
    } else {
        "merge"
    };
    let dir_mode = match body.direction.as_str() {
        "push" | "pull" | "both" => body.direction.as_str(),
        _ => "both",
    };
    if sync_mode == "mirror" && dir_mode == "both" {
        return validation("镜像模式仅支持单向「镜像推送」或「镜像拉取」，请明确选择方向");
    }

    let client = match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return err_with_code(
                ErrorCode::Internal,
                e.to_string(),
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    };

    // 1. 拉取主机媒体清单（同时校验配对码）
    let remote_manifest: SyncManifest = match client
        .get(format!("{base}/sync/manifest"))
        .header(PAIR_HEADER, &code)
        .send()
        .await
    {
        Ok(r) if r.status() == StatusCode::UNAUTHORIZED => {
            return err_with_code(
                ErrorCode::Validation,
                "配对码不正确或主机已关闭",
                StatusCode::UNAUTHORIZED,
            );
        }
        Ok(r) if r.status().is_success() => match r.json::<SyncManifest>().await {
            Ok(m) => m,
            Err(e) => {
                return err_with_code(
                    ErrorCode::Upstream,
                    format!("解析主机清单失败: {e}"),
                    StatusCode::BAD_GATEWAY,
                )
            }
        },
        Ok(r) => {
            return err_with_code(
                ErrorCode::Upstream,
                format!("连接主机失败（HTTP {}）", r.status().as_u16()),
                StatusCode::BAD_GATEWAY,
            );
        }
        Err(e) => {
            return err_with_code(
                ErrorCode::Upstream,
                format!("无法连接局域网主机（若电脑端被 Windows 防火墙拦截，可在手机端开启同步主机并改由电脑一键双向同步，或在防火墙放行 MoriTavern.exe）: {e}"),
                StatusCode::BAD_GATEWAY,
            );
        }
    };

    let device_name = state
        .sync
        .lock()
        .map(|s| s.config().device_name.clone())
        .unwrap_or_else(|_| "Kedai".into());
    let data_dir = state.config.data_dir.clone();
    let images_dir = state.config.images_dir.clone();
    let mut report = SyncReport {
        direction: dir_mode.to_string(),
        mode: sync_mode.to_string(),
        ..Default::default()
    };

    // 2. Pull（merge 或 mirror pull）
    if dir_mode == "pull" || dir_mode == "both" {
        match client
            .get(format!("{base}/sync/bundle"))
            .header(PAIR_HEADER, &code)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                let bytes = match r.bytes().await {
                    Ok(b) => b,
                    Err(e) => {
                        return err_with_code(
                            ErrorCode::Upstream,
                            e.to_string(),
                            StatusCode::BAD_GATEWAY,
                        )
                    }
                };
                match decode_bundle_bytes(&bytes).and_then(|b| {
                    if sync_mode == "mirror" {
                        sync_service::apply_sync_bundle_mirror(&state.db, &data_dir, &b)
                    } else {
                        sync_service::apply_sync_bundle(&state.db, &data_dir, &b)
                    }
                }) {
                    Ok(applied) => {
                        report.characters_merged = applied.characters_merged;
                        report.sessions_merged = applied.sessions_merged;
                        report.messages_merged = applied.messages_merged;
                        report.world_books_merged = applied.world_books_merged;
                        report.configs_updated = applied.configs_updated;
                        report.characters_deleted = applied.characters_deleted;
                        report.sessions_deleted = applied.sessions_deleted;
                        report.world_books_deleted = applied.world_books_deleted;
                        report.backup_created = applied.backup_created;
                        report.backup_path = applied.backup_path;
                        if applied.configs_updated > 0 || sync_mode == "mirror" {
                            reload_memory_configs(&state);
                        }
                    }
                    Err(e) => {
                        return err_with_code(
                            ErrorCode::Internal,
                            e,
                            StatusCode::INTERNAL_SERVER_ERROR,
                        )
                    }
                }
            }
            Ok(r) => {
                return err_with_code(
                    ErrorCode::Upstream,
                    format!("拉取主机数据失败（HTTP {}）", r.status().as_u16()),
                    StatusCode::BAD_GATEWAY,
                );
            }
            Err(e) => {
                return err_with_code(ErrorCode::Upstream, e.to_string(), StatusCode::BAD_GATEWAY)
            }
        }

        if body.sync_media {
            let local_manifest = scan_media_manifest(&data_dir, &images_dir, &device_name);
            for (rel, r_entry) in &remote_manifest.media {
                let need = local_manifest
                    .media
                    .get(rel)
                    .is_none_or(|l| l.sha256 != r_entry.sha256);
                if !need {
                    continue;
                }
                let Ok(dest) = resolve_media_path(&data_dir, &images_dir, rel) else {
                    continue;
                };
                if let Ok(resp) = client
                    .get(format!("{base}/sync/media/{rel}"))
                    .header(PAIR_HEADER, &code)
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if let Some(parent) = dest.parent() {
                                let _ = tokio::fs::create_dir_all(parent).await;
                            }
                            if tokio::fs::write(&dest, &bytes).await.is_ok() {
                                report.media_downloaded += 1;
                            }
                        }
                    }
                }
            }
            if sync_mode == "mirror" {
                let keep_rels: HashSet<String> = remote_manifest.media.keys().cloned().collect();
                report.media_deleted += prune_orphan_media(&data_dir, &images_dir, &keep_rels);
            }
        }
    }

    // 3. Push（merge 或 mirror push）
    if dir_mode == "push" || dir_mode == "both" {
        let gz = match export_sync_bundle(&state.db, &data_dir, &device_name)
            .and_then(|b| encode_bundle_gz(&b))
        {
            Ok(g) => g,
            Err(e) => {
                return err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR)
            }
        };
        let mut req = client
            .post(format!("{base}/sync/bundle"))
            .header(PAIR_HEADER, &code)
            .header("Content-Type", "application/gzip");
        if sync_mode == "mirror" {
            req = req.header(SYNC_MODE_HEADER, "mirror");
        }
        match req.body(gz).send().await {
            Ok(r) if r.status().is_success() => {
                if sync_mode == "mirror" {
                    if let Ok(val) = r.json::<serde_json::Value>().await {
                        if let Some(rep) = val.get("report") {
                            if let Ok(peer_rep) = serde_json::from_value::<SyncReport>(rep.clone())
                            {
                                report.characters_merged = peer_rep.characters_merged;
                                report.sessions_merged = peer_rep.sessions_merged;
                                report.messages_merged = peer_rep.messages_merged;
                                report.world_books_merged = peer_rep.world_books_merged;
                                report.configs_updated = peer_rep.configs_updated;
                                report.characters_deleted = peer_rep.characters_deleted;
                                report.sessions_deleted = peer_rep.sessions_deleted;
                                report.world_books_deleted = peer_rep.world_books_deleted;
                                report.backup_created = peer_rep.backup_created;
                                report.backup_path = peer_rep.backup_path;
                            }
                        }
                    }
                }
            }
            Ok(r) => {
                return err_with_code(
                    ErrorCode::Upstream,
                    format!("推送数据到主机失败（HTTP {}）", r.status().as_u16()),
                    StatusCode::BAD_GATEWAY,
                );
            }
            Err(e) => {
                return err_with_code(ErrorCode::Upstream, e.to_string(), StatusCode::BAD_GATEWAY)
            }
        }

        if body.sync_media {
            let local_manifest = scan_media_manifest(&data_dir, &images_dir, &device_name);
            for (rel, l_entry) in &local_manifest.media {
                let need = remote_manifest
                    .media
                    .get(rel)
                    .is_none_or(|r| r.sha256 != l_entry.sha256);
                if !need {
                    continue;
                }
                let Ok(src) = resolve_existing_media_path(&data_dir, &images_dir, rel) else {
                    continue;
                };
                if let Ok(bytes) = tokio::fs::read(&src).await {
                    if let Ok(resp) = client
                        .put(format!("{base}/sync/media/{rel}"))
                        .header(PAIR_HEADER, &code)
                        .body(bytes)
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            report.media_uploaded += 1;
                        }
                    }
                }
            }
            if sync_mode == "mirror" {
                for rel in remote_manifest.media.keys() {
                    if !local_manifest.media.contains_key(rel) {
                        if let Ok(resp) = client
                            .delete(format!("{base}/sync/media/{rel}"))
                            .header(PAIR_HEADER, &code)
                            .send()
                            .await
                        {
                            if resp.status().is_success() {
                                report.media_deleted += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    let r = &report;
    report.summary = if sync_mode == "mirror" {
        format!(
            "局域网镜像（{dir_mode}）完成：对齐 {} 角色 / {} 会话 / {} 配置，清理 {} 角色 / {} 会话 / {} 世界书 / {} 媒体，媒体上传 {} / 下载 {}",
            r.characters_merged, r.sessions_merged, r.configs_updated, r.characters_deleted,
            r.sessions_deleted, r.world_books_deleted, r.media_deleted, r.media_uploaded, r.media_downloaded
        )
    } else {
        format!(
            "局域网同步（{dir_mode}）完成：合并 {} 角色 / {} 会话 / {} 消息 / {} 配置，媒体上传 {} / 下载 {}",
            r.characters_merged, r.sessions_merged, r.messages_merged, r.configs_updated,
            r.media_uploaded, r.media_downloaded
        )
    };
    if let Ok(mut svc) = state.sync.lock() {
        svc.record_sync_result(report.summary.clone());
    }
    Json(json!({ "ok": true, "report": report })).into_response()
}
