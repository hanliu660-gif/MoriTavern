//! 扩展与皮肤工坊 HTTP API 路由处理器（薄 handler，逻辑全在 `services::extension_hub`）。
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{not_found, validation};
use crate::services::extension_hub::{self, UrlInstallOutcome};
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct InstallBytesReq {
    /// Base64 编码的 `.zip` 或 `.json` 文件字节
    pub content_base64: String,
    #[serde(default)]
    pub filename: Option<String>,
}

#[derive(Deserialize)]
pub struct InstallUrlReq {
    pub url: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub trust_origin: bool,
}

#[derive(Deserialize)]
pub struct InstallStarterReq {
    pub starter_id: String,
}

#[derive(Deserialize)]
pub struct ToggleReq {
    pub enabled: bool,
}

pub async fn list(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let data_dir = state.config.data_dir.clone();
    let snap = extension_hub::snapshot(&data_dir);
    Json(json!({
        "ok": true,
        "safe_mode": snap.safe_mode,
        "trusted_origins": snap.trusted_origins,
        "extensions": snap.extensions,
        "starters": snap.starters,
    }))
}

pub async fn install_bytes(
    State(state): State<Arc<AppState>>,
    JsonBody(req): JsonBody<InstallBytesReq>,
) -> Response {
    let decoded = match base64::engine::general_purpose::STANDARD.decode(req.content_base64.trim())
    {
        Ok(b) => b,
        Err(_) => return validation("文件内容 Base64 解码失败"),
    };
    let source_type = req
        .filename
        .as_deref()
        .filter(|n| n.to_ascii_lowercase().ends_with(".json"))
        .map(|_| "local-json")
        .unwrap_or("local-zip");
    match extension_hub::install_from_bytes(
        &state.config.data_dir,
        &decoded,
        source_type,
        None,
        None,
    ) {
        Ok(ext) => Json(json!({ "ok": true, "extension": ext })).into_response(),
        Err(e) => validation(e),
    }
}

pub async fn install_url(
    State(state): State<Arc<AppState>>,
    JsonBody(req): JsonBody<InstallUrlReq>,
) -> Response {
    match extension_hub::install_from_url(
        &state.config.data_dir,
        &req.url,
        req.branch.as_deref(),
        req.trust_origin,
    )
    .await
    {
        Ok(UrlInstallOutcome::Installed { extension }) => Json(json!({
            "ok": true,
            "needs_trust": false,
            "extension": extension,
        }))
        .into_response(),
        Ok(UrlInstallOutcome::NeedsTrust {
            host,
            origin,
            message,
        }) => Json(json!({
            "ok": false,
            "needs_trust": true,
            "host": host,
            "origin": origin,
            "message": message,
        }))
        .into_response(),
        Err(e) => validation(e),
    }
}

pub async fn install_starter(
    State(state): State<Arc<AppState>>,
    JsonBody(req): JsonBody<InstallStarterReq>,
) -> Response {
    match extension_hub::install_starter(&state.config.data_dir, req.starter_id.trim()) {
        Ok(ext) => Json(json!({ "ok": true, "extension": ext })).into_response(),
        Err(e) => validation(e),
    }
}

pub async fn toggle(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(req): JsonBody<ToggleReq>,
) -> Response {
    match extension_hub::set_enabled(&state.config.data_dir, &id, req.enabled) {
        Ok(ext) => Json(json!({ "ok": true, "extension": ext })).into_response(),
        Err(e) => not_found(e),
    }
}

pub async fn update_from_source(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let hub = extension_hub::load_state(&state.config.data_dir);
    let Some(item) = hub.items.get(&id).cloned() else {
        return not_found(format!("未找到扩展: {id}"));
    };
    let Some(url) = item.source_url else {
        return validation("该扩展为本地文件或示例安装，没有关联远端更新链接");
    };
    match extension_hub::install_from_url(
        &state.config.data_dir,
        &url,
        item.source_branch.as_deref(),
        true,
    )
    .await
    {
        Ok(UrlInstallOutcome::Installed { extension }) => {
            Json(json!({ "ok": true, "extension": extension })).into_response()
        }
        Ok(UrlInstallOutcome::NeedsTrust { message, .. }) => validation(message),
        Err(e) => validation(e),
    }
}

pub async fn remove(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    match extension_hub::uninstall(&state.config.data_dir, &id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => not_found(e),
    }
}

pub async fn set_safe_mode(
    State(state): State<Arc<AppState>>,
    JsonBody(req): JsonBody<ToggleReq>,
) -> Response {
    match extension_hub::set_safe_mode(&state.config.data_dir, req.enabled) {
        Ok(snap) => Json(json!({
            "ok": true,
            "safe_mode": snap.safe_mode,
            "extensions": snap.extensions,
        }))
        .into_response(),
        Err(e) => validation(e),
    }
}

pub async fn get_entry(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    match extension_hub::load_entry(&state.config.data_dir, &id) {
        Ok(entry) => Json(json!({ "ok": true, "entry": entry })).into_response(),
        Err(e) => not_found(e),
    }
}
