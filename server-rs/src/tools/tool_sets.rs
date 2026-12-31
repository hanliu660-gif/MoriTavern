//! 同一轮发送给模型与允许执行的工具必须来自同一份名单。
use crate::models::types::ToolDefinition;
pub const REFLECT: &[&str] = &["censor_text", "revise_passage"];
pub const ARCHIVE_TOOLS: &[&str] = &["read", "worldbook_update"];
pub const META_TOOLS: &[&str] = &["worldbook_update", "revise_passage"];
pub const STORY_TOOLS: &[&str] = &[
    "read",
    "role",
    "calculator",
    "memory_read",
    "memory_write",
    "update_variables",
    "get_state",
    "apply_patch",
    "generate_image",
    "censor_text",
];

pub fn exclude_meta(defs: Vec<ToolDefinition>) -> Vec<ToolDefinition> {
    filter_by_const(defs, STORY_TOOLS)
}
pub fn is_readonly_probe_tool(name: &str) -> bool {
    matches!(name, "get_state" | "read" | "memory_read")
}
pub fn is_write_like_tool(name: &str) -> bool {
    matches!(
        name,
        "update_variables" | "memory_write" | "apply_patch" | "worldbook_update"
    )
}
pub fn state_anchor_arg(name: &str) -> Option<&'static str> {
    match name {
        "read" => Some("name"),
        "worldbook_update" => Some("topic"),
        "update_variables" | "apply_patch" => Some("paths"),
        _ => None,
    }
}

pub fn filter_by_names(defs: Vec<ToolDefinition>, names: &[String]) -> Vec<ToolDefinition> {
    defs.into_iter()
        .filter(|d| names.iter().any(|n| n == &d.name))
        .collect()
}

/// 按 &str 常量白名单过滤(defs 顺序保留)
pub fn filter_by_const(defs: Vec<ToolDefinition>, names: &[&str]) -> Vec<ToolDefinition> {
    defs.into_iter()
        .filter(|d| names.contains(&d.name.as_str()))
        .collect()
}
