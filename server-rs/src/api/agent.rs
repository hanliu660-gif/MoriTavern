//! 酒馆会话生成诊断。
use crate::api::app_state::AppState;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::sync::Arc;

pub async fn session_trace(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Response {
    if session_id.trim().is_empty() {
        return crate::api::validation("缺少 session_id");
    }
    let svc = state.agent_sessions.clone();
    let sid = session_id.clone();
    let loaded = state
        .db_call(move || {
            svc.find_by_session(&sid)
                .map(|a| (a.id.clone(), a.state.clone(), a.plan.clone(), a.step_index))
        })
        .await;
    let (agent_id, agent_state, plan, step_index) = match loaded {
        Err(e) => return crate::api::db_err(&e),
        Ok(None) => return Json(json!({ "trace": null })).into_response(),
        Ok(Some(v)) => v,
    };
    let svc2 = state.agent_sessions.clone();
    let calls = state
        .db_call(move || svc2.list_tool_calls(&agent_id))
        .await
        .unwrap_or_default();
    // PLGM 3.3:回填工具来源(仍注册者才有)——恢复的历史工具卡据此渲染来源徽章;
    // 工具已注销/改名时不加字段(前端按无来源处理,不猜测)
    let calls: Vec<serde_json::Value> = calls
        .into_iter()
        .map(|c| {
            let mut v = serde_json::to_value(&c).unwrap_or_else(|_| json!({}));
            if let Some(obj) = v.as_object_mut() {
                let origin = obj
                    .get("name")
                    .and_then(|v| v.as_str())
                    .and_then(|n| state.tool_registry.get(n))
                    .map(|_| "builtin");
                if let Some(o) = origin {
                    obj.insert("origin".to_string(), json!(o));
                }
            }
            v
        })
        .collect();
    Json(json!({
        "trace": {
            "state": agent_state,
            "plan": plan,
            "step_index": step_index,
            "tool_calls": calls,
        }
    }))
    .into_response()
}
