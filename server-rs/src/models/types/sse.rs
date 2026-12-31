use serde::Serialize;
use serde_json::Value;

use super::TokenUsage;

// ---------- SSE 事件 ----------
/// SSE 事件,serde 序列化为 {"type":"...", ...}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SseEvent {
    Token {
        text: String,
    },
    /// 隐藏草稿(deep/agent 流程第 1 步产物,RPFLOW-1):**不进消息气泡**,
    /// 仅推给前端在 Agent 面板折叠展示(默认隐藏);正文由后续步骤另行生成。
    Draft {
        text: String,
    },
    /// 思考正文增量(推理模型的 reasoning_content / reasoning / <think> 分块,默认由设置项 emit_reasoning 控制透出)
    Reasoning {
        text: String,
    },
    /// 正文整段替换(RP Flow 反思定点修正或回退重试清屏):前端直接替换流式气泡正文,无需等到 Finish 才刷新。
    ContentReplace {
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clear_thinking: Option<bool>,
    },
    Step {
        step: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// 自定义流程(custom 模式)步骤进度;其余模式不携带
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<usize>,
    },
    ToolCall {
        name: String,
        input: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        call_id: Option<String>,
        /// 工具展示意图(render intent):前端据此分派渲染,缺省走 JSON 直出
        #[serde(skip_serializing_if = "Option::is_none")]
        render_kind: Option<String>,
        /// 工具来源(`builtin`/`plugin`/`mcp`;PLGM 3.3 加性字段——前端据此渲染来源徽章,
        /// 旧客户端忽略即可;线格式向后兼容)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<String>,
    },
    /// 工具未获授权，因此没有执行；前端可据此提供会话/角色授权入口。
    ToolAuthorizationRequired {
        name: String,
        risk: crate::models::tool_policy::ToolRisk,
        reason: String,
        run_id: String,
        call_id: String,
        /// 工具来源(`builtin`/`plugin`/`mcp`;PLGM 3.3 加性字段)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<String>,
        /// 待授权调用的精确会话 id(2026-11-06 三档授权加性字段)。
        ///
        /// 任务模式必须靠它回填 resolve(任务虚拟会话不是 `sessions` 表行,
        /// 前端不能拿别的 id 猜);聊天路径也带上,旧客户端忽略即可。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        /// 机器可读原因码:`step_confirm` / `workspace_escape` / 其它裁决码。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        /// 工具入参预览(截断后的 JSON 文本;确认卡展示用)。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input_preview: Option<String>,
    },
    /// 待授权调用的收束通知(2026-11-06 三档授权;与 `ToolAuthorizationRequired` 成对)。
    ///
    /// 为什么需要单独一条:确认卡若只等下一次全量刷新才消失,用户会看到「点了允许但卡还在」,
    /// 或「已超时却还能再点」(随后 resolve 回 409)。本事件让前端立即出队。
    ToolAuthorizationResolved {
        name: String,
        run_id: String,
        call_id: String,
        /// 精确会话 id(任务虚拟会话;聊天路径同样携带)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        /// `allow` | `deny` | `timeout` | `cancelled`
        decision: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    ToolResult {
        name: String,
        output: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        call_id: Option<String>,
        /// 工具展示意图(render intent):前端据此分派渲染,缺省走 JSON 直出
        #[serde(skip_serializing_if = "Option::is_none")]
        render_kind: Option<String>,
        /// 工具来源(`builtin`/`plugin`/`mcp`;PLGM 3.3 加性字段)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<String>,
        /// 本次执行成功落库的回退快照 id(批 D-1 加性字段):写工具且快照开关开时
        /// 才有值,前端把它存进工具调用卡,「回退到此处」按此精确匹配快照;
        /// 旧客户端忽略该字段即可,线格式向后兼容。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snapshot_id: Option<String>,
    },
    /// 酒馆助手变量树同步(每次应用 <UpdateVariable> 补丁后推送最新 stat_data)
    Vars {
        stat_data: Value,
    },
    Interrupted,
    /// 上游请求重试中的提示(HB-4,2026-09-18):连接器在等待重试前发出,
    /// 用户不再面对「界面停几十秒然后报错」的无解释等待。
    /// 非终态事件:成功后照常继续 token/finish,失败时仍以 Error 收尾。
    Retry {
        /// 本次是第几次尝试(1 = 首次重试,即发起第 2 次请求)
        attempt: usize,
        /// 总尝试次数上限(与连接器 MAX_ATTEMPTS 同口径)
        max: usize,
        /// 重试原因(如「上游返回 429 Too Many Requests」),用于界面文案
        reason: String,
    },
    /// 顶层生成错误终态:模型失败/上游错误时发送,取代「空内容 finish 伪装正常结束」。
    /// 前端据此展示错误而非「完成」。
    Error {
        /// 错误码(如 upstream_error / request_timeout / tool_loop_failed)
        code: String,
        message: String,
        /// 是否可重试(网络类错误可重试,鉴权/参数类不可)
        retryable: bool,
    },
    Finish {
        usage: TokenUsage,
        content: String,
        /// 上游 finish_reason(stop / length / content_filter 等;可观测性问题①)。
        /// "length" = 输出被 max_tokens 截断(推理模型常见:reasoning 吃光预算)。
        /// None = 未下发/不适用,序列化时省略(旧客户端忽略即可,线格式向后兼容)。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish_reason: Option<String>,
    },
}
