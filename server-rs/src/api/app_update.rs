//! 应用内手动更新 HTTP API：整包下载覆盖 + 轻量化前端热补丁（Web Patch）安装/回滚。

use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::validation;
use crate::services::app_update_service::{self, StartUpdateRequest};
use crate::services::web_patch_service::{self, ApplyWebPatchRequest};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::sync::Arc;

pub async fn status() -> Response {
    Json(app_update_service::get_status()).into_response()
}

pub async fn start(JsonBody(req): JsonBody<StartUpdateRequest>) -> Response {
    match app_update_service::start_download(req) {
        Ok(st) => Json(st).into_response(),
        Err(msg) => validation(msg),
    }
}

pub async fn apply() -> Response {
    match app_update_service::apply_staged_update() {
        Ok(res) => Json(res).into_response(),
        Err(msg) => validation(msg),
    }
}

pub async fn reset() -> Response {
    Json(app_update_service::reset_state()).into_response()
}

pub async fn web_patch_status(State(state): State<Arc<AppState>>) -> Response {
    Json(web_patch_service::get_web_patch_status(
        &state.config.data_dir,
    ))
    .into_response()
}

pub async fn web_patch_apply(
    State(state): State<Arc<AppState>>,
    JsonBody(req): JsonBody<ApplyWebPatchRequest>,
) -> Response {
    match web_patch_service::download_and_install_web_patch(state.config.data_dir.clone(), req)
        .await
    {
        Ok(st) => Json(st).into_response(),
        Err(msg) => validation(msg),
    }
}

pub async fn web_patch_rollback(State(state): State<Arc<AppState>>) -> Response {
    match web_patch_service::rollback_web_patch(&state.config.data_dir) {
        Ok(st) => Json(st).into_response(),
        Err(msg) => validation(msg),
    }
}
