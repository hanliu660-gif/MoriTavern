//! 仅确认正在等待的当前会话工具调用。
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{conflict, db_err, not_found, validation};
use crate::tools::permissions::PendingAuthorizationDecision;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionBody {
    pub session_id: String,
    pub tool: String,
    pub scope: String,
    pub run_id: String,
    pub call_id: String,
}

pub async fn resolve(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<PermissionBody>,
) -> Response {
    let decision = match body.scope.as_str() {
        "once" => PendingAuthorizationDecision::AllowOnce,
        "deny" => PendingAuthorizationDecision::Deny,
        _ => return validation("请选择仅允许本次或拒绝"),
    };
    let svc = state.sessions.clone();
    let sid = body.session_id.clone();
    match state.db_call(move || svc.get(&sid)).await {
        Err(e) => return db_err(&e),
        Ok(None) => return not_found("会话不存在"),
        Ok(Some(_)) => {}
    }
    match state.tool_registry.permissions().resolve_wait(
        &body.run_id,
        &body.call_id,
        &body.session_id,
        &body.tool,
        decision,
    ) {
        Ok(()) => Json(json!({"ok":true})).into_response(),
        Err(error) => conflict(&error),
    }
}
