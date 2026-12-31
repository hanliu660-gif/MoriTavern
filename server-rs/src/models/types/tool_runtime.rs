use serde::Serialize;
use serde_json::Value;
// ---------- 工具 ----------
#[derive(Debug, Clone, Serialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}
/// 工具调用绑定服务端校验过的角色和会话。
#[derive(Debug, Clone, Default)]
pub struct ToolContext {
    pub session_id: String,
    pub character_id: String,
}

pub type ToolExecutor = std::sync::Arc<
    dyn Fn(Value, ToolContext) -> futures::future::BoxFuture<'static, Result<String, String>>
        + Send
        + Sync,
>;

/// 已装载的脚本执行体（**L1 契约**）。
///
/// 2026-09-14 从 `scripts/loader.rs`（L3）下沉至此。理由：`services::script_authorization_service`
/// （L2）需要用它计算脚本内容哈希（授权门），若类型留在 L3，就构成 `L2→L3` 越代依赖
/// （规则 J 实测检出）。它是纯数据形状、无行为，与 `ToolDefinition` 同类。
///
/// 字段语义与 `scripts::loader::collect_enabled_scripts` 的产出保持一致。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedScript {
    pub id: String,
    pub name: String,
    pub content: String,
    /// script 作用域变量（data）
    pub data: Value,
}
