// 路由体检与保缓存反指纹微扰配置端点：GET / PUT /api/route-guard/config
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{internal, validation};
use crate::services::route_guard_service::RouteGuardConfig;

pub async fn get_config(State(state): State<Arc<AppState>>) -> Json<Value> {
    let cfg = state
        .route_guard
        .lock()
        .map(|svc| svc.get())
        .unwrap_or_default();
    Json(json!({ "config": cfg }))
}

pub async fn update_config(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<Value>,
) -> Response {
    let raw = body.get("config").cloned().unwrap_or(body);
    let incoming: RouteGuardConfig = match serde_json::from_value(raw) {
        Ok(c) => c,
        Err(e) => return validation(format!("路由体检配置格式无效: {e}")),
    };
    let Ok(mut guard) = state.route_guard.lock() else {
        return internal("读取路由体检配置锁失败");
    };
    match guard.update(incoming) {
        Ok(saved) => (StatusCode::OK, Json(json!({ "ok": true, "config": saved }))).into_response(),
        Err(e) => internal(e),
    }
}
