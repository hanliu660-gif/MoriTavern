//! 本轮生成与工具选择的内部契约，不是设置或 HTTP 线格式。
use super::ToolDefinition;

/// 工具选择策略(function calling):决定模型是否/如何调用工具。
/// OpenAI 兼容语义:auto = 模型自行决定;none = 禁止调用;required = 强制调用(至少一个);
/// function(name) = 强制调用指定工具。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ToolChoice {
    #[default]
    Auto,
    None,
    Required,
    Function(String),
}

/// 结构化输出请求(2026-10-03 能力位接入;VISION-L6 收口)。
/// 调用方声明「本产物希望是 JSON」的**意图**,是否真正下发协议参数由连接器
/// 按自身能力位(`ConnectorCapabilities::supports_structured_output`)与方言决定:
/// chat 方言下发 `response_format:{type:"json_object"}`、responses 下发
/// `text.format`,anthropic 无等价参数不下发(维持提示词契约路径)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseFormat {
    /// JSON 模式(OpenAI json_object 语义;要求提示词里出现「JSON」字样)
    Json,
}

#[derive(Debug, Clone)]
pub struct GenerationParams {
    pub temperature: f64,
    pub top_p: f64,
    pub max_tokens: u32,
    pub stop: Option<Vec<String>>,
    /// 工具定义(function calling);空 = 不启用工具
    pub tools: Vec<ToolDefinition>,
    /// 工具循环默认最多 32 轮。显式设置正数时按上限停止。
    pub max_tool_rounds: Option<u32>,
    /// 工具选择策略;默认 Auto(保持原行为)。None/Required/Function 仅 tools 非空时生效。
    pub tool_choice: ToolChoice,
    /// 该调用走哪一套连接(`ConnectionProfile.id`;None = 默认连接)。
    pub connection_id: Option<String>,
    /// 是否允许模型单轮返回多个工具调用(None = 使用后端默认)
    pub parallel_tool_calls: Option<bool>,
    /// 状态生成可以请求结构化响应。
    pub response_format: Option<ResponseFormat>,
    /// 用户显式指定的思考强度（None = 跟随模型默认；仅允许 "low" | "medium" | "high"，
    /// 刻意拒绝 "none"/"0" 以防 Gemini/思考模型返回 `400 Budget 0 is invalid`）。
    pub reasoning_effort: Option<String>,
}

/// 动态注入提示词位置(对齐 ST `extension_prompt_types` 与 TavernHelper `injectPrompts`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectPromptPosition {
    None,
    BeforeChat,
    InChat,
    AfterChat,
}

/// 动态注入提示词条目(供 `/api/chat/send` 的 `injected_prompts` 与 `/api/chat/generate-raw` 的 `injects` 共用)
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct InjectPromptItem {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub content: String,
    /// 支持 `"system"|"user"|"assistant"` 或 ST 数字角色 `0|1|2`
    #[serde(default)]
    pub role: Option<serde_json::Value>,
    /// 支持 `"before_chat"|"in_chat"|"after_chat"|"none"` / `"before"|"after"` 或 ST 数字 `-1|0|1|2`
    #[serde(default)]
    pub position: Option<serde_json::Value>,
    #[serde(default)]
    pub depth: Option<i64>,
    #[serde(default)]
    pub order: Option<i64>,
    #[serde(default)]
    pub should_scan: Option<bool>,
}

impl InjectPromptItem {
    pub fn normalized_role(&self) -> &'static str {
        match self.role.as_ref() {
            Some(serde_json::Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                "user" | "1" => "user",
                "assistant" | "2" => "assistant",
                _ => "system",
            },
            Some(serde_json::Value::Number(n)) => match n.as_i64() {
                Some(1) => "user",
                Some(2) => "assistant",
                _ => "system",
            },
            _ => "system",
        }
    }

    pub fn normalized_position(&self) -> InjectPromptPosition {
        match self.position.as_ref() {
            Some(serde_json::Value::Number(n)) => match n.as_i64() {
                Some(-1) => InjectPromptPosition::None,
                Some(0) => InjectPromptPosition::AfterChat,
                Some(2) => InjectPromptPosition::BeforeChat,
                _ => InjectPromptPosition::InChat,
            },
            Some(serde_json::Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                "none" | "-1" => InjectPromptPosition::None,
                "before" | "before_chat" | "before_prompt" | "2" => {
                    InjectPromptPosition::BeforeChat
                }
                "after" | "after_chat" | "after_prompt" | "in_prompt" | "0" => {
                    InjectPromptPosition::AfterChat
                }
                _ => InjectPromptPosition::InChat,
            },
            _ => InjectPromptPosition::InChat,
        }
    }

    pub fn effective_depth(&self) -> usize {
        self.depth.unwrap_or(0).max(0) as usize
    }

    pub fn effective_order(&self) -> i64 {
        self.order.unwrap_or(100)
    }
}
