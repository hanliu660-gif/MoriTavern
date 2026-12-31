// 酒馆回复、工具历史与循环保护。
use super::super::UpdateSettingsBody;
use super::PatchError;
use crate::services::settings_service::RuntimeSettings;

pub(super) fn apply(s: &mut RuntimeSettings, body: &UpdateSettingsBody) -> Result<(), PatchError> {
    if let Some(v) = body.undo_enabled {
        s.undo_enabled = v;
    }
    if let Some(v) = body.emit_reasoning {
        s.emit_reasoning = v;
    }
    // 引擎侧消费口径一致);越界拒绝,与 load 钳制区间一致
    if let Some(v) = body.tool_history_keep_rounds {
        if !(1..=32).contains(&v) {
            return Err(PatchError::new(
                "tool_history_keep_rounds",
                "tool_history_keep_rounds 必须在 1..=32",
            ));
        }
        s.tool_history_keep_rounds = v;
    }
    if let Some(v) = body.tool_history_budget_tokens {
        if v != 0 && !(1024..=1_048_576).contains(&v) {
            return Err(PatchError::new(
                "tool_history_budget_tokens",
                "tool_history_budget_tokens 须为 0(禁用)或 1024..=1048576",
            ));
        }
        s.tool_history_budget_tokens = v;
    }
    // HB-1 成本护栏:扁平全局字段(引擎 run_tool_loop 直读扁平值,与工具历史
    // 预算同款——酒馆工具循环共用同一上限);越界拒绝,与 load 钳制同区间
    if let Some(v) = body.session_token_budget {
        if v != 0 && !(1024..=1_000_000_000).contains(&v) {
            return Err(PatchError::new(
                "session_token_budget",
                "session_token_budget 须为 0(关闭)或 1024..=1000000000",
            ));
        }
        s.session_token_budget = v;
    }
    if let Some(v) = &body.session_budget_action {
        if !matches!(v.as_str(), "warn" | "stop") {
            return Err(PatchError::new(
                "session_budget_action",
                "session_budget_action 须为 warn 或 stop",
            ));
        }
        s.session_budget_action = v.clone();
    }
    // HB-2 语义熔断参数(扁平全局:引擎 run_tool_loop 直读);越界拒绝,与 load 同区间
    if let Some(v) = body.loop_guard_semantic_window {
        if !(4..=64).contains(&v) {
            return Err(PatchError::new(
                "loop_guard_semantic_window",
                "loop_guard_semantic_window 必须在 4..=64",
            ));
        }
        s.loop_guard_semantic_window = v;
    }
    if let Some(v) = body.loop_guard_semantic_min_calls {
        if v != 0 && !(4..=64).contains(&v) {
            return Err(PatchError::new(
                "loop_guard_semantic_min_calls",
                "loop_guard_semantic_min_calls 须为 0(关闭)或 4..=64",
            ));
        }
        s.loop_guard_semantic_min_calls = v;
    }
    if let Some(v) = body.loop_guard_semantic_max_distinct {
        if !(1..=8).contains(&v) {
            return Err(PatchError::new(
                "loop_guard_semantic_max_distinct",
                "loop_guard_semantic_max_distinct 必须在 1..=8",
            ));
        }
        s.loop_guard_semantic_max_distinct = v;
    }
    Ok(())
}
