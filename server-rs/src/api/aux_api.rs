//! 全局默认副 API（辅助轻快模型）读写路由：
//!   GET /api/settings/aux-api
//!   PUT /api/settings/aux-api

use crate::api::app_state::AppState;
use crate::api::err_status;
use crate::api::json_body::JsonBody;
use crate::services::aux_api_service::AuxApiConfig;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::sync::Arc;

pub async fn get_config(State(state): State<Arc<AppState>>) -> Response {
    let config = AuxApiConfig::load(&state.config.data_dir);
    Json(json!({ "ok": true, "config": config })).into_response()
}

pub async fn put_config(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<AuxApiConfig>,
) -> Response {
    let clean = body.sanitized();
    match clean.save(&state.config.data_dir) {
        Ok(()) => Json(json!({ "ok": true, "config": clean })).into_response(),
        Err(e) => err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}
