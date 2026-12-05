//! 全局默认副 API（辅助轻快模型）与连接备用镜像地址读写路由：
//!   GET/PUT /api/settings/aux-api
//!   GET/PUT /api/settings/connection-fallbacks

use crate::api::app_state::AppState;
use crate::api::err_status;
use crate::api::json_body::JsonBody;
use crate::services::aux_api_service::AuxApiConfig;
use crate::services::connection_fallback_service::{load_map, refresh_runtime_index, save_map};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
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

#[derive(Deserialize)]
pub struct PutFallbacksBody {
    #[serde(default)]
    pub fallbacks: HashMap<String, Vec<String>>,
}

pub async fn get_fallbacks(State(state): State<Arc<AppState>>) -> Response {
    let fallbacks = load_map(&state.config.data_dir);
    Json(json!({ "ok": true, "fallbacks": fallbacks })).into_response()
}

pub async fn put_fallbacks(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<PutFallbacksBody>,
) -> Response {
    match save_map(&state.config.data_dir, body.fallbacks) {
        Ok(clean) => {
            let conns = state
                .settings
                .lock()
                .map(|s| s.connections.clone())
                .unwrap_or_default();
            refresh_runtime_index(&state.config.data_dir, &conns);
            Json(json!({ "ok": true, "fallbacks": clean })).into_response()
        }
        Err(e) => err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}
