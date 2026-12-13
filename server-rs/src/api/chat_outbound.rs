// 只读预构建出站端点：POST /api/chat/prepare-outbound
// 供前端隔离沙箱零密钥发包钩子桥（CHAT_COMPLETION_PROMPT_READY + 虚拟 window.fetch）使用：
// - 只读组装本轮出站 messages[] 与采样参数，绝不写入数据库、绝不下发 API Key 或上游 URL 凭据；
// - 经沙箱脚本改写后由前端随 POST /api/chat/send 的 outbound_override 回传给 Rust 执行上游发包。
use crate::agents::engine::AgentRunRequest;
use crate::api::app_state::AppState;
use crate::api::err_status;
use crate::api::json_body::JsonBody;
use crate::models::types::GenerationParams;
use crate::services::prompt_inject_service::{output_budget_for_word_count, InjectMode};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct PrepareOutboundBody {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub character_id: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub agent_mode: Option<String>,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub top_p: Option<f64>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub resend_message_id: Option<i64>,
    #[serde(default)]
    pub regenerate_assistant_id: Option<i64>,
    #[serde(default)]
    pub continue_assistant_id: Option<i64>,
    #[serde(default)]
    pub group_trigger: bool,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub injected_prompts: Option<Vec<crate::models::types::InjectPromptItem>>,
}

pub async fn prepare_outbound(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<PrepareOutboundBody>,
) -> Response {
    let mut message = body.message.unwrap_or_default().trim().to_string();
    let Some(session_id) = body.session_id.filter(|s| !s.trim().is_empty()) else {
        return err_status(
            "prepare-outbound 需要有效的 session_id",
            StatusCode::BAD_REQUEST,
        );
    };
    let Some(session) = state.sessions.get(&session_id) else {
        return err_status("会话不存在", StatusCode::NOT_FOUND);
    };
    let mode = match body.agent_mode.as_deref() {
        Some("agent") => "agent",
        Some("deep") => "deep",
        Some("custom") => "custom",
        _ => "fast",
    };

    let (mut params, max_context_tokens) = {
        let s = state.settings_snapshot();
        (
            GenerationParams {
                temperature: body.temperature.unwrap_or(s.default_temperature),
                top_p: body.top_p.unwrap_or(s.default_top_p),
                max_tokens: body.max_tokens.unwrap_or(s.default_max_tokens),
                stop: None,
                tools: Vec::new(),
                max_tool_rounds: Some(s.max_tool_rounds),
                tool_choice: crate::models::types::ToolChoice::Auto,
                connection_id: None,
                parallel_tool_calls: None,
                step_budget: None,
                semantic_guard: None,
                response_format: None,
                focused_action: false,
                reasoning_effort: body.reasoning_effort.clone(),
            },
            Some(s.max_context_tokens),
        )
    };
    {
        let inj = state
            .prompt_inject
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get()
            .clone();
        if inj.mode == InjectMode::Simple
            && inj.simple.word_count_enabled
            && inj.simple.word_count > 0
        {
            params.max_tokens =
                output_budget_for_word_count(inj.simple.word_count, params.max_tokens);
        }
    }

    let is_existing_turn = body.regenerate_assistant_id.is_some()
        || body.continue_assistant_id.is_some()
        || body.resend_message_id.is_some()
        || (body.group_trigger && message.is_empty());

    if let Some(mid) = body.regenerate_assistant_id.or(body.continue_assistant_id) {
        if message.is_empty() {
            let msgs = state.sessions.get_messages(&session_id);
            message = msgs
                .iter()
                .rev()
                .find(|m| m.id < mid && m.role == "user")
                .map(|m| m.content.trim().to_string())
                .unwrap_or_default();
        }
    }

    let injected_prompts = body.injected_prompts.unwrap_or_default();
    if injected_prompts.len() > 64 {
        return err_status("injected_prompts 过多(上限 64)", StatusCode::BAD_REQUEST);
    }

    let character_id = body
        .character_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| session.character_id.clone());

    let pending_user_message = if !is_existing_turn && !message.is_empty() {
        Some(message.as_str())
    } else {
        None
    };

    let req = AgentRunRequest {
        session_id: session_id.clone(),
        character_id,
        user_input: message.clone(),
        mode: mode.to_string(),
        params,
        max_context_tokens,
        flow: None,
        regenerate_assistant_id: body.regenerate_assistant_id,
        continue_assistant_id: body.continue_assistant_id,
        injected_prompts,
        outbound_override: None,
    };

    match state
        .engine
        .prepare_outbound(&req, pending_user_message)
        .await
    {
        Ok(prepared) => Json(json!({
            "ok": true,
            "model": prepared.model,
            "chat_completion_source": prepared.chat_completion_source,
            "preset_name": prepared.preset_name,
            "messages": prepared.messages,
            "temperature": prepared.temperature,
            "top_p": prepared.top_p,
            "max_tokens": prepared.max_tokens,
            "stream": prepared.stream,
            "reasoning_effort": prepared.reasoning_effort,
        }))
        .into_response(),
        Err(e) => err_status(e, StatusCode::BAD_REQUEST),
    }
}
