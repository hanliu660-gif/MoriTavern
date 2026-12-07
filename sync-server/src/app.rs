//! MoriSync HTTP 路由与业务逻辑（零知识认证、配额闸门、乐观锁与密文块读写）。

use crate::crypto::{
    fake_kdf_salt, has_e2ee_envelope, hash_verifier, is_valid_blind_id, sha256_hex, sign_token,
    verify_token, verify_verifier,
};
use crate::db::{SnapshotError, SyncStore, UserRow};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tower_http::cors::{Any, CorsLayer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterMode {
    Open,
    InviteOnly,
    Closed,
}

impl RegisterMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InviteOnly => "invite_only",
            Self::Closed => "closed",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "invite_only" | "invite" => Self::InviteOnly,
            "closed" | "off" | "disabled" => Self::Closed,
            _ => Self::Open,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub register_mode: RegisterMode,
    pub default_quota_bytes: u64,
    pub max_total_bytes: u64,
    pub max_snapshot_bytes: u64,
    pub max_media_bytes: u64,
    pub keep_snapshots: usize,
    pub token_ttl_secs: i64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            register_mode: RegisterMode::Open,
            default_quota_bytes: 100 * 1024 * 1024,
            max_total_bytes: 50 * 1024 * 1024 * 1024,
            max_snapshot_bytes: 20 * 1024 * 1024,
            max_media_bytes: 5 * 1024 * 1024,
            keep_snapshots: 2,
            token_ttl_secs: 30 * 24 * 3600,
        }
    }
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Ok(v) = std::env::var("MORI_SYNC_REGISTER_MODE") {
            cfg.register_mode = RegisterMode::parse(&v);
        }
        if let Ok(v) = std::env::var("MORI_SYNC_DEFAULT_QUOTA_MB") {
            if let Ok(mb) = v.trim().parse::<u64>() {
                cfg.default_quota_bytes = mb.max(1) * 1024 * 1024;
            }
        }
        if let Ok(v) = std::env::var("MORI_SYNC_MAX_TOTAL_GB") {
            if let Ok(gb) = v.trim().parse::<u64>() {
                cfg.max_total_bytes = gb.max(1) * 1024 * 1024 * 1024;
            }
        }
        if let Ok(v) = std::env::var("MORI_SYNC_MAX_SNAPSHOT_MB") {
            if let Ok(mb) = v.trim().parse::<u64>() {
                cfg.max_snapshot_bytes = mb.max(1) * 1024 * 1024;
            }
        }
        if let Ok(v) = std::env::var("MORI_SYNC_MAX_MEDIA_MB") {
            if let Ok(mb) = v.trim().parse::<u64>() {
                cfg.max_media_bytes = mb.max(1) * 1024 * 1024;
            }
        }
        if let Ok(v) = std::env::var("MORI_SYNC_KEEP_SNAPSHOTS") {
            if let Ok(k) = v.trim().parse::<usize>() {
                cfg.keep_snapshots = k.clamp(1, 10);
            }
        }
        if let Ok(v) = std::env::var("MORI_SYNC_TOKEN_TTL_DAYS") {
            if let Ok(d) = v.trim().parse::<i64>() {
                cfg.token_ttl_secs = d.clamp(1, 365) * 24 * 3600;
            }
        }
        cfg
    }
}

/// 内存滑动窗口限流器（仅驻留内存，绝不落盘任何客户端 IP）。
struct AuthRateLimiter {
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl AuthRateLimiter {
    fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn allow(&self, key: &str, max_hits: usize, window: Duration) -> bool {
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 4096 {
            map.retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < window));
        }
        let q = map.entry(key.to_string()).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) >= window) {
            q.pop_front();
        }
        if q.len() >= max_hits {
            return false;
        }
        q.push_back(now);
        true
    }
}

pub struct AppState {
    pub store: SyncStore,
    pub jwt_secret: Vec<u8>,
    pub config: ServerConfig,
    rate_limiter: AuthRateLimiter,
}

impl AppState {
    pub fn new(store: SyncStore, jwt_secret: Vec<u8>, config: ServerConfig) -> Self {
        Self {
            store,
            jwt_secret,
            config,
            rate_limiter: AuthRateLimiter::new(),
        }
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let max_body = (state.config.max_snapshot_bytes.max(state.config.max_media_bytes) as usize)
        .saturating_add(1024 * 1024);

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/health", get(health))
        .route("/v1/auth/params", get(auth_params))
        .route("/v1/auth/register", post(auth_register))
        .route("/v1/auth/login", post(auth_login))
        .route("/v1/auth/rotate-password", post(auth_rotate_password))
        .route("/v1/auth/recover", post(auth_recover))
        .route("/v1/vault/meta", get(vault_meta))
        .route("/v1/vault/snapshot", get(vault_get_snapshot).put(vault_put_snapshot))
        .route(
            "/v1/vault/media/{blind_id}",
            get(vault_get_media)
                .put(vault_put_media)
                .delete(vault_delete_media),
        )
        .route("/v1/vault/media/gc", post(vault_gc_media))
        .route("/v1/vault/media", delete(vault_clear_all_media))
        .layer(DefaultBodyLimit::max(max_body))
        .layer(cors)
        .with_state(state)
}

fn err_resp(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

fn rate_key(headers: &HeaderMap, scope: &str) -> String {
    let ip = headers
        .get("x-forwarded-for")
        .or_else(|| headers.get("x-real-ip"))
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local");
    format!("{scope}:{ip}")
}

fn validate_username(raw: &str) -> Result<String, String> {
    let u = raw.trim();
    if u.len() < 3 || u.len() > 32 {
        return Err("用户名长度须为 3–32 个字符".into());
    }
    if !u
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("用户名仅支持英文字母、数字、下划线（_）与连字符（-），请勿填写邮箱或手机号".into());
    }
    Ok(u.to_string())
}

fn validate_kdf_fields(salt: &str, iters: u32, auth_hash: &str, wrapped: &str) -> Result<(), String> {
    if salt.trim().len() < 16 || salt.len() > 128 {
        return Err("kdf_salt 格式无效".into());
    }
    if !(100_000..=2_000_000).contains(&iters) {
        return Err("kdf_iters 必须在 100,000 至 2,000,000 之间".into());
    }
    if auth_hash.trim().len() < 32 || auth_hash.len() > 256 {
        return Err("auth_hash 格式无效".into());
    }
    if wrapped.trim().len() < 40 || wrapped.len() > 1024 {
        return Err("wrapped_vault_key 格式无效".into());
    }
    Ok(())
}

fn authenticate(state: &AppState, headers: &HeaderMap) -> Result<UserRow, Response> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let token = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(str::trim)
        .unwrap_or("");
    if token.is_empty() {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "缺少登录令牌，请先登录"));
    }
    let claims = verify_token(&state.jwt_secret, token)
        .map_err(|e| err_resp(StatusCode::UNAUTHORIZED, e))?;
    let user = state
        .store
        .get_user_by_id(&claims.sub)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::UNAUTHORIZED, "账号不存在或已注销"))?;
    if user.token_version != claims.ver {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "密码已变更，请重新登录"));
    }
    Ok(user)
}

fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", (bytes as f64) / (1024.0 * 1024.0))
}

async fn health(State(state): State<Arc<AppState>>) -> Response {
    let total_used = state.store.total_storage_bytes().unwrap_or(0);
    Json(json!({
        "ok": true,
        "service": "mori-sync-server",
        "version": env!("CARGO_PKG_VERSION"),
        "e2ee": true,
        "register_mode": state.config.register_mode.as_str(),
        "default_quota_bytes": state.config.default_quota_bytes,
        "max_snapshot_bytes": state.config.max_snapshot_bytes,
        "max_media_bytes": state.config.max_media_bytes,
        "max_total_bytes": state.config.max_total_bytes,
        "total_used_bytes": total_used,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ParamsQuery {
    username: String,
}

async fn auth_params(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ParamsQuery>,
) -> Response {
    let uname = q.username.trim();
    if uname.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "请提供用户名");
    }
    match state.store.get_user_by_username(uname) {
        Ok(Some(user)) => Json(json!({
            "ok": true,
            "kdf_salt": user.kdf_salt,
            "kdf_iters": user.kdf_iters,
        }))
        .into_response(),
        Ok(None) => Json(json!({
            "ok": true,
            "kdf_salt": fake_kdf_salt(&state.jwt_secret, uname),
            "kdf_iters": 600_000u32,
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct RegisterReq {
    username: String,
    kdf_salt: String,
    kdf_iters: u32,
    auth_hash: String,
    recovery_auth_hash: String,
    wrapped_vault_key: String,
    #[serde(default)]
    invite_code: Option<String>,
}

async fn auth_register(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<RegisterReq>,
) -> Response {
    if !state
        .rate_limiter
        .allow(&rate_key(&headers, "register"), 15, Duration::from_secs(60))
    {
        return err_resp(StatusCode::TOO_MANY_REQUESTS, "请求过于频繁，请稍后再试");
    }
    if state.config.register_mode == RegisterMode::Closed {
        return err_resp(StatusCode::FORBIDDEN, "当前同步节点已暂停新账号注册");
    }
    let username = match validate_username(&req.username) {
        Ok(u) => u,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    if let Err(e) = validate_kdf_fields(
        &req.kdf_salt,
        req.kdf_iters,
        &req.auth_hash,
        &req.wrapped_vault_key,
    ) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    if req.recovery_auth_hash.trim().len() < 32 || req.recovery_auth_hash.len() > 256 {
        return err_resp(StatusCode::BAD_REQUEST, "recovery_auth_hash 格式无效");
    }

    let (auth_salt, auth_verifier) = match hash_verifier(req.auth_hash.trim()) {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let (rec_salt, rec_verifier) = match hash_verifier(req.recovery_auth_hash.trim()) {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let require_invite = state.config.register_mode == RegisterMode::InviteOnly;
    let user = match state.store.register_user(
        &username,
        req.kdf_salt.trim(),
        req.kdf_iters,
        &auth_salt,
        &auth_verifier,
        &rec_salt,
        &rec_verifier,
        req.wrapped_vault_key.trim(),
        state.config.default_quota_bytes,
        req.invite_code.as_deref(),
        require_invite,
    ) {
        Ok(u) => u,
        Err(e) => {
            let status = if e.contains("已占用") {
                StatusCode::CONFLICT
            } else if e.contains("邀请码") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            return err_resp(status, e);
        }
    };

    let token = match sign_token(
        &state.jwt_secret,
        &user.id,
        &user.username,
        user.token_version,
        state.config.token_ttl_secs,
    ) {
        Ok(t) => t,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    Json(json!({
        "ok": true,
        "access_token": token,
        "user_id": user.id,
        "username": user.username,
        "quota_bytes": user.quota_bytes,
        "used_bytes": 0u64,
        "snapshot_bytes": 0u64,
        "media_bytes": 0u64,
        "rev": 0u64,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct LoginReq {
    username: String,
    auth_hash: String,
}

async fn auth_login(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<LoginReq>,
) -> Response {
    if !state
        .rate_limiter
        .allow(&rate_key(&headers, "login"), 20, Duration::from_secs(60))
    {
        return err_resp(StatusCode::TOO_MANY_REQUESTS, "登录尝试过于频繁，请稍后再试");
    }
    let uname = req.username.trim();
    let user = match state.store.get_user_by_username(uname) {
        Ok(Some(u)) => u,
        Ok(None) => return err_resp(StatusCode::UNAUTHORIZED, "用户名或主密码不正确"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if !verify_verifier(req.auth_hash.trim(), &user.auth_salt, &user.auth_verifier) {
        return err_resp(StatusCode::UNAUTHORIZED, "用户名或主密码不正确");
    }
    let token = match sign_token(
        &state.jwt_secret,
        &user.id,
        &user.username,
        user.token_version,
        state.config.token_ttl_secs,
    ) {
        Ok(t) => t,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    Json(json!({
        "ok": true,
        "access_token": token,
        "user_id": user.id,
        "username": user.username,
        "wrapped_vault_key": user.wrapped_vault_key,
        "kdf_salt": user.kdf_salt,
        "kdf_iters": user.kdf_iters,
        "quota_bytes": user.quota_bytes,
        "used_bytes": user.snapshot_bytes + user.media_bytes,
        "snapshot_bytes": user.snapshot_bytes,
        "media_bytes": user.media_bytes,
        "rev": user.current_rev,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct RotatePasswordReq {
    new_kdf_salt: String,
    new_kdf_iters: u32,
    new_auth_hash: String,
    new_wrapped_vault_key: String,
}

async fn auth_rotate_password(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<RotatePasswordReq>,
) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if let Err(e) = validate_kdf_fields(
        &req.new_kdf_salt,
        req.new_kdf_iters,
        &req.new_auth_hash,
        &req.new_wrapped_vault_key,
    ) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    let (auth_salt, auth_verifier) = match hash_verifier(req.new_auth_hash.trim()) {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let updated = match state.store.update_credentials(
        &user.id,
        req.new_kdf_salt.trim(),
        req.new_kdf_iters,
        &auth_salt,
        &auth_verifier,
        req.new_wrapped_vault_key.trim(),
    ) {
        Ok(u) => u,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let token = match sign_token(
        &state.jwt_secret,
        &updated.id,
        &updated.username,
        updated.token_version,
        state.config.token_ttl_secs,
    ) {
        Ok(t) => t,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    Json(json!({
        "ok": true,
        "access_token": token,
        "username": updated.username,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct RecoverReq {
    username: String,
    recovery_auth_hash: String,
    new_kdf_salt: String,
    new_kdf_iters: u32,
    new_auth_hash: String,
    new_wrapped_vault_key: String,
}

async fn auth_recover(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<RecoverReq>,
) -> Response {
    if !state
        .rate_limiter
        .allow(&rate_key(&headers, "recover"), 10, Duration::from_secs(60))
    {
        return err_resp(StatusCode::TOO_MANY_REQUESTS, "恢复请求过于频繁，请稍后再试");
    }
    if let Err(e) = validate_kdf_fields(
        &req.new_kdf_salt,
        req.new_kdf_iters,
        &req.new_auth_hash,
        &req.new_wrapped_vault_key,
    ) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    let user = match state.store.get_user_by_username(req.username.trim()) {
        Ok(Some(u)) => u,
        Ok(None) => return err_resp(StatusCode::UNAUTHORIZED, "用户名或恢复密钥不正确"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if !verify_verifier(
        req.recovery_auth_hash.trim(),
        &user.recovery_salt,
        &user.recovery_verifier,
    ) {
        return err_resp(StatusCode::UNAUTHORIZED, "用户名或恢复密钥不正确");
    }
    let (auth_salt, auth_verifier) = match hash_verifier(req.new_auth_hash.trim()) {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let updated = match state.store.update_credentials(
        &user.id,
        req.new_kdf_salt.trim(),
        req.new_kdf_iters,
        &auth_salt,
        &auth_verifier,
        req.new_wrapped_vault_key.trim(),
    ) {
        Ok(u) => u,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let token = match sign_token(
        &state.jwt_secret,
        &updated.id,
        &updated.username,
        updated.token_version,
        state.config.token_ttl_secs,
    ) {
        Ok(t) => t,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    Json(json!({
        "ok": true,
        "access_token": token,
        "user_id": updated.id,
        "username": updated.username,
        "quota_bytes": updated.quota_bytes,
        "used_bytes": updated.snapshot_bytes + updated.media_bytes,
        "snapshot_bytes": updated.snapshot_bytes,
        "media_bytes": updated.media_bytes,
        "rev": updated.current_rev,
    }))
    .into_response()
}

async fn vault_meta(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let media_ids = state.store.list_media_ids(&user.id).unwrap_or_default();
    Json(json!({
        "ok": true,
        "user_id": user.id,
        "username": user.username,
        "rev": user.current_rev,
        "snapshot_bytes": user.snapshot_bytes,
        "media_bytes": user.media_bytes,
        "media_count": media_ids.len(),
        "used_bytes": user.snapshot_bytes + user.media_bytes,
        "quota_bytes": user.quota_bytes,
        "max_snapshot_bytes": state.config.max_snapshot_bytes,
        "max_media_bytes": state.config.max_media_bytes,
        "active_media_ids": media_ids,
        "updated_at": user.updated_at,
    }))
    .into_response()
}

async fn vault_get_snapshot(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if user.current_rev == 0 {
        return err_resp(StatusCode::NOT_FOUND, "云端尚无同步快照");
    }
    let path = state.store.snapshot_path(&user.id, user.current_rev);
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            [
                (axum::http::header::CONTENT_TYPE, "application/octet-stream".to_string()),
                (
                    axum::http::header::HeaderName::from_static("x-vault-rev"),
                    user.current_rev.to_string(),
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => err_resp(StatusCode::NOT_FOUND, "云端快照文件缺失"),
    }
}

async fn vault_put_snapshot(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if body.len() as u64 > state.config.max_snapshot_bytes {
        return err_resp(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "单份快照体积（{}）超过节点上限（{}），可在「自定义同步内容」关闭体积较大项后重试",
                format_mb(body.len() as u64),
                format_mb(state.config.max_snapshot_bytes)
            ),
        );
    }
    if !has_e2ee_envelope(&body) {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "拒绝接收非端到端加密负载（缺少 MORIENC1 容器头）",
        );
    }
    let expected_rev = headers
        .get(axum::http::header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().trim_matches('"'))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(user.current_rev);

    let sha = sha256_hex(&body);
    match state.store.commit_snapshot(
        &user.id,
        expected_rev,
        &body,
        &sha,
        state.config.max_total_bytes,
        state.config.keep_snapshots,
    ) {
        Ok((rev, used_bytes, quota_bytes, _pruned)) => Json(json!({
            "ok": true,
            "rev": rev,
            "snapshot_bytes": body.len() as u64,
            "used_bytes": used_bytes,
            "quota_bytes": quota_bytes,
        }))
        .into_response(),
        Err(SnapshotError::Conflict(cur)) => (
            StatusCode::CONFLICT,
            Json(json!({
                "ok": false,
                "error": "云端已有更新版本，请先拉取合并后再推送",
                "current_rev": cur,
            })),
        )
            .into_response(),
        Err(SnapshotError::QuotaExceeded { used, quota }) => err_resp(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "云端空间配额不足（需要 {} / 上限 {}），请先清理云端媒体缓存或在「自定义同步内容」关闭画廊图片",
                format_mb(used),
                format_mb(quota)
            ),
        ),
        Err(SnapshotError::TotalStorageFull) => err_resp(
            StatusCode::INSUFFICIENT_STORAGE,
            "当前同步节点总磁盘配额已满，请联系自建节点管理员清理空间",
        ),
        Err(SnapshotError::Internal(e)) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn vault_get_media(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    AxumPath(blind_id): AxumPath<String>,
) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if !is_valid_blind_id(&blind_id) {
        return err_resp(StatusCode::BAD_REQUEST, "非法媒体盲索引 ID");
    }
    let path = state.store.media_path(&user.id, &blind_id);
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
            bytes,
        )
            .into_response(),
        Err(_) => err_resp(StatusCode::NOT_FOUND, "云端媒体不存在"),
    }
}

async fn vault_put_media(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    AxumPath(blind_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if !is_valid_blind_id(&blind_id) {
        return err_resp(StatusCode::BAD_REQUEST, "非法媒体盲索引 ID");
    }
    if body.len() as u64 > state.config.max_media_bytes {
        return err_resp(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "单个媒体文件体积（{}）超过节点上限（{}）",
                format_mb(body.len() as u64),
                format_mb(state.config.max_media_bytes)
            ),
        );
    }
    if !has_e2ee_envelope(&body) {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "拒绝接收非端到端加密媒体（缺少 MORIENC1 容器头）",
        );
    }
    match state
        .store
        .put_media_blob(&user.id, &blind_id, &body, state.config.max_total_bytes)
    {
        Ok((used_bytes, quota_bytes)) => Json(json!({
            "ok": true,
            "blind_id": blind_id,
            "size_bytes": body.len() as u64,
            "used_bytes": used_bytes,
            "quota_bytes": quota_bytes,
        }))
        .into_response(),
        Err(SnapshotError::QuotaExceeded { used, quota }) => err_resp(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "云端空间配额不足（需要 {} / 上限 {}），建议关闭「生图画廊」同步或清空云端媒体缓存",
                format_mb(used),
                format_mb(quota)
            ),
        ),
        Err(SnapshotError::TotalStorageFull) => err_resp(
            StatusCode::INSUFFICIENT_STORAGE,
            "当前同步节点总磁盘配额已满，请联系自建节点管理员",
        ),
        Err(SnapshotError::Internal(e)) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(SnapshotError::Conflict(_)) => err_resp(StatusCode::CONFLICT, "版本冲突"),
    }
}

async fn vault_delete_media(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    AxumPath(blind_id): AxumPath<String>,
) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if !is_valid_blind_id(&blind_id) {
        return err_resp(StatusCode::BAD_REQUEST, "非法媒体盲索引 ID");
    }
    match state.store.delete_media_blob(&user.id, &blind_id) {
        Ok((deleted, used_bytes)) => Json(json!({
            "ok": true,
            "deleted": deleted,
            "used_bytes": used_bytes,
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize, Serialize)]
struct GcReq {
    #[serde(default)]
    keep_ids: Vec<String>,
}

async fn vault_gc_media(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<GcReq>,
) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let keep: HashSet<String> = req
        .keep_ids
        .into_iter()
        .filter(|id| is_valid_blind_id(id))
        .collect();
    match state.store.gc_media_blobs(&user.id, &keep) {
        Ok((deleted_count, freed_bytes, used_bytes)) => Json(json!({
            "ok": true,
            "deleted_count": deleted_count,
            "freed_bytes": freed_bytes,
            "used_bytes": used_bytes,
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn vault_clear_all_media(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let user = match authenticate(&state, &headers) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let empty = HashSet::new();
    match state.store.gc_media_blobs(&user.id, &empty) {
        Ok((deleted_count, freed_bytes, used_bytes)) => Json(json!({
            "ok": true,
            "deleted_count": deleted_count,
            "freed_bytes": freed_bytes,
            "used_bytes": used_bytes,
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{load_or_create_secret, ENCRYPTED_BLOB_MAGIC};
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn make_encrypted_blob(payload_len: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + 12 + payload_len + 16);
        out.extend_from_slice(ENCRYPTED_BLOB_MAGIC);
        out.extend_from_slice(&[0xAB; 12]);
        out.extend_from_slice(&vec![0x55; payload_len]);
        out.extend_from_slice(&[0xCD; 16]);
        out
    }

    fn temp_state(cfg: ServerConfig) -> (std::path::PathBuf, Arc<AppState>) {
        let dir = std::env::temp_dir().join(format!("mori-sync-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SyncStore::open(&dir).unwrap();
        let secret = load_or_create_secret(&dir).unwrap();
        (dir, Arc::new(AppState::new(store, secret, cfg)))
    }

    async fn json_body(resp: Response) -> serde_json::Value {
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn invite_only_quota_conflict_pruning_recovery_and_gc() {
        let cfg = ServerConfig {
            register_mode: RegisterMode::InviteOnly,
            default_quota_bytes: 512,
            max_total_bytes: 4096,
            max_snapshot_bytes: 1024,
            max_media_bytes: 512,
            keep_snapshots: 2,
            token_ttl_secs: 3600,
        };
        let (dir, state) = temp_state(cfg);
        state
            .store
            .create_invite("MORI-TEST-0001", 600, 1, "test")
            .unwrap();
        let app = build_router(state.clone());

        // 1. 缺邀请码注册应被拒绝 (403)
        let bad_reg = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/register")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "username": "qianxia",
                            "kdf_salt": "AAAAAAAAAAAAAAAAAAAAAA==",
                            "kdf_iters": 600000,
                            "auth_hash": "auth_hash_placeholder_0123456789abcdef0123456789",
                            "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                            "wrapped_vault_key": "wrapped_vault_key_placeholder_0123456789abcdef0123456789"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_reg.status(), StatusCode::FORBIDDEN);

        // 2. 带有效邀请码注册成功并继承 600B 配额
        let reg = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/register")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "username": "qianxia",
                            "kdf_salt": "AAAAAAAAAAAAAAAAAAAAAA==",
                            "kdf_iters": 600000,
                            "auth_hash": "auth_hash_placeholder_0123456789abcdef0123456789",
                            "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                            "wrapped_vault_key": "wrapped_vault_key_placeholder_0123456789abcdef0123456789",
                            "invite_code": "MORI-TEST-0001"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reg.status(), StatusCode::OK);
        let reg_val = json_body(reg).await;
        assert_eq!(reg_val["quota_bytes"], 600);
        let token = reg_val["access_token"].as_str().unwrap().to_string();
        let user_id = reg_val["user_id"].as_str().unwrap().to_string();

        // 3. 同一邀请码用完后再次注册应失败
        let reuse = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/register")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "username": "seconduser",
                            "kdf_salt": "AAAAAAAAAAAAAAAAAAAAAA==",
                            "kdf_iters": 600000,
                            "auth_hash": "auth_hash_placeholder_0123456789abcdef0123456789",
                            "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                            "wrapped_vault_key": "wrapped_vault_key_placeholder_0123456789abcdef0123456789",
                            "invite_code": "MORI-TEST-0001"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reuse.status(), StatusCode::FORBIDDEN);

        // 4. 明文快照应被服务端拒绝 (400)
        let plain_put = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/v1/vault/snapshot")
                    .header("authorization", format!("Bearer {token}"))
                    .header("if-match", "0")
                    .body(Body::from(b"plaintext json not allowed at all 1234567890".to_vec()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(plain_put.status(), StatusCode::BAD_REQUEST);

        // 5. 连续提交 3 代密文快照，验证第 1 代被自动裁剪（只留 rev 2 & 3）
        for rev in 0..3u64 {
            let blob = make_encrypted_blob(100);
            let put = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PUT")
                        .uri("/v1/vault/snapshot")
                        .header("authorization", format!("Bearer {token}"))
                        .header("if-match", rev.to_string())
                        .body(Body::from(blob))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(put.status(), StatusCode::OK);
        }
        assert!(!state.store.snapshot_path(&user_id, 1).exists());
        assert!(state.store.snapshot_path(&user_id, 2).exists());
        assert!(state.store.snapshot_path(&user_id, 3).exists());

        // 6. If-Match 乐观锁冲突返回 409
        let conflict = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/v1/vault/snapshot")
                    .header("authorization", format!("Bearer {token}"))
                    .header("if-match", "1")
                    .body(Body::from(make_encrypted_blob(50)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(conflict.status(), StatusCode::CONFLICT);

        // 7. 上传媒体成功 + 超配额拦截 (413) + 清空媒体释放配额
        let bid1 = "a".repeat(64);
        let bid2 = "b".repeat(64);
        let m1 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/v1/vault/media/{bid1}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::from(make_encrypted_blob(200))) // 236B; total = 136 + 236 = 372 <= 600
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(m1.status(), StatusCode::OK);

        let m2_over = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/v1/vault/media/{bid2}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::from(make_encrypted_blob(300))) // 336B; 372 + 336 = 708 > 600
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(m2_over.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let cleared = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/v1/vault/media")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cleared.status(), StatusCode::OK);
        let clear_val = json_body(cleared).await;
        assert_eq!(clear_val["deleted_count"], 1);
        assert_eq!(clear_val["used_bytes"], 136);

        // 8. 恢复密钥改密后，旧令牌失效、新令牌生效
        let rec = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/recover")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "username": "qianxia",
                            "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                            "new_kdf_salt": "BBBBBBBBBBBBBBBBBBBBBB==",
                            "new_kdf_iters": 600000,
                            "new_auth_hash": "new_auth_hash_placeholder_0123456789abcdef0123456789",
                            "new_wrapped_vault_key": "new_wrapped_vault_key_0123456789abcdef0123456789012345"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rec.status(), StatusCode::OK);
        let rec_val = json_body(rec).await;
        let new_token = rec_val["access_token"].as_str().unwrap().to_string();

        let old_meta = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/vault/meta")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(old_meta.status(), StatusCode::UNAUTHORIZED);

        let new_meta = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/vault/meta")
                    .header("authorization", format!("Bearer {new_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(new_meta.status(), StatusCode::OK);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
