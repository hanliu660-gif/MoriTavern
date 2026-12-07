use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{TaskStatus, TaskToolAuthorization, TaskTraceRecord, TokenUsage};

// ---------- SSE 事件 ----------
/// 任务事件分类(`SseEvent::Task.kind`,WP4 / 批次 4 / 批次 R4)。
/// 序列化为 snake_case,与前端手写 union `TaskEventKind`(`web/src/api/types.ts`)
/// 逐值对齐——改此处须同步前端 union 与 `tools/check-contract.mjs` 的映射表。
///
/// 用枚举而非 `String`:后端拼错分类名从前只会在前端静默失效(未知 kind 不刷新),
/// 现由编译器拦住;线格式与字符串时代逐字节一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskEventKind {
    /// 任务已创建
    Created,
    /// 任务状态迁移
    Status,
    /// 执行计划更新
    Plan,
    /// 子任务创建 / 状态更新
    Subtask,
    /// token 用量落库
    Usage,
    /// 任务已删除
    Deleted,
    /// LLM 调用落库(批次 3 调用追踪)
    LlmCall,
    /// 主 / 子 agent 状态迁移(批次 4)
    AgentStatus,
    /// 计划待批准(批次 4 plan 模式)
    ApprovalRequired,
    /// 流式正文增量(批次 R4;暂态事件不落库)
    Delta,
    /// 流式正文缓冲重置(TMR3-L2;暂态事件不落库)。
    ///
    /// 任务模式单次调用重试前发射:首次尝试已透出的正文增量无法撤回,重试会从头
    /// 再流一遍;前端收到本事件即清空同 `phase`/`step_index` 的暂态缓冲,避免把
    /// 两次尝试的片段拼成重复正文。权威数据仍以 `llm_call` 落库行为准。
    DeltaReset,
    /// 编排绑定变更(A 批 B3:改绑流程/名单后**重新冻结**快照)。
    ///
    /// 与 `Status` / `Plan` 分开的原因:改绑既不是状态迁移也不是计划更新,它换的是
    /// 「这个任务按哪份编排跑」与 `flow_snapshot`(任务看台的编排徽标据此渲染);
    /// 复用 `Status` 会让「状态没变却收到状态事件」成为常态,读日志的人无从分辨。
    FlowBound,
    /// 任务文件变更台账新增一行(PRODCAP-1 回补;PRODCAP-4 的加性升级)。
    ///
    /// 任务详情的「文件变更」卡片此前靠「打开详情 + 进终态各拉一次」刷新(无实时推送,
    /// 见 PRODCAP-4 状态段);本 kind 落地后改为事件驱动(`loadTaskChanges`)。
    /// `detail` 为人类可读摘要(如「3 个文件变更(2 改 / 1 增)」),权威数据仍以
    /// `GET /api/tasks/{id}/changes` 为准。
    FileChanged,
    /// 任务执行轨迹新增一条(TMSHOW-1,2026-11-01)。
    ///
    /// 与 `AgentStatus` 的分工:`agent_status` 是「一行人类可读进展」(200 字上限,
    /// 只够显示"还在动"),本 kind 携带**可渲染的正文**(思考 / 工具入出参 / 节点产出),
    /// 载荷见 `SseEvent::Task.trace`。
    ///
    /// **落库与广播口径**:轨迹行先写 `task_trace`(含 seq),提交后再广播本事件,
    /// 与其它落库型事件一致;前端收到即把载荷并入本地轨迹缓存(不重拉端点),
    /// 断线后仍可经 `GET /api/tasks/{id}/trace` 补齐。
    Trace,
    /// 任务工具调用等待用户确认(2026-11-06 三档授权;暂态事件不落库)。
    ///
    /// 仅在「逐步」档的写/执行类工具、或「工作区内」档的越界命令出现。载荷见
    /// `SseEvent::Task.tool_authorization`;前端按 `call_id` 入队并展示确认卡。
    /// 不落库的原因:重连后重放旧的待授权会让用户对已超时的调用点头;
    /// 断线恢复走 `GET /api/tasks/{id}/tool-authorizations` 的 pending 快照。
    ToolAuthorizationRequired,
    /// 待授权调用已收束(允许/拒绝/超时/取消;2026-11-06;暂态事件不落库)。
    ///
    /// 载荷见 `SseEvent::Task.tool_authorization_decision`,与上一条成对使用:
    /// 前端据此把确认卡移出队列(不必等下一次全量刷新)。
    ToolAuthorizationResolved,
}

impl TaskEventKind {
    /// 文本形态(与 serde 输出一致;`task_events.kind` 参数化写入与日志用)。
    /// 有单测逐变体比对 serde 输出,两者漂移即红。
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Status => "status",
            Self::Plan => "plan",
            Self::Subtask => "subtask",
            Self::Usage => "usage",
            Self::Deleted => "deleted",
            Self::LlmCall => "llm_call",
            Self::AgentStatus => "agent_status",
            Self::ApprovalRequired => "approval_required",
            Self::Delta => "delta",
            Self::DeltaReset => "delta_reset",
            Self::FlowBound => "flow_bound",
            Self::FileChanged => "file_changed",
            Self::Trace => "trace",
            Self::ToolAuthorizationRequired => "tool_authorization_required",
            Self::ToolAuthorizationResolved => "tool_authorization_resolved",
        }
    }

    /// `as_str` 的逆:把 `task_events.kind` 的文本读回枚举(PRODCAP-1 补拉/回放用)。
    /// 未知值返回 `None`,由调用方降级处理——补拉帧的 kind 落 `None` 时前端
    /// 只透传事件面板、不驱动刷新(与「旧服务端未知分类」同一分支,不静默错刷)。
    /// 与 `as_str` 的互逆由单测全变体往返钉死(`task_service::events` 测试模块)。
    pub fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "created" => Self::Created,
            "status" => Self::Status,
            "plan" => Self::Plan,
            "subtask" => Self::Subtask,
            "usage" => Self::Usage,
            "deleted" => Self::Deleted,
            "llm_call" => Self::LlmCall,
            "agent_status" => Self::AgentStatus,
            "approval_required" => Self::ApprovalRequired,
            "delta" => Self::Delta,
            "delta_reset" => Self::DeltaReset,
            "flow_bound" => Self::FlowBound,
            "file_changed" => Self::FileChanged,
            "trace" => Self::Trace,
            "tool_authorization_required" => Self::ToolAuthorizationRequired,
            "tool_authorization_resolved" => Self::ToolAuthorizationResolved,
            _ => return None,
        })
    }
}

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
    /// 任务模式经引擎事件桥翻译成 `TaskEventKind::ToolAuthorizationResolved`。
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
        /// 任务模式早已据此落库并展示「截断」徽标,聊天路径此前完全丢弃该字段——
        /// 前端把半截回复当正常完成渲染,用户无从察觉。
        /// None = 未下发/不适用,序列化时省略(旧客户端忽略即可,线格式向后兼容)。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish_reason: Option<String>,
    },
    /// 任务模式(task 工作台)事件(WP4):任务生命周期广播,由 TaskService 的
    /// broadcast 通道推送,GET /api/tasks/events 转发为 SSE,取代前端 1s REST 轮询。
    /// 除 task_id 外全部可选,旧客户端缺字段即忽略(向后兼容)。
    Task {
        task_id: String,
        /// 事件分类:created | status | plan | subtask | usage | llm_call | deleted |
        /// agent_status | approval_required | delta
        ///(llm_call:批次 3 调用追踪,task_llm_calls 落库成功后发射,面板据此重拉;
        ///  delta:批次 R4 流式输出,LLM 正文增量经攒批后透出,暂态事件不落库——
        ///  权威数据以 llm_call 落库行/calls 端点为准,见 events.rs emit_delta)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<TaskEventKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<TaskStatus>,
        /// 简短中文说明(供前端事件监控面板展示);kind=delta 时为攒批后的正文增量文本
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// 上游 finish_reason(仅 kind=llm_call 且成功调用携带;可观测性问题①:
        /// "length" 即 max_tokens 截断标记)。None = 不适用/未知,序列化时省略。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish_reason: Option<String>,
        /// 调用归属阶段(批次 R4;仅 kind=delta/llm_call 携带:planner | step |
        /// summarize | summary | agent | subagent | audit | final_audit 等,
        /// 与 task_llm_calls.phase 同口径;前端流式缓冲 key 的前半)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
        /// 调用归属步骤下标(0 起,与 task_llm_calls.step_index 同口径;
        /// 仅步骤类调用携带,非步骤阶段 None 省略;前端缓冲 key 的后半)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step_index: Option<usize>,
        /// 任务内单调事件序号(PRODCAP-1;来源 `task_events.seq`,与该行逐字一致)。
        /// 前端据 `seq > lastSeq + 1` 判定丢帧并补拉;`delta` 为暂态事件不落库,故
        /// **不携带** seq(序列化省略)。None = 未知/不适用。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        /// 事件落库时间(ISO-8601,与 `task_events.created_at` 同源)。
        /// 同样仅落库事件携带;delta 省略。旧客户端忽略本字段(加性,线格式兼容)。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        /// 执行轨迹条目(TMSHOW-1;仅 kind=trace 携带)。
        ///
        /// 加性字段:旧客户端读不到即忽略,不影响既有事件分发;新客户端据此把内容
        /// 并入本地轨迹缓存,免去收到一条轨迹就重拉一次 `/trace` 端点。
        /// `trace.seq` 是轨迹自己的排序键(**与事件 seq 不同源**)。
        ///
        /// **Box 是必需的而不是口味**:`TaskTraceRecord` 含多个 String 级字段,
        /// 内联进本变体后会把 `SseEvent::Task` 撑到 ~362 字节(第二大变体仅 152),
        /// 触发 `clippy::large_enum_variant`(CI 以 `-D warnings` 判红)。
        /// Box 不改变线格式——serde 对 `Box<T>` 是透明代理,序列化结果与内联时逐字节相同。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trace: Option<Box<TaskTraceRecord>>,
        /// 待确认的工具调用(2026-11-06 三档授权;仅 kind=tool_authorization_required 携带)。
        ///
        /// Box 化理由同 `trace`(避免撑大 `SseEvent::Task`);serde 对 `Box<T>` 透明,
        /// 线格式与内联时逐字节相同。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_authorization: Option<Box<TaskToolAuthorization>>,
        /// 待授权调用的收束结果(仅 kind=tool_authorization_resolved 携带)。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_authorization_decision: Option<Box<TaskToolAuthorizationDecision>>,
    },
}

/// 一条待授权调用的收束结果（2026-11-06 三档授权）。
///
/// 与 [`TaskToolAuthorization`] 成对：请求事件带全部字段，收束事件只带身份与结论，
/// 前端按 `(run_id, call_id)` 把卡片移出队列。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskToolAuthorizationDecision {
    pub run_id: String,
    pub call_id: String,
    pub name: String,
    pub session_id: String,
    /// `allow` | `deny` | `timeout` | `cancelled`
    pub decision: String,
    /// 人类可读说明（拒绝原因 / 超时说明），可为空
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}
