// 步骤级消息视图。人称和文风由用户的模板或预设决定。
use super::*;

/// 构造步骤级消息视图(RPFLOW-1:草稿步与既有生成步共用同一装配语义):
/// 先把 scopes 镜像同步到当前变量树(步骤提示词的 getvar 类宏能读到本步骤之前的
/// setvar 副作用),再把步骤 system_prompt 宏展开后以「[本步指令]」追加到 system 末尾。
/// 返回独立视图,不污染共享 llm_messages(反思回退后按步骤重建、无中间消息残留)。
pub(super) fn step_messages(
    rctx: &mut RunContext<'_>,
    ctx: &CollectedCtx,
    user_input: &str,
    step: &crate::models::types::PlanStep,
) -> Vec<LlmMessage> {
    {
        let mut s = rctx.scopes.lock().unwrap_or_else(|e| e.into_inner());
        s.sync_chat_tree(rctx.assistant_vars);
        s.sync_chat_flat(rctx.session_vars);
    }
    let mut step_msgs = rctx.llm_messages.clone();
    if step
        .system_prompt
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        let mut scopes_guard = rctx.scopes.lock().unwrap_or_else(|e| e.into_inner());
        let mut mctx = MacroCtx {
            character_name: &ctx.chara_name,
            character_description: &ctx.chara_desc,
            user_name: &ctx.user_name,
            user_description: &ctx.user_description,
            user_input,
            personality: &ctx.personality,
            scenario: &ctx.scenario,
            mes_example: &ctx.mes_example,
            history: &ctx.history_tuples,
            vars: &mut *rctx.session_vars,
            assistant_vars: Some(&mut *rctx.assistant_vars),
            scopes: Some(&mut *scopes_guard),
            user_avatar_path: &ctx.macro_meta.user_avatar_path,
            char_avatar_path: &ctx.macro_meta.char_avatar_path,
            last_swipe_id: ctx.macro_meta.last_swipe_id,
            current_swipe_id: ctx.macro_meta.current_swipe_id,
        };
        step_msgs = with_step_prompt(rctx.llm_messages, step, &mut mctx, None);
    }
    step_msgs
}

impl AgentEngine {
    /// 发送前核对原文、预算和回查引文，按最终消息记录用量。
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_final_step(
        &self,
        req: &AgentRunRequest,
        ctx: &CollectedCtx,
        user_input: &str,
        session_id: &str,
        rctx: &mut RunContext<'_>,
        step_params: &GenerationParams,
        final_msgs: &mut Vec<LlmMessage>,
        first_attempt: bool,
    ) -> Result<(), EngineError> {
        if matches!(req.mode.as_str(), "fast" | "deep") {
            if first_attempt && req.outbound_override.is_some() {
                self.recheck_outbound_source(req).await?;
            }
            let (_, model) = self
                .resolve_connector(step_params.connection_id.as_deref())
                .await?;
            let (mut tokens, mut chars) = self
                .token_service
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .count_message_tokens_and_chars(final_msgs, &model);
            if let Some(window) = req.max_context_tokens {
                let limit = super::messages::input_budget(window, step_params.max_tokens)?;
                if tokens > i64::from(limit) {
                    return Err(format!("最终消息约 {tokens} tokens，输入上限 {limit}，已预留回复空间。请缩短输入、预设或脚本内容后重试").into());
                }
                if req.outbound_override.is_none()
                    && req.regenerate_assistant_id.is_none()
                    && req.continue_assistant_id.is_none()
                {
                    if let Some(cutoff) = ctx.story_cutoff {
                        let evidence = crate::utils::blocking::park_worker(|| {
                            if crate::services::group_chat_service::load_group_for_session(
                                &self.compaction_data_dir(),
                                session_id,
                            )
                            .is_some()
                            {
                                return None;
                            }
                            self.sessions.story_excerpt(
                                session_id,
                                &req.character_id,
                                &ctx.chara_name,
                                cutoff,
                                &ctx.history,
                                user_input,
                            )
                        });
                        if let Some(text) = evidence {
                            let mut counter =
                                self.token_service.lock().unwrap_or_else(|e| e.into_inner());
                            (tokens, chars) = super::messages::budget::add_story_evidence(
                                final_msgs,
                                user_input,
                                &text,
                                limit,
                                &mut counter,
                                &model,
                                (tokens, chars),
                            );
                        }
                    }
                }
            }
            if req.outbound_override.is_some() || rctx.total_usage.context_tokens != tokens {
                self.record_send_stats(rctx.session_vars, tokens, chars, session_id);
                crate::services::cache_guard::record_sent_messages_with_boundary(
                    session_id, final_msgs, None,
                );
            }
            rctx.total_usage.context_tokens = tokens;
        }
        Ok(())
    }
}
