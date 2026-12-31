// 只读预构建出站消息（供 POST /api/chat/prepare-outbound 零密钥发包钩子桥使用）：
// 与 AgentEngine::run 复用同一套 collect_context_inner + finalize_messages_inner，
// 但全程只读、不落库、不含任何 API Key 或上游凭据。
use crate::agents::engine::{AgentEngine, AgentRunRequest, RunContext};
use crate::models::types::{LlmMessage, TokenUsage};
use serde::Serialize;
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// 只读预构建的零密钥出站载荷（返回给前端隔离沙箱执行 CHAT_COMPLETION_PROMPT_READY + 虚拟 window.fetch 钩子）。
#[derive(Debug, Clone, Serialize)]
pub struct PreparedOutbound {
    pub source_revision: String,
    pub input_tokens: i64,
    pub model: String,
    pub chat_completion_source: String,
    pub preset_name: String,
    pub messages: Vec<PreparedOutboundMessage>,
    pub temperature: f64,
    pub top_p: f64,
    pub max_tokens: u32,
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreparedOutboundMessage {
    pub role: String,
    pub content: String,
}

impl From<&LlmMessage> for PreparedOutboundMessage {
    fn from(m: &LlmMessage) -> Self {
        Self {
            role: m.role.clone(),
            content: m.content.clone(),
        }
    }
}

impl AgentEngine {
    /// 只读构建本轮主 RP 出站 `messages[]` 与有效采样参数（零 DB 写入、零密钥）。
    pub async fn prepare_outbound(
        &self,
        req: &AgentRunRequest,
        pending_user_message: Option<&str>,
    ) -> Result<PreparedOutbound, String> {
        let session_id = req.session_id.clone();
        let mut assistant_vars =
            self.load_assistant_vars_for_run(&session_id, req.regenerate_assistant_id);
        let mut session_vars = self.sessions.load_session_vars(&session_id);
        let scopes = Arc::new(Mutex::new(crate::parsing::scopes::ScopeVars::new()));
        if let Some(c) = self.characters.get(&req.character_id) {
            let seed = self
                .sessions
                .load_scope_variables("character", &c.id)
                .or_else(|| {
                    c.data_raw
                        .as_ref()
                        .and_then(|raw| raw.get("extensions"))
                        .and_then(|ext| ext.get("variables"))
                        .cloned()
                });
            let mut s = scopes.lock().unwrap_or_else(|e| e.into_inner());
            s.set_character_scope_id(Some(c.id.clone()));
            if let Some(seed) = seed {
                s.with_scope(crate::parsing::scopes::Scope::Character, &c.id, seed);
            }
        }
        if let Some(g) = self.sessions.load_scope_variables("global", "") {
            scopes.lock().unwrap_or_else(|e| e.into_inner()).with_scope(
                crate::parsing::scopes::Scope::Global,
                "",
                g,
            );
        }
        let mut llm_messages = Vec::new();
        let mut total_usage = TokenUsage::default();
        let mut rctx = RunContext {
            assistant_vars: &mut assistant_vars,
            session_vars: &mut session_vars,
            scopes: scopes.clone(),
            llm_messages: &mut llm_messages,
            total_usage: &mut total_usage,
            last_finish_reason: None,
            budget_stopped: false,
            last_thinking: String::new(),
            deferred_archive: None,
            last_route_health: None,
        };
        let ctx_data = self
            .collect_context_inner(req, &session_id, &mut rctx, true, pending_user_message)
            .await?;
        let recall_query_vec = self.recall_query_vector(req).await;
        let _ = self.finalize_messages_inner(
            req,
            &session_id,
            &ctx_data,
            &mut rctx,
            recall_query_vec.as_deref(),
            true,
        )?;

        let (_, resolved_model) = self
            .resolve_connector(req.params.connection_id.as_deref())
            .await?;
        let preset_name = ctx_data
            .inject_snapshot
            .st_preset
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let messages: Vec<PreparedOutboundMessage> = rctx
            .llm_messages
            .iter()
            .map(PreparedOutboundMessage::from)
            .collect();

        // 若 ST 预设自身携带采样参数且调用方使用默认设置，保持一致透传（前端与插件仍可进一步改写）
        let _ = Value::Null;
        Ok(PreparedOutbound {
            source_revision: ctx_data.source_revision,
            input_tokens: rctx.total_usage.context_tokens,
            model: resolved_model,
            chat_completion_source: "custom".to_string(),
            preset_name,
            messages,
            temperature: req.params.temperature,
            top_p: req.params.top_p,
            max_tokens: req.params.max_tokens,
            stream: true,
            reasoning_effort: req.params.reasoning_effort.clone(),
        })
    }
}
