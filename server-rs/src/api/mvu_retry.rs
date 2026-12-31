//! 只读预览最后一条角色回复的独立变量分析。结果由用户确认后另行提交。
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{db_err, err_status};
use crate::models::types::MessageRecord;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
pub struct RetryBody {
    message_id: i64,
    character_id: Option<String>,
    #[serde(default)]
    swipe_id: u64,
    content: String,
    base: Value,
    #[serde(default)]
    model: String,
    temperature: Option<f64>,
}

struct History {
    character_id: String,
    messages: Vec<MessageRecord>,
    variables: Value,
}

impl History {
    fn matches(&self, next: &Self) -> bool {
        self.character_id == next.character_id
            && self.variables == next.variables
            && self.messages.len() == next.messages.len()
            && self.messages.iter().zip(&next.messages).all(|(a, b)| {
                a.id == b.id && a.role == b.role && a.content == b.content && a.extra == b.extra
            })
    }
}

async fn history(state: &AppState, id: &str) -> Result<Option<History>, String> {
    let sessions = state.sessions.clone();
    let id = id.to_owned();
    state
        .db_call(move || {
            let Some(session) = sessions.get(&id) else {
                return Ok(None);
            };
            let messages = sessions.get_messages(&id);
            if messages.len() as i64 != sessions.message_count(&id) {
                return Ok(None);
            }
            Ok(Some(History {
                character_id: session.character_id,
                messages,
                variables: sessions.try_load_assistant_vars(&id)?.tree().clone(),
            }))
        })
        .await?
}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<RetryBody>,
) -> Response {
    if body.message_id <= 0
        || body.content.trim().is_empty()
        || !body.base.as_object().is_some_and(|v| !v.is_empty())
    {
        return err_status("需要有效的角色回复和起始变量。", StatusCode::BAD_REQUEST);
    }
    // 与正文生成、回退、手动保存使用同一把会话锁。立即拒绝连点，避免排队重复计费。
    let Ok(_lock) = state.undo.session_lock(&id).try_lock_owned() else {
        return err_status("当前会话正在处理其他操作。", StatusCode::CONFLICT);
    };
    if state.engine.is_active(&id) {
        return err_status("该会话正在生成中。", StatusCode::CONFLICT);
    }
    let prior = match history(&state, &id).await {
        Ok(Some(prior)) => prior,
        Ok(None) => return err_status("未找到完整的会话。", StatusCode::NOT_FOUND),
        Err(e) => return db_err(&e),
    };

    const STALE: &str = "角色、回复或变量已变化，请重新核对。";
    let Some(index) = prior.messages.iter().rposition(|m| m.role == "assistant") else {
        return err_status("当前会话还没有角色回复。", StatusCode::CONFLICT);
    };
    let target = &prior.messages[index];
    if body
        .character_id
        .as_ref()
        .is_some_and(|cid| cid != &prior.character_id)
        || target.id != body.message_id
        || target.content != body.content
        || target
            .extra
            .get("swipe_id")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            != body.swipe_id
    {
        return err_status(STALE, StatusCode::CONFLICT);
    }
    let (tree, status) = match state
        .engine
        .preview_mvu_retry(
            &prior.character_id,
            &prior.messages[..index],
            &target.content,
            body.base,
            &body.model,
            body.temperature,
        )
        .await
    {
        Ok(result) => result,
        Err(msg) => return err_status(msg, StatusCode::UNPROCESSABLE_ENTITY),
    };

    // 编辑或切换回复版本可能发生在模型调用期间，旧结果不能交给前端套用。
    match history(&state, &id).await {
        Ok(Some(after)) if prior.matches(&after) => {}
        Ok(_) => return err_status(STALE, StatusCode::CONFLICT),
        Err(e) => return db_err(&e),
    }
    let mut result = json!({ "ok": true, "stat_data": tree });
    if let Some(text) = status {
        result["status_bar"] = Value::String(text);
    }
    Json(result).into_response()
}
