// 兼容读取当前预设。历史配置不提供整体覆盖或楼层导入入口。
use crate::api::app_state::AppState;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::sync::Arc;

pub async fn get_prompt_inject(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<super::presets::ActiveRegexQuery>,
) -> Response {
    let cfg = super::presets::effective_config(&state, query.character_id.as_deref());
    Json(json!({ "ok": true, "config": cfg })).into_response()
}
