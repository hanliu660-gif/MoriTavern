//! 多端增量同步 HTTP 接口（Phase 2.2：局域网直连配对 + 标准 WebDAV）。
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{conflict, err_with_code, validation, ErrorCode};
use crate::services::sync_service::{
    self, decode_bundle_bytes, detect_lan_ipv4_candidates, discover_lan_peers, encode_bundle_gz,
    export_sync_bundle_scoped, normalize_http_url, resolve_existing_media_path, resolve_media_path,
    scan_media_manifest_scoped, spawn_lan_discovery_responder, LanHostHandle, SyncConfig,
    SyncManifest, SyncReport, SyncScope, UpdateSyncConfigInput, SYNC_CONFIG_CHANGED,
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
const SYNC_REVISION_HEADER: &str = "x-mori-sync-revision";
const MAX_SYNC_BODY_BYTES: usize = 64 * 1024 * 1024;

/// 同步合并落盘后刷新内存中的便携配置服务，确保用户无需重启即可看到最新面具/规则。
fn reload_memory_configs(state: &AppState) {
    state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .apply_synced_sampling(&state.config.data_dir);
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
    if let Ok(mut s) = state.preset_library.lock() {
        *s = crate::services::preset_library_service::PresetLibraryService::new(&dir);
    }
    if let Ok(mut s) = state.branch_meta.lock() {
        *s = crate::services::branch_meta_service::BranchMetaService::load(&dir);
    }
    if let Ok(mut s) = state.memory_tables.lock() {
        *s = crate::services::memory_table_service::MemoryTableService::load(&dir);
    }
    if let Ok(mut s) = state.character_playtime.lock() {
        *s = crate::services::character_stats_service::CharacterPlaytimeService::load(&dir);
    }
    if let Ok(mut s) = state.group_chat.lock() {
        *s = crate::services::group_chat_service::GroupChatService::load(&dir);
    }
}

#[derive(Deserialize)]
pub struct ConfigQuery {
    #[serde(default)]
    lan_status_only: bool,
}

pub async fn get_config(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ConfigQuery>,
) -> Response {
    if query.lan_status_only {
        let lan = state
            .sync
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lan_status();
        return ([(axum::http::header::CACHE_CONTROL, "no-store")], Json(json!({
            "active":lan.active, "receiving":lan.receiving, "receive_revision":lan.receive_revision
        }))).into_response();
    }
    let (config, lan) = {
        let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = svc.config().to_view();
        let lan = svc.lan_status();
        (cfg, lan)
    };
    Json(json!({ "ok": true, "config": config, "lan": lan,"inventory":sync_service::catalog::RULES })).into_response()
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
        Err(e) if e == SYNC_CONFIG_CHANGED => conflict(e),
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
struct SyncConfirmation {
    revision: String,
    // SyncScope 的缺省字段会扩展范围。确认回执必须逐项完整，不能套用旧配置的默认值。
    scope: serde_json::Value,
}

fn confirmed_config(
    state: &AppState,
    mode: &str,
    confirmation: Option<&SyncConfirmation>,
) -> Result<SyncConfig, &'static str> {
    // 同一把锁下取得快照，后续网络传输只能使用该快照，不能再从当前表单重新计算。
    let cfg = state
        .sync
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .config()
        .clone();
    if mode == "mirror" {
        let Some(confirmed) = confirmation else {
            return Err("缺少镜像范围确认，请重新读取同步设置后操作。");
        };
        let scope = cfg.scope.with_media(cfg.sync_media);
        if confirmed.revision != cfg.revision || confirmed.scope != json!(&scope) {
            return Err(SYNC_CONFIG_CHANGED);
        }
    }
    Ok(cfg)
}

#[derive(Debug, Deserialize)]
pub struct RunSyncBody {
    #[serde(default = "default_both")]
    pub direction: String,
    #[serde(default = "default_merge")]
    pub mode: String,
    #[serde(default)]
    confirmation: Option<SyncConfirmation>,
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
    let cfg = match confirmed_config(&state, &body.mode, body.confirmation.as_ref()) {
        Ok(cfg) => cfg,
        Err(e) => return conflict(e),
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
            if report.configs_applied {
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

mod cloud;
pub use cloud::*;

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

fn lan_config(app: &AppState) -> (String, SyncScope, String) {
    let sync = app.sync.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = sync.config();
    (
        cfg.device_name.clone(),
        cfg.scope.with_media(cfg.sync_media),
        cfg.revision.clone(),
    )
}

fn is_lan_mirror(headers: &HeaderMap) -> bool {
    headers
        .get(SYNC_MODE_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("mirror"))
}

fn lan_revision_matches(headers: &HeaderMap, revision: &str) -> bool {
    !is_lan_mirror(headers)
        || headers
            .get(SYNC_REVISION_HEADER)
            .and_then(|v| v.to_str().ok())
            == Some(revision)
}

// 临时主机不经过主 API 路由。配对验证后、读取请求体前登记活动，覆盖整次接收、
// 媒体安装、数据库提交和内存配置重载。不要让空闲的十分钟监听本身占用租约。
fn lan_router(peer: LanPeerState) -> Router {
    Router::new()
        .route("/sync/manifest", get(lan_manifest))
        .route("/sync/bundle", get(lan_get_bundle).post(lan_post_bundle))
        .route("/sync/media/{folder}/{file}", get(lan_get_media))
        .layer(DefaultBodyLimit::max(MAX_SYNC_BODY_BYTES))
        .layer(axum::middleware::from_fn_with_state(
            peer.clone(),
            guard_lan,
        ))
        .with_state(peer)
}

async fn guard_lan(
    State(peer): State<LanPeerState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if !verify_pair(request.headers(), &peer.pair_code) {
        return (StatusCode::UNAUTHORIZED, "配对码错误").into_response();
    }
    let lease = match peer.app.db.data_activity.enter() {
        Ok(lease) => lease,
        Err(_) => return conflict("主机资料库正在维护，请等待操作完成或重启后再同步。"),
    };
    crate::models::data_activity::scope(lease, next.run(request)).await
}

async fn lan_manifest(State(st): State<LanPeerState>) -> Response {
    let (device_name, scope, revision) = lan_config(&st.app);
    let mut manifest = match scan_media_manifest_scoped(
        &st.app.config.data_dir,
        &st.app.config.images_dir,
        &device_name,
        scope.avatars,
        scope.gallery_images,
    ) {
        Ok(m) => m,
        Err(e) => return validation(e),
    };
    manifest.schema_version = 2;
    manifest.included_scope = Some(scope);
    ([(SYNC_REVISION_HEADER, revision)], Json(manifest)).into_response()
}

async fn lan_get_bundle(State(st): State<LanPeerState>, headers: HeaderMap) -> Response {
    let (device_name, scope, revision) = lan_config(&st.app);
    if !lan_revision_matches(&headers, &revision) {
        return conflict(SYNC_CONFIG_CHANGED);
    }
    match export_sync_bundle_scoped(&st.app.db, &st.app.config.data_dir, &device_name, &scope)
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
    let (_, scope, revision) = lan_config(&st.app);
    if !lan_revision_matches(&headers, &revision) {
        return conflict(SYNC_CONFIG_CHANGED);
    }
    let bundle = match decode_bundle_bytes(&body) {
        Ok(b) => b,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    let is_mirror = is_lan_mirror(&headers);
    let _receive = {
        let mut svc = st.app.sync.lock().unwrap_or_else(|e| e.into_inner());
        let lan = svc.lan_status();
        if !lan.active || lan.pair_code != st.pair_code {
            return conflict("局域网主机已关闭或重新开启，请重新配对。");
        }
        if svc.config().revision != revision {
            return conflict(SYNC_CONFIG_CHANGED);
        }
        svc.begin_lan_receive()
    };
    let apply_res = bundle.receive_lan(
        &st.app.db,
        &st.app.config.data_dir,
        &st.app.config.images_dir,
        &scope,
        is_mirror,
    );
    match apply_res {
        Ok(mut report) => {
            if !report.script_authorization_reset_ids.is_empty() {
                st.app
                    .sync
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .note_lan_receive();
                // 主机端的授权变更与对端无关，既不发送角色 ID，也不触发其本地撤销。
                report.script_authorization_reset_ids.clear();
            }
            if report.configs_applied {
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
    AxumPath((folder, file)): AxumPath<(String, String)>,
) -> Response {
    let rel = format!("{folder}/{file}");
    let (_, scope, _) = lan_config(&st.app);
    if !scope.includes_media(&rel) {
        return (StatusCode::FORBIDDEN, "此类媒体未启用同步").into_response();
    }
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
    let router = lan_router(peer_state);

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
    #[serde(default)]
    confirmation: Option<SyncConfirmation>,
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

    let cfg = match confirmed_config(&state, sync_mode, body.confirmation.as_ref()) {
        Ok(cfg) => cfg,
        Err(e) => return conflict(e),
    };
    let device_name = cfg.device_name;
    let mut scope = cfg.scope.with_media(cfg.sync_media);
    if sync_mode != "mirror" {
        scope = scope.with_media(body.sync_media);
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
    let mut remote_revision = String::new();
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
        Ok(r) if r.status() == StatusCode::CONFLICT => {
            return conflict("对方资料库正在维护，请完成后重试。")
        }
        Ok(r) if r.status().is_success() => {
            if sync_mode == "mirror" {
                let Some(rev) = r
                    .headers()
                    .get(SYNC_REVISION_HEADER)
                    .and_then(|v| v.to_str().ok())
                    .filter(|v| !v.is_empty())
                else {
                    return conflict("对方主机无法核对镜像范围，请升级主机后重新确认。");
                };
                remote_revision = rev.to_owned();
            }
            match r.json::<SyncManifest>().await {
                Ok(m) => m,
                Err(e) => {
                    return err_with_code(
                        ErrorCode::Upstream,
                        format!("解析主机清单失败: {e}"),
                        StatusCode::BAD_GATEWAY,
                    )
                }
            }
        }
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

    if dir_mode != "pull"
        && (remote_manifest.schema_version < 2 || remote_manifest.included_scope.is_none())
    {
        return validation("主机未支持整批接收，请升级主机后再推送。旧版主机仍可普通拉取。");
    }
    if let Some(host) = &remote_manifest.included_scope {
        scope = scope.intersection(host);
    } else if sync_mode == "mirror" {
        return validation("主机版本未声明同步范围，请升级后再镜像");
    }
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
            .header(SYNC_MODE_HEADER, sync_mode)
            .header(SYNC_REVISION_HEADER, &remote_revision)
            .send()
            .await
        {
            Ok(r) if r.status() == StatusCode::CONFLICT => {
                return conflict("对方正在维护或已修改同步范围，请核对后重新确认。")
            }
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
                let b = match decode_bundle_bytes(&bytes) {
                    Ok(b) => b,
                    Err(e) => return validation(e),
                };
                let included = b
                    .included_scope
                    .as_ref()
                    .map_or_else(|| scope.clone(), |sent| scope.intersection(sent));
                let mut media = sync_service::media::MediaChanges::default();
                if included.any_media() {
                    let local = match scan_media_manifest_scoped(
                        &data_dir,
                        &images_dir,
                        &device_name,
                        included.avatars,
                        included.gallery_images,
                    ) {
                        Ok(m) => m,
                        Err(e) => return validation(e),
                    };
                    for (rel, entry) in &remote_manifest.media {
                        if !included.includes_media(rel) || local.media.get(rel) == Some(entry) {
                            continue;
                        }
                        let Ok(dest) = resolve_media_path(&data_dir, &images_dir, rel) else {
                            return validation("局域网媒体路径无效");
                        };
                        let Ok(response) = client
                            .get(format!("{base}/sync/media/{rel}"))
                            .header(PAIR_HEADER, &code)
                            .send()
                            .await
                        else {
                            return validation("局域网附件下载失败");
                        };
                        if !response.status().is_success() {
                            return validation("主机缺少清单中的附件，已停止拉取");
                        }
                        let Ok(bytes) = response.bytes().await else {
                            return validation("局域网附件读取失败");
                        };
                        if let Err(e) = media.install(&dest, &bytes, entry.size, &entry.sha256) {
                            return validation(e);
                        }
                        report.media_downloaded += 1;
                    }
                }
                if sync_mode == "mirror" && included.any_media() {
                    let keep: HashSet<_> = remote_manifest.media.keys().cloned().collect();
                    report.media_deleted += match media.stage_prune(
                        &data_dir,
                        &images_dir,
                        &keep,
                        included.avatars,
                        included.gallery_images,
                    ) {
                        Ok(n) => n,
                        Err(e) => return validation(e),
                    };
                }
                let result = {
                    if sync_mode == "mirror" {
                        sync_service::apply_sync_bundle_mirror_scoped(
                            &state.db, &data_dir, &b, &scope,
                        )
                    } else {
                        sync_service::apply_sync_bundle_scoped(&state.db, &data_dir, &b, &scope)
                    }
                };
                match result {
                    Ok(applied) => {
                        media.commit();
                        report.script_authorization_reset_ids =
                            applied.script_authorization_reset_ids;
                        report.characters_merged = applied.characters_merged;
                        report.sessions_merged = applied.sessions_merged;
                        report.messages_merged = applied.messages_merged;
                        report.world_books_merged = applied.world_books_merged;
                        report.memory_merged = applied.memory_merged;
                        report.usage_synced = applied.usage_synced;
                        report.configs_updated = applied.configs_updated;
                        report.configs_applied = applied.configs_applied;
                        report.skipped_sessions += applied.skipped_sessions;
                        report.conflicts += applied.conflicts;
                        report.forks += applied.forks;
                        report.characters_deleted = applied.characters_deleted;
                        report.sessions_deleted = applied.sessions_deleted;
                        report.world_books_deleted = applied.world_books_deleted;
                        report.backup_created = applied.backup_created;
                        report.backup_path = applied.backup_path;
                        if applied.configs_applied {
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
    }

    // 3. Push（merge 或 mirror push）
    if dir_mode == "push" || dir_mode == "both" {
        let mut b = match export_sync_bundle_scoped(&state.db, &data_dir, &device_name, &scope) {
            Ok(b) => b,
            Err(e) => return validation(e),
        };
        report.media_uploaded = match b.attach_lan_media(&data_dir, &images_dir, &remote_manifest) {
            Ok(n) => n,
            Err(e) => return validation(e),
        };
        let gz = match encode_bundle_gz(&b) {
            Ok(g) if g.len() <= MAX_SYNC_BODY_BYTES => g,
            Ok(_) => return validation("局域网同步包超过 64 MiB，请缩小范围或使用整库备份"),
            Err(e) => return validation(e),
        };
        let mut req = client
            .post(format!("{base}/sync/bundle"))
            .header(PAIR_HEADER, &code)
            .header("Content-Type", "application/gzip");
        if sync_mode == "mirror" {
            req = req
                .header(SYNC_MODE_HEADER, "mirror")
                .header(SYNC_REVISION_HEADER, &remote_revision);
        }
        match req.body(gz).send().await {
            Ok(r) if r.status() == StatusCode::CONFLICT => {
                return conflict("对方正在维护或已修改同步范围，请核对后重新确认。")
            }
            Ok(r) if r.status().is_success() => {
                let Ok(val) = r.json::<serde_json::Value>().await else {
                    return validation("主机未返回处理结果，请核对主机");
                };
                let Ok(peer) = serde_json::from_value::<SyncReport>(val["report"].clone()) else {
                    return validation("主机未确认接收，请核对主机");
                };
                report.characters_merged += peer.characters_merged;
                report.sessions_merged += peer.sessions_merged;
                report.messages_merged += peer.messages_merged;
                report.world_books_merged += peer.world_books_merged;
                report.memory_merged += peer.memory_merged;
                report.usage_synced |= peer.usage_synced;
                report.configs_updated += peer.configs_updated;
                report.skipped_sessions += peer.skipped_sessions;
                report.conflicts += peer.conflicts;
                report.forks += peer.forks;
                report.media_deleted += peer.media_deleted;
                if dir_mode == "push" {
                    report.characters_deleted = peer.characters_deleted;
                    report.sessions_deleted = peer.sessions_deleted;
                    report.world_books_deleted = peer.world_books_deleted;
                    report.backup_created = peer.backup_created;
                    report.backup_path = peer.backup_path;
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

#[cfg(test)]
mod transfer_tests;
