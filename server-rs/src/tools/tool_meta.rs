//! 工具用途及前端渲染提示。
#[cfg(test)]
pub(crate) fn tool_when_for_test(name: &str) -> String {
    tool_when(name)
}

pub(crate) fn tool_when(name: &str) -> String {
    match name {
        "read" => "需要核对当前角色或世界书设定时查询。",
        "calculator" => "执行算术运算。",
        "role" => "掷骰子或按范围抽取随机数。",
        "memory_read" => "回顾当前故事的记忆。",
        "memory_write" => "有长期价值的事实经确认后写入记忆。",
        "generate_image" => "仅在用户要求插画时生成，可能消耗额度。",
        "censor_text" => "检查本轮输出的敏感词。",
        "revise_passage" => "仅修改指定正文段落。",
        "get_state" => "查询当前剧情状态。",
        "update_variables" => "按剧情变动请求修改变量。",
        "apply_patch" => "先核对剧情状态，再按契约更新。",
        "worldbook_update" => "仅在归档时同步已启用的词条。",
        _ => "",
    }
    .to_string()
}

pub fn render_kind_for(name: &str) -> Option<&'static str> {
    match name {
        "read" => Some("read"),
        "generate_image" => Some("image"),
        _ if super::tool_risk::explicit_risk(name).is_some() => Some("generic"),
        _ => None,
    }
}
