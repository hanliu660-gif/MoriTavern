//! 一次性确认仅在当前生成请求内有效，不建立持久授权。
pub use crate::models::tool_policy::ToolRisk;
use crate::models::types::ToolContext;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize)]
pub struct PermissionDecision {
    pub allowed: bool,
    pub risk: ToolRisk,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl PermissionDecision {
    /// 构造自动放行的决策(白名单工具用)
    pub fn allowed(risk: ToolRisk, reason: String) -> Self {
        Self {
            allowed: true,
            risk,
            reason,
            code: None,
        }
    }

    pub fn confirm(risk: ToolRisk, reason: String, code: &str) -> Self {
        Self {
            allowed: false,
            risk,
            reason,
            code: Some(code.into()),
        }
    }

    /// 构造带原因码的拒绝决策。
    pub fn denied_with_code(risk: ToolRisk, reason: String, code: &str) -> Self {
        Self {
            allowed: false,
            risk,
            reason,
            code: Some(code.into()),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PendingAuthorizationDecision {
    AllowOnce,
    Deny,
}

#[derive(Default)]
pub struct ToolPermissionManager {
    pub(crate) pending:
        Mutex<HashMap<(String, String), super::permissions_pending::PendingAuthorization>>,
}

impl ToolPermissionManager {
    pub fn in_memory() -> Self {
        Self::default()
    }

    pub fn risk_for(&self, tool: &str) -> ToolRisk {
        super::tool_risk::default_risk(tool)
    }

    pub fn decide(&self, tool: &str, _ctx: &ToolContext) -> PermissionDecision {
        let risk = self.risk_for(tool);
        if risk == ToolRisk::Safe {
            return PermissionDecision::allowed(risk, "酒馆内置只读工具".into());
        }
        let reason = match tool {
            "generate_image" => {
                "请求生成插画，可能消耗额度。需要另行确认付费的引擎请在生图工作台使用。"
            }
            "memory_write" => "即将写入当前故事的记忆",
            "update_variables" | "apply_patch" => "即将更新当前会话的剧情变量",
            "worldbook_update" => "即将写入已启用同步的世界书",
            _ => {
                return PermissionDecision::denied_with_code(
                    risk,
                    "该工具不属于酒馆".into(),
                    "tool_policy_denied",
                )
            }
        };
        PermissionDecision::confirm(risk, reason.into(), "step_confirm")
    }
}

#[cfg(test)]
#[path = "permissions_tests.rs"]
mod tests;
