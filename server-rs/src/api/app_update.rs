//! 应用内手动更新 HTTP API：状态查询 / 开始下载校验 / 应用覆盖升级 / 重置。

use crate::api::json_body::JsonBody;
use crate::api::validation;
use crate::services::app_update_service::{self, StartUpdateRequest};
use axum::response::{IntoResponse, Response};
use axum::Json;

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
