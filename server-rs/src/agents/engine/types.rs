// 引擎共享小类型:AbortFlag(中止标志)、AgentRunRequest(运行请求)、
// RunHandle(runs map 值)、RunContext(run_body 内共享可变状态聚合)。
// (自 engine/mod.rs 拆分迁入,纯代码移动,逻辑不变)
// 可见性说明:RunHandle/RunContext 原为 engine/mod.rs 私有条目,此处改为 pub(super)
// (= 对 engine 可见,字段同);AbortFlag 的 tx 字段仍仅本文件内访问,保持私有。
// 可见范围与拆分前完全一致,未放宽。
use super::*;

/// 中止标志(watch channel;true = 已请求中断)
pub struct AbortFlag {
    tx: watch::Sender<bool>,
}

impl AbortFlag {
    // pub(crate):任务引擎(task_engine)需自建中止标志(send_event 的断开置位用;
    // 中断信号本体走任务取消通道,不用本 flag 的接收端)
    pub(crate) fn new() -> (Arc<AbortFlag>, watch::Receiver<bool>) {
        let (tx, rx) = watch::channel(false);
        (Arc::new(AbortFlag { tx }), rx)
    }

    pub fn abort(&self) {
        let _ = self.tx.send(true);
    }
}

#[derive(Debug, Clone)]
pub struct AgentRunRequest {
    pub session_id: String,
    pub character_id: String,
    pub user_input: String,
    pub mode: String, // fast | deep | agent | custom
    pub params: GenerationParams,
    /// 上下文窗口上限(token):历史超出后按时间裁剪(最旧优先丢弃)
    pub max_context_tokens: Option<u32>,
    /// 自定义流程步骤快照(custom 模式;路由层已校验并过滤启用步骤)
    pub flow: Option<Vec<PlanStep>>,
    /// 重生成锚点(阶段六 6f):非 None 时收尾原地更新该 assistant 消息行
    /// (旧内容并入 extra.swipes 版本数组),而不是新增一条消息。
    pub regenerate_assistant_id: Option<i64>,
    /// 续写锚点(Phase 3 Continue):非 None 时跳过新增 user 消息,在目标末条
    /// assistant 回复后无缝续写并原地追加回该消息行。
    pub continue_assistant_id: Option<i64>,
    /// 前端脚本 `injectPrompts` 注册的会话级动态注入提示词(Phase 5 共享契约)
    pub injected_prompts: Vec<crate::models::types::InjectPromptItem>,
    /// 前端隔离沙箱发包钩子（CHAT_COMPLETION_PROMPT_READY + 虚拟 window.fetch）产出的
    /// 零密钥出站覆写载荷：仅作用于主 RP 上游发包，绝不修改本地聊天库历史，不改变目标 URL/Key。
    pub outbound_override: Option<OutboundOverride>,
}

/// 单条出站覆写消息（支持纯文本或 OpenAI 多模态 content 数组，仅放行 data:image/ 图像，防 SSRF）。
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct OutboundOverrideMessage {
    pub role: String,
    pub content: serde_json::Value,
}

/// 区分 JSON 中「字段省略」(`None`) 与「显式传 null」(`Some(None)`)，
/// 确保前端出站钩子传 `reasoning_effort: null` 时能真正清空底栏残留的思考强度。
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}

/// 前端零密钥发包钩子桥返回的出站覆写载荷（白名单字段，Rust 后端二次校验上限与角色）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct OutboundOverride {
    pub messages: Vec<OutboundOverrideMessage>,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub top_p: Option<f64>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// 外层 Some = 显式覆写；内层 Some("low") = 设值，内层 None = 显式移除 reasoning_effort
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub reasoning_effort: Option<Option<String>>,
    /// 省略 stream_options（对齐 ST 自定义端点极简线协议）
    #[serde(default)]
    pub omit_stream_options: bool,
    /// 外部脚本（如双马尾/呼噜/卢克）已完成出站处理时跳过内置 Rust 护甲，防止二次叠加编码
    #[serde(default)]
    pub skip_builtin_route_guard: bool,
}

/// `execute_generation_with_overrides` 的细粒度执行期覆写。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GenerationExecutionOverrides {
    pub skip_builtin_route_guard: bool,
    pub force_omit_stream_options: bool,
}

const MAX_OUTBOUND_OVERRIDE_MESSAGES: usize = 512;
const MAX_OUTBOUND_OVERRIDE_BYTES: usize = 12 * 1024 * 1024;
const MAX_OUTBOUND_OVERRIDE_TOKENS: u32 = 131_072;

impl OutboundOverride {
    /// 白名单校验并转换为 `Vec<LlmMessage>`（绝不放行外链 URL 图像，绝不越界）。
    pub fn validate_and_convert(&self) -> Result<Vec<crate::models::types::LlmMessage>, String> {
        if self.messages.is_empty() {
            return Err("outbound_override.messages 不能为空".into());
        }
        if self.messages.len() > MAX_OUTBOUND_OVERRIDE_MESSAGES {
            return Err(format!(
                "outbound_override.messages 超过上限({MAX_OUTBOUND_OVERRIDE_MESSAGES})"
            ));
        }
        if let Some(t) = self.temperature {
            if !t.is_finite() || !(0.0..=2.0).contains(&t) {
                return Err("outbound_override.temperature 超出范围(0..=2)".into());
            }
        }
        if let Some(p) = self.top_p {
            if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err("outbound_override.top_p 超出范围(0..=1)".into());
            }
        }
        if let Some(m) = self.max_tokens {
            if m == 0 || m > MAX_OUTBOUND_OVERRIDE_TOKENS {
                return Err("outbound_override.max_tokens 超出安全上限".into());
            }
        }
        let mut total_bytes = 0usize;
        let mut out = Vec::with_capacity(self.messages.len());
        for msg in &self.messages {
            let role = msg.role.trim().to_ascii_lowercase();
            let norm_role = match role.as_str() {
                "system" | "user" | "assistant" | "developer" | "tool" => role,
                "model" => "assistant".to_string(),
                _ => return Err(format!("outbound_override 不支持的角色: {}", msg.role)),
            };
            let mut text = String::new();
            let mut images: Vec<crate::models::types::ImageRef> = Vec::new();
            match &msg.content {
                serde_json::Value::String(s) => {
                    total_bytes = total_bytes.saturating_add(s.len());
                    text.push_str(s);
                }
                serde_json::Value::Array(parts) => {
                    for part in parts {
                        let ptype = part.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if ptype == "text" {
                            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                                total_bytes = total_bytes.saturating_add(t.len());
                                if !text.is_empty() && !t.is_empty() {
                                    text.push('\n');
                                }
                                text.push_str(t);
                            }
                        } else if ptype == "image_url" {
                            let url = part
                                .get("image_url")
                                .and_then(|v| v.get("url"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            if !url.starts_with("data:image/") {
                                return Err(
                                    "outbound_override 图像仅允许 data:image/ 内联数据".into()
                                );
                            }
                            total_bytes = total_bytes.saturating_add(url.len());
                            let mime = url
                                .strip_prefix("data:")
                                .and_then(|r| r.split(';').next())
                                .unwrap_or("image/png")
                                .to_string();
                            images.push(crate::models::types::ImageRef {
                                id: format!("hook-img-{}", images.len()),
                                mime,
                                name: format!("hook-{}.png", images.len()),
                                data_url: url.to_string(),
                                label: None,
                            });
                        }
                    }
                }
                serde_json::Value::Null => {}
                _ => return Err("outbound_override.content 仅支持字符串或内容数组".into()),
            }
            if total_bytes > MAX_OUTBOUND_OVERRIDE_BYTES {
                return Err("outbound_override 载荷总大小超过 12MB 上限".into());
            }
            out.push(crate::models::types::LlmMessage {
                role: norm_role,
                content: text,
                reasoning_content: None,
                tool_calls: None,
                tool_call_id: None,
                images,
            });
        }
        Ok(out)
    }

    /// 应用白名单采样参数覆写到 `GenerationParams`。
    pub fn apply_params(&self, params: &mut crate::models::types::GenerationParams) {
        if let Some(t) = self.temperature {
            params.temperature = t;
        }
        if let Some(p) = self.top_p {
            params.top_p = p;
        }
        if let Some(m) = self.max_tokens {
            params.max_tokens = m;
        }
        if let Some(ref effort_opt) = self.reasoning_effort {
            params.reasoning_effort = effort_opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
    }

    /// 校验并将出站覆写应用到本轮请求（含结构化诊断日志，不含凭据）
    pub(crate) fn apply_to_step(
        &self,
        session_id: &str,
        msgs: &mut Vec<crate::models::types::LlmMessage>,
        params: &mut crate::models::types::GenerationParams,
        exec_overrides: &mut GenerationExecutionOverrides,
    ) {
        if let Ok(ov_msgs) = self.validate_and_convert() {
            *msgs = ov_msgs;
            self.apply_params(params);
            exec_overrides.skip_builtin_route_guard = self.skip_builtin_route_guard;
            exec_overrides.force_omit_stream_options = self.omit_stream_options;
            let head: String = msgs
                .first()
                .map(|m| m.content.chars().take(80).collect())
                .unwrap_or_default();
            tracing::info!(
                session_id = %session_id,
                msg_count = msgs.len(),
                skip_builtin_route_guard = self.skip_builtin_route_guard,
                omit_stream_options = self.omit_stream_options,
                temperature = ?params.temperature,
                top_p = ?params.top_p,
                max_tokens = ?params.max_tokens,
                reasoning_effort = ?params.reasoning_effort,
                first_msg_head = %head,
                "outbound_override applied"
            );
        }
    }
}

/// 运行中的句柄(runs map 的值)
pub(super) struct RunHandle {
    pub(super) run_id: uuid::Uuid,
    pub(super) flag: Arc<AbortFlag>,
    pub(super) active: bool,
}

/// 引擎顶层错误:**分类由生产者显式携带**,不再对错误文案做子串猜测
/// (旧 `classify_engine_error` 的字符串匹配路径已于批次 4.3 删除)。
///
/// 生产者两类:
/// - 连接器边界返回的 [`LlmError`](带超时/限流/鉴权/上游/生成分类);
/// - 引擎内部错误(状态机校验、参数非法、工具循环等),无上游分类可用。
///
/// `From<String>` 保留既有内部 `Result<_, String>` 辅助函数的 `?` 用法,
/// 使类型化改动集中在顶层而不重写整条内部链路。
#[derive(Debug, Clone)]
pub enum EngineError {
    /// 中断(用户停止/客户端断开):不是失败,调用方按 abort 标志判定,不发错误终态
    Interrupted,
    /// 连接器返回的已分类上游失败
    Llm(crate::models::llm_error::LlmError),
    /// 引擎内部错误,无上游分类
    Internal(String),
}

impl EngineError {
    /// 面向用户的文案
    pub fn message(&self) -> &str {
        match self {
            EngineError::Interrupted => "生成已中断",
            EngineError::Llm(e) => e.message(),
            EngineError::Internal(m) => m,
        }
    }

    /// SSE `Error.code` 线格式错误码;无上游分类的内部/中断错误归为 `generation_failed`。
    pub fn error_code(&self) -> &'static str {
        use crate::models::llm_error::LlmErrorKind;
        match self {
            EngineError::Llm(e) => e.code(),
            EngineError::Interrupted | EngineError::Internal(_) => LlmErrorKind::Generation.code(),
        }
    }

    /// 是否可重试:仅已分类的上游失败按分类判定(内部错误/中断不可重试)。
    pub fn retryable(&self) -> bool {
        match self {
            EngineError::Llm(e) => e.retryable(),
            EngineError::Interrupted | EngineError::Internal(_) => false,
        }
    }

    /// 内部/中断错误 → 无分类;连接器失败 → Some(分类)
    pub fn error_kind(&self) -> Option<crate::models::llm_error::LlmErrorKind> {
        match self {
            EngineError::Llm(e) => Some(e.kind()),
            EngineError::Interrupted | EngineError::Internal(_) => None,
        }
    }
}

impl From<crate::models::llm_error::LlmError> for EngineError {
    fn from(e: crate::models::llm_error::LlmError) -> Self {
        EngineError::Llm(e)
    }
}

impl From<String> for EngineError {
    fn from(e: String) -> Self {
        EngineError::Internal(e)
    }
}

#[cfg(test)]
mod outbound_override_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn outbound_override_converts_text_and_inline_images_and_blocks_http_ssrf() {
        let ok_ov = OutboundOverride {
            messages: vec![
                OutboundOverrideMessage {
                    role: "system".into(),
                    content: json!("sys"),
                },
                OutboundOverrideMessage {
                    role: "user".into(),
                    content: json!([
                        { "type": "text", "text": "hello" },
                        { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
                    ]),
                },
            ],
            temperature: Some(0.9),
            top_p: Some(1.0),
            max_tokens: Some(65536),
            reasoning_effort: Some(None),
            omit_stream_options: true,
            skip_builtin_route_guard: true,
        };
        let converted = ok_ov.validate_and_convert().expect("valid override");
        assert_eq!(converted.len(), 2);
        assert_eq!(converted[0].role, "system");
        assert_eq!(converted[1].content, "hello");
        assert_eq!(converted[1].images.len(), 1);
        assert_eq!(converted[1].images[0].mime, "image/png");

        let bad_ssrf = OutboundOverride {
            messages: vec![OutboundOverrideMessage {
                role: "user".into(),
                content: json!([
                    { "type": "image_url", "image_url": { "url": "http://127.0.0.1:8080/secret" } }
                ]),
            }],
            ..Default::default()
        };
        assert!(bad_ssrf.validate_and_convert().is_err());

        let bad_role = OutboundOverride {
            messages: vec![OutboundOverrideMessage {
                role: "root".into(),
                content: json!("x"),
            }],
            ..Default::default()
        };
        assert!(bad_role.validate_and_convert().is_err());
    }

    #[test]
    fn outbound_override_reasoning_effort_distinguishes_omitted_null_and_value() {
        let omitted: OutboundOverride = serde_json::from_value(json!({
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .expect("omitted");
        assert_eq!(omitted.reasoning_effort, None);

        let cleared: OutboundOverride = serde_json::from_value(json!({
            "messages": [{"role": "user", "content": "hi"}],
            "reasoning_effort": null
        }))
        .expect("null clears");
        assert_eq!(cleared.reasoning_effort, Some(None));

        let set_low: OutboundOverride = serde_json::from_value(json!({
            "messages": [{"role": "user", "content": "hi"}],
            "reasoning_effort": "medium"
        }))
        .expect("value sets");
        assert_eq!(set_low.reasoning_effort, Some(Some("medium".to_string())));

        let mut params = crate::models::types::GenerationParams {
            temperature: 0.8,
            top_p: 0.9,
            max_tokens: 1024,
            stop: None,
            tools: Vec::new(),
            max_tool_rounds: None,
            tool_choice: crate::models::types::ToolChoice::Auto,
            connection_id: None,
            parallel_tool_calls: None,
            step_budget: None,
            semantic_guard: None,
            response_format: None,
            focused_action: false,
            reasoning_effort: Some("high".to_string()),
        };
        omitted.apply_params(&mut params);
        assert_eq!(params.reasoning_effort.as_deref(), Some("high"));
        set_low.apply_params(&mut params);
        assert_eq!(params.reasoning_effort.as_deref(), Some("medium"));
        cleared.apply_params(&mut params);
        assert_eq!(params.reasoning_effort, None);
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// run_body 内共享可变状态的聚合(供阶段拆分函数按字段借用,避免长参数列表)。
/// 各字段均为 &mut,调用方在同一函数内可对结构体的不同字段做 disjoint borrow
/// (如构建消息时同时可变借用 session_vars 与 assistant_vars)。
pub(super) struct RunContext<'a> {
    pub(super) assistant_vars: &'a mut AssistantVars,
    pub(super) session_vars: &'a mut HashMap<String, String>,
    /// 7 作用域变量(计划二):渲染/宏展开的作用域读写目标;收尾统一落库。
    /// Arc<Mutex> 共享:阶段三 3b 脚本执行(EvalBridge)经 clone 共享同一容器,
    /// 脚本对 global/character/script 等作用域的写回随收尾 take_others 一并落库。
    pub(super) scopes: Arc<Mutex<crate::parsing::scopes::ScopeVars>>,
    pub(super) llm_messages: &'a mut Vec<LlmMessage>,
    pub(super) total_usage: &'a mut TokenUsage,
    /// 最后一步生成的 finish_reason(可观测性问题①,2026-09-15):步骤循环每轮
    /// 用 `result.finish_reason` 覆盖(与 content 的覆盖语义一致),收尾据此判定
    /// 聊天回复是否被 max_tokens 截断,并透出到 SseEvent::Finish / 落库 extra。
    pub(super) last_finish_reason: Option<String>,
    /// 本轮是否因 token 预算上限而停止工具循环(HB-1):步骤循环逐轮覆盖,
    /// 收尾据此在落库消息 extra 里写 budget_exceeded(刷新后仍能看出停止原因)。
    pub(super) budget_stopped: bool,
    /// 本轮正文步累积的思考过程文本(Phase 2 · P2-2):收尾写入消息 extra.thinking 与 swipe 快照。
    pub(super) last_thinking: String,
    /// 延迟到 Finish 后执行的后台归档作业(Phase 2 · P1-3):避免 archive 步卡住玩家阅读与输入。
    pub(super) deferred_archive: Option<super::DeferredArchive>,
    /// 本轮主聊天生成的路由体检报告(只读观测;收尾写入 message.extra.route_health)
    pub(super) last_route_health: Option<super::route_health::RouteHealthReport>,
}
