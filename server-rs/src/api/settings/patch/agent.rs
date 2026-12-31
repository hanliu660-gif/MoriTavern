use crate::services::settings_service::{RoleplayPromptConfig, RuntimeSettings};

use super::super::UpdateSettingsBody;
use super::PatchError;

pub(super) fn apply(s: &mut RuntimeSettings, body: &UpdateSettingsBody) -> Result<(), PatchError> {
    if let Some(v) = &body.agent_system_prompt {
        s.agent_system_prompt = RoleplayPromptConfig(v.clone());
    }
    // mvu 变量注入位置:仅接受 system / user_tail
    if let Some(v) = &body.mvu_vars_position {
        let t = v.trim().to_string();
        if t != "system" && t != "user_tail" {
            return Err(PatchError::new(
                "mvu_vars_position",
                "mvu_vars_position 仅支持 system / user_tail",
            ));
        }
        s.mvu_vars_position = t;
    }
    // 反思提示词:允许清空(空 = 回退机械规则检查)
    if let Some(v) = &body.reflect_prompt {
        s.reflect_prompt = v.clone();
    }
    // 预设尾部提示词:允许清空(空 = 禁用位置0 预设尾部)
    if let Some(v) = &body.preset_tail_prompt {
        s.preset_tail_prompt = v.clone();
    }
    // 预设尾部注入角色:仅接受 user / assistant
    if let Some(v) = &body.preset_tail_role {
        let t = v.trim().to_string();
        if t != "user" && t != "assistant" {
            return Err(PatchError::new(
                "preset_tail_role",
                "preset_tail_role 仅支持 user / assistant",
            ));
        }
        s.preset_tail_role = t;
    }
    // 反思失败建议提示词:允许清空(空 = 禁用)
    if let Some(v) = &body.reflect_advice_prompt {
        s.reflect_advice_prompt = v.clone();
    }
    // 反思建议注入角色:仅接受 user / assistant
    if let Some(v) = &body.reflect_advice_role {
        let t = v.trim().to_string();
        if t != "user" && t != "assistant" {
            return Err(PatchError::new(
                "reflect_advice_role",
                "reflect_advice_role 仅支持 user / assistant",
            ));
        }
        s.reflect_advice_role = t;
    }
    // 工具循环轮次上限:仅接受 1..=200(防止误填 0 或超大值打爆模型请求)
    if let Some(v) = body.max_tool_rounds {
        if !(1..=200).contains(&v) {
            return Err(PatchError::new(
                "max_tool_rounds",
                "max_tool_rounds 必须在 1..=200",
            ));
        }
        s.max_tool_rounds = v;
    }
    Ok(())
}
