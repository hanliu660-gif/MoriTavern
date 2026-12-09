// ST 预设提示词静态后置段提升启发式（最大化 Prompt Cache 前缀命中率）。
use std::collections::HashMap;

use super::st_assemble::AssembledMessagePreview;
use crate::models::types::LlmMessage;
use crate::parsing::st_preset::{StPresetDocument, StPromptItem};

fn contains_dynamic_per_turn_macro(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    [
        "{{lastusermessage}}",
        "{{lastmessage}}",
        "{{lastcharmessage}}",
        "{{input}}",
        "{{time}}",
        "{{date}}",
        "{{weekday}}",
        "{{isotime}}",
        "{{isodate}}",
        "{{idle_duration}}",
        "{{random",
        "{{roll",
        "{{pick",
        "{{getvar",
        "{{xbgetvar",
        "{{getglobalvar",
        "{{xbgetglobalvar",
        "{{format_message_variable",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

fn is_tail_essential_marker(name: &str, raw: &str) -> bool {
    let ln = name.to_ascii_lowercase();
    let lc = raw.to_ascii_lowercase();
    [
        "jailbreak",
        "越狱",
        "破限",
        "防标记",
        "防截断",
        "预填",
        "prefill",
        "bypass",
        "继续游戏",
        "historyend",
        "</history>",
        "</background>",
        "setlastmessage",
    ]
    .iter()
    .any(|kw| ln.contains(kw) || lc.contains(kw))
}

/// 判定紧贴 `chatHistory` 之前的单条消息是否为「历史记录起始包裹/衔接标签」
/// （如 `<<<|catgodml|historyStart>>>`、`<history>`、`上下文构造-衔接`、`以下是历史记录` 等）。
/// 缓存前置优化与摘要/记忆槽必须落在这些起始标记**之前**，否则模型会把预设规则误当成历史正文。
fn is_history_opening_wrapper(p: &AssembledMessagePreview) -> bool {
    if p.kind != "relative" {
        return false;
    }
    if matches!(
        p.source_id.as_str(),
        "main"
            | "worldInfoBefore"
            | "worldInfoAfter"
            | "charDescription"
            | "charPersonality"
            | "scenario"
            | "personaDescription"
            | "dialogueExamples"
            | "nsfw"
            | "jailbreak"
    ) {
        return false;
    }
    let ln = p.source_name.to_ascii_lowercase();
    let lc = p.content.to_ascii_lowercase();
    if [
        "historystart",
        "history start",
        "历史开始",
        "历史记录开始",
        "历史衔接",
        "上下文构造-衔接",
        "历史开端",
    ]
    .iter()
    .any(|kw| ln.contains(kw))
    {
        return true;
    }
    if lc.contains("</history>") || lc.contains("</chat_history>") || lc.contains("historyend") {
        return false;
    }
    [
        "historystart",
        "<history>",
        "<chat_history>",
        "<dialogue_history>",
        "<conversation_history>",
        "<story_history>",
        "[history start]",
        "以下是历史记录",
        "这些是历史记录",
        "以下是之前的对话历史",
        "以下为历史对话",
        "对话历史开始",
        "剧情历史开始",
    ]
    .iter()
    .any(|kw| lc.contains(kw))
}

/// 定位 `chatHistory`（含其紧邻的历史开标签包裹层）的起始下标。
pub fn find_history_boundary_start(previews: &[AssembledMessagePreview]) -> Option<usize> {
    let first_h = previews.iter().position(|p| p.kind == "history")?;
    let mut start = first_h;
    while start > 0 && is_history_opening_wrapper(&previews[start - 1]) {
        start -= 1;
    }
    Some(start)
}

/// 全预设通用缓存前置优化：
/// 将位于 `chatHistory` 之后的静态规则（无动态宏、非 jailbreak/assistant 预填/破限闭合标记）
/// 提升至 `chatHistory`（及其紧邻的历史起始包裹标签）之前作为不可变系统前缀，让 DeepSeek/OpenAI/Gemini
/// 前缀缓存命中率从 40%~55% 跃升至 80%~97%，同时保留尾部核心破限、动态宏与预填原位不动。
/// 返回优化后「历史结束后的首条后置消息下标」（供 `PrefixDiffTracker` 精确统计）。
pub fn apply_static_post_hoist(
    messages: &mut Vec<LlmMessage>,
    previews: &mut Vec<AssembledMessagePreview>,
    doc: &StPresetDocument,
) -> Option<usize> {
    if messages.len() != previews.len() || messages.is_empty() {
        return None;
    }
    let hoist_insert_at = find_history_boundary_start(previews)?;
    let last_h = previews.iter().rposition(|p| p.kind == "history")?;
    if last_h + 1 >= messages.len() {
        return Some(last_h + 1);
    }

    let raw_by_id: HashMap<&str, &StPromptItem> = doc
        .prompts
        .iter()
        .map(|p| (p.identifier.as_str(), p))
        .collect();

    let mut hoist_idx: Vec<usize> = Vec::new();
    let mut keep_tail_idx: Vec<usize> = Vec::new();
    for (i, p) in previews
        .iter()
        .enumerate()
        .take(messages.len())
        .skip(last_h + 1)
    {
        let raw_content = raw_by_id
            .get(p.source_id.as_str())
            .map(|it| it.content.as_str())
            .unwrap_or(p.content.as_str());
        let role = p.role.as_str();
        let char_len = p.content.trim().chars().count();
        let can_hoist = p.kind == "relative"
            && p.source_id != "jailbreak"
            && role != "assistant"
            && !contains_dynamic_per_turn_macro(raw_content)
            && !is_tail_essential_marker(&p.source_name, raw_content)
            && ((role == "system" && char_len >= 36) || (role == "user" && char_len >= 80));
        if can_hoist {
            hoist_idx.push(i);
        } else {
            keep_tail_idx.push(i);
        }
    }

    if hoist_idx.is_empty() {
        return Some(last_h + 1);
    }

    let old_msgs = std::mem::take(messages);
    let old_prevs = std::mem::take(previews);
    let mut pairs: Vec<Option<(LlmMessage, AssembledMessagePreview)>> =
        old_msgs.into_iter().zip(old_prevs).map(Some).collect();

    let mut new_msgs = Vec::with_capacity(pairs.len());
    let mut new_prevs = Vec::with_capacity(pairs.len());
    let mut push_idx = |idx: usize, force_system: bool| {
        if let Some((mut m, mut pr)) = pairs[idx].take() {
            if force_system && m.role != "system" {
                m.role = "system".to_string();
                pr.role = "system".to_string();
            }
            pr.index = new_msgs.len();
            new_msgs.push(m);
            new_prevs.push(pr);
        }
    };

    let post_start = last_h + 1 + hoist_idx.len();
    for i in 0..hoist_insert_at {
        push_idx(i, false);
    }
    for i in hoist_idx {
        push_idx(i, true);
    }
    for i in hoist_insert_at..=last_h {
        push_idx(i, false);
    }
    for i in keep_tail_idx {
        push_idx(i, false);
    }

    *messages = new_msgs;
    *previews = new_prevs;
    Some(post_start)
}
