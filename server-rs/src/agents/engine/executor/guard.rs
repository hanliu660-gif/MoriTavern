use crate::models::types::ToolDefinition;

/// 模型只能请求本轮实际下发的工具，后台自动归档还有独立的范围限制。
#[derive(Clone, Copy)]
pub(crate) struct ToolGate<'a> {
    definitions: &'a [ToolDefinition],
    pub no_ui_authorization: bool,
}

impl<'a> ToolGate<'a> {
    pub(crate) fn chat(definitions: &'a [ToolDefinition]) -> Self {
        Self {
            definitions,
            no_ui_authorization: false,
        }
    }
    pub(crate) fn archive(definitions: &'a [ToolDefinition]) -> Self {
        Self {
            definitions,
            no_ui_authorization: true,
        }
    }
    pub(crate) fn authorizes(&self, name: &str) -> bool {
        let names = if self.no_ui_authorization {
            crate::tools::tool_sets::ARCHIVE_TOOLS
        } else {
            crate::tools::tool_sets::STORY_TOOLS
        };
        names.contains(&name) && self.definitions.iter().any(|d| d.name == name)
    }
    pub(crate) fn excludes(&self, name: &str) -> bool {
        !self.authorizes(name)
    }
}

pub(crate) fn budget_reached(used_tokens: i64, budget: u32) -> bool {
    budget > 0 && used_tokens >= budget as i64
}

/// 预算收尾时的正文选择(纯函数便于单测):本轮正文非空即用它;本轮只有工具调用
/// (工具型模型的常见形态)则回退到最近一次非空正文——预算的承诺是「带着已有产出收尾」,
/// 回一个空串会被上游判成「返回空内容」,与承诺相反。
/// 两者都空时如实返回空串(不伪造正文,口径同提交 2 的「不伪造成果」)。
pub(crate) fn budget_stop_content(current: String, last_non_empty: &str) -> String {
    if current.trim().is_empty() {
        last_non_empty.to_string()
    } else {
        current
    }
}

pub(crate) fn resolve_max_rounds(configured: Option<u32>) -> Option<usize> {
    match configured {
        Some(0) => Some(32),
        Some(n) => Some(n.max(1) as usize),
        None => Some(32),
    }
}
