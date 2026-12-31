// 主聊天窗口和脚本预构建版本。只读预构建的最后一条用户输入尚未获得数据库编号。
use crate::agents::engine::{AgentEngine, AgentRunRequest};
use crate::models::types::{LlmMessage, MessageRecord};
use crate::services::token_service::TokenService;
use sha2::{Digest, Sha256};

pub(in crate::agents::engine) fn source_revision(
    req: &AgentRunRequest,
    history: &[MessageRecord],
    summary: Option<&(i64, String)>,
) -> String {
    let mut hash = Sha256::new();
    let mut field = |s: &str| {
        hash.update((s.len() as u64).to_le_bytes());
        hash.update(s.as_bytes());
    };
    field(&req.session_id);
    field(&req.character_id);
    field(&req.mode);
    field(&req.regenerate_assistant_id.unwrap_or_default().to_string());
    field(&req.continue_assistant_id.unwrap_or_default().to_string());
    if let Some((id, text)) = summary {
        field(&id.to_string());
        field(text);
    }
    for (i, m) in history.iter().enumerate() {
        if i + 1 < history.len() || m.role != "user" {
            field(&m.id.to_string());
        }
        field(&m.role);
        field(&m.content);
    }
    format!("{:x}", hash.finalize())
}

pub(in crate::agents::engine) fn check_revision(
    req: &AgentRunRequest,
    current: &str,
) -> Result<(), String> {
    if req
        .outbound_override
        .as_ref()
        .is_some_and(|o| o.source_revision != current)
    {
        return Err(
            "历史或摘要已变化，脚本消息已过期，本轮未发给主模型。请重试这条消息以重新运行脚本"
                .into(),
        );
    }
    Ok(())
}

impl AgentEngine {
    pub(in crate::agents::engine) async fn recheck_outbound_source(
        &self,
        req: &AgentRunRequest,
    ) -> Result<(), String> {
        let sessions = self.sessions.clone();
        let sid = req.session_id.clone();
        let before = req.regenerate_assistant_id;
        let source = crate::models::data_activity::spawn_blocking(move || {
            sessions.compaction_source(&sid, before)
        })
        .await
        .map_err(|_| "无法核对脚本消息版本，请重试".to_string())??;
        let summary = source.previous.map(|r| (r.upto_message_id, r.summary));
        check_revision(
            req,
            &source_revision(req, &source.history, summary.as_ref()),
        )
    }
}

/// 除输出外为请求封装留少量空间，避免刚好顶到设置值。
pub(in crate::agents::engine) fn input_budget(window: u32, output: u32) -> Result<u32, String> {
    let padding = (window / 64).min(256);
    let limit = window.saturating_sub(output).saturating_sub(padding);
    if limit == 0 {
        return Err(format!("上下文窗口 {window} 无法容纳回复上限 {output} 和请求预留 {padding}，请降低输出上限或增大窗口"));
    }
    Ok(limit)
}

/// 只移除能与实际历史逐条对应的旧消息。预设中的 user、摘要、记忆及当前输入都可能夹在中间。
pub(super) fn fit_history(
    messages: &mut Vec<LlmMessage>,
    history: &[(String, String)],
    budget: u32,
    ts: &mut TokenService,
    model: &str,
) -> Result<(i64, usize), String> {
    let initial = ts.count_message_tokens_and_chars(messages, model);
    let mut total = initial.0;
    let limit = i64::from(budget);
    if total <= limit {
        return Ok(initial);
    }
    let keep = history
        .iter()
        .rposition(|(role, _)| role == "user")
        .unwrap_or_else(|| history.len().saturating_sub(1));
    let mut end = messages.len();
    let mut candidates = Vec::new();
    for (i, (role, content)) in history.iter().enumerate().rev() {
        if !matches!(role.as_str(), "user" | "assistant") {
            continue;
        }
        let Some(index) = messages[..end]
            .iter()
            .rposition(|m| m.role == *role && m.content == *content)
        else {
            // 合并过或来源不明的片段不能当成普通历史删除。
            break;
        };
        end = index;
        if i < keep {
            candidates.push(index);
        }
    }
    let mut remove = vec![false; messages.len()];
    for i in candidates.into_iter().rev() {
        if total <= limit {
            break;
        }
        total -= ts.count_single_message_tokens(&messages[i], model);
        remove[i] = true;
    }
    let mut flags = remove.into_iter();
    messages.retain(|_| !flags.next().unwrap_or(false));
    let measured = ts.count_message_tokens_and_chars(messages, model);
    if measured.0 > limit {
        return Err(format!("保留角色、预设、摘要和本轮输入后仍需约 {} tokens，可用输入为 {limit}。请缩短固定提示或本轮输入，或降低回复上限", measured.0));
    }
    Ok(measured)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compaction_budget_reserves_output_and_refuses_impossible_windows() {
        assert_eq!(input_budget(4096, 1024), Ok(3008));
        assert!(input_budget(4096, 4096).is_err());
        assert!(input_budget(4096, u32::MAX).is_err());
    }

    #[test]
    fn compaction_budget_keeps_st_user_prefix_summary_input_and_tail() {
        let mut ts = TokenService::new();
        let mut messages = vec![
            LlmMessage::plain("system", "角色"),
            LlmMessage::plain("user", "预设前缀"),
            LlmMessage::plain("system", "摘要"),
            LlmMessage::plain("assistant", &" history".repeat(400)),
            LlmMessage::plain("user", "本次输入"),
            LlmMessage::plain("user", "尾部注入"),
        ];
        let history = vec![
            ("assistant".to_string(), " history".repeat(400)),
            ("user".to_string(), "本次输入".to_string()),
        ];
        let (tokens, _) = fit_history(&mut messages, &history, 100, &mut ts, "test").unwrap();
        assert_eq!(tokens, ts.count_message_tokens(&messages, "test"));
        assert_eq!(
            messages
                .iter()
                .map(|m| m.content.as_str())
                .collect::<Vec<_>>(),
            ["角色", "预设前缀", "摘要", "本次输入", "尾部注入"]
        );
        assert!(fit_history(&mut messages, &history, 4, &mut ts, "test").is_err());
    }
}

#[test]
fn story_evidence_uses_only_spare_budget_and_keeps_last_input() {
    let mut ts = TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("assistant", "最近的完整对话"),
        LlmMessage::plain("user", "铜铃暗号"),
    ];
    let base = ts.count_message_tokens_and_chars(&messages, "test");
    let mut try_insert = |budget, text: &str, msgs: &mut Vec<LlmMessage>| {
        add_story_evidence(msgs, "铜铃暗号", text, budget, &mut ts, "test", base)
    };
    assert_eq!(try_insert(base.0 as u32, "旧句", &mut messages), base);
    assert_eq!(try_insert(8192, &"很长".repeat(800), &mut messages), base);
    assert_eq!(messages.len(), 2);
    assert!(try_insert(8192, "旧句", &mut messages).0 > base.0);
    assert_eq!(messages[0].content, "最近的完整对话");
    assert!(messages[1].content.contains("剧情原文回查"));
    assert_eq!(messages[2].content, "铜铃暗号");
}

/// 从最终请求的剩余空间中最多借用 384 tokens。命中也不再裁剪近期消息。
pub(in crate::agents::engine) fn add_story_evidence(
    messages: &mut Vec<LlmMessage>,
    input: &str,
    evidence: &str,
    limit: u32,
    ts: &mut TokenService,
    model: &str,
    base: (i64, usize),
) -> (i64, usize) {
    let available = (i64::from(limit) - base.0).min(384);
    if available <= 0 || input.trim().is_empty() {
        return base;
    }
    let Some(index) = messages
        .iter()
        .rposition(|m| m.role == "user" && m.content.contains(input.trim()))
    else {
        return base;
    };
    let text = crate::services::prompt_kit::untrusted_boundary("剧情原文回查", evidence);
    messages.insert(index, LlmMessage::plain("system", &text));
    let actual = ts.count_message_tokens_and_chars(messages, model);
    if actual.0 - base.0 <= available {
        return actual;
    }
    messages.remove(index);
    base
}
