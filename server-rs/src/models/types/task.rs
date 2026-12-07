use serde::{Deserialize, Serialize};

use crate::models::tool_policy::{TaskAuthorizationMode, ToolRisk};

// ---------- 任务模式(task 工作台) ----------
/// 任务执行模式(tasks.task_mode 列,批次 4 六模式)。序列化/落盘均为 snake_case
/// 文本;旧行缺省 'legacy',行为与六模式引入前逐字节一致。语义见 docs/功能.md。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskRunMode {
    /// 三段式:规划 → 逐步执行 → 汇总(既有行为,默认)
    Legacy,
    /// 单主 agent 工具自循环(run_tool_loop,工具集按 task_tool_policy 编译)
    Solo,
    /// solo + 子 agent 工具化(agent_depth+1 深度守卫)
    Multi,
    /// 只规划不执行:产出计划进 planned 待批准,批准后按计划逐步骤续跑
    Plan,
    /// 多主 agent 分工(2~4 主,每主 1~4 子目标)+ 审计终审升华
    Team,
    /// 自定义流程(AgentFlowConfig 步骤序列,轻量 step 执行器)
    Custom,
}

impl TaskRunMode {
    /// 文本形态(与 serde 输出一致;DB 参数化写入与日志用)
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Solo => "solo",
            Self::Multi => "multi",
            Self::Plan => "plan",
            Self::Team => "team",
            Self::Custom => "custom",
        }
    }

    /// DB 读取容错:未知值(未来版本/异常行)记 warn 回退 Legacy,不 panic 不丢行。
    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "legacy" => Self::Legacy,
            "solo" => Self::Solo,
            "multi" => Self::Multi,
            "plan" => Self::Plan,
            "team" => Self::Team,
            "custom" => Self::Custom,
            _ => {
                tracing::warn!(value = s, "未知 task_mode,回退 legacy");
                Self::Legacy
            }
        }
    }

    /// 严格解析(API 入参用):未知值返回 None,由调用方回 400「未知任务模式」;
    /// DB 读取请用 from_str_lossy(容错回退,不丢行)。
    pub fn from_str_strict(s: &str) -> Option<Self> {
        match s {
            "legacy" => Some(Self::Legacy),
            "solo" => Some(Self::Solo),
            "multi" => Some(Self::Multi),
            "plan" => Some(Self::Plan),
            "team" => Some(Self::Team),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// TaskRecord.task_mode 的 serde 缺省(旧 JSON 无此字段 = legacy)
fn task_default_run_mode() -> TaskRunMode {
    TaskRunMode::Legacy
}

/// plan 模式**批准时**选择的执行方式(2026-09-17)。
///
/// 背景:批准后固定走 ApprovedPlanExecutor 逐步骤执行,用户无法选择「用别的模式
/// 消化这份计划」。本枚举即批准界面新增的选项,只作用于**本次批准续跑**,
/// 不改 `tasks.task_mode`(仍为 plan——那记录的是「任务当初怎么产出的计划」)。
///
/// 可选值刻意排除两个:
///   - `legacy`:自带规划阶段,会与已批准计划重复劳动;
///   - `plan`:会再规划一遍回到 planned,**死循环**(批次 4.3 回归的根因)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskApproveExecMode {
    /// 按已批准计划逐步执行(默认;ApprovedPlanExecutor,每步独立 agent 调用 + 汇总)
    ApprovedPlan,
    /// 单主 agent 工具自循环:已批准计划作目标上下文整体执行
    Solo,
    /// 多 agent(agent_depth+1):已批准计划作目标上下文整体执行
    Multi,
    /// 团队协作:已批准计划作目标上下文,由团队自行规划分工与审计
    Team,
    /// 自定义流程:已批准计划作任务目标(需已启用流程,否则报错)
    Custom,
}

impl TaskApproveExecMode {
    /// 文本形态(与 serde 输出一致;日志用)
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ApprovedPlan => "approved_plan",
            Self::Solo => "solo",
            Self::Multi => "multi",
            Self::Team => "team",
            Self::Custom => "custom",
        }
    }

    /// 严格解析(API 入参用):未知值返回 None,由调用方回 400。
    /// 缺省(不传)由调用方映射为 ApprovedPlan——保证既有客户端行为不变。
    pub fn from_str_strict(s: &str) -> Option<Self> {
        match s {
            "approved_plan" => Some(Self::ApprovedPlan),
            "solo" => Some(Self::Solo),
            "multi" => Some(Self::Multi),
            "team" => Some(Self::Team),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// 是否为「按计划逐步执行」(默认路径;非默认路径的计划将由该模式自行重写)
    pub fn is_approved_plan(&self) -> bool {
        matches!(self, Self::ApprovedPlan)
    }
}

/// 终态追加指令的作用模式(批次 R2b+,2026-09-10 实跑修复 F5)。
/// 序列化为 snake_case 文本;`append`(默认)为历史行为,`replace` 用新产出整体
/// 替换原 result,支持「压缩 / 重写 / 改前面」这类 append 无法表达的指令。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskFollowupMode {
    /// 追加:新产出以「追加 N」段附加到 result 末尾(历史行为,默认)
    Append,
    /// 替换:新产出整体替换 result(段标「修订 N」)
    Replace,
}

impl TaskFollowupMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Append => "append",
            Self::Replace => "replace",
        }
    }

    /// 严格解析(API 入参用):缺省/空 = Append;未知值返回 None 由调用方回 400。
    /// 与 TaskRunMode 口径一致:入参严格、无容错回退。
    pub fn from_str_strict(s: &str) -> Option<Self> {
        match s {
            "append" => Some(Self::Append),
            "replace" => Some(Self::Replace),
            _ => None,
        }
    }
}

/// 任务状态(tasks.status 列)。序列化输出与 DB 落盘均为 snake_case 文本,
/// 与历史 String 形态逐字节一致(API JSON 与存量数据零变化;TS 侧同名 union 对齐)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    /// LLM 规划拆解中(run 入口至首步执行前)
    Planning,
    Running,
    /// 计划已产出、待用户批准(plan 模式特有;批准后转 planning 续跑,放弃走 stop)
    Planned,
    Done,
    /// 部分完成(含 error 步骤但成果已产出)
    Partial,
    Error,
    /// 用户停止(stop)
    Ended,
}

impl TaskStatus {
    /// 文本形态(与 serde 输出一致;DB 参数化写入与日志用)
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Planning => "planning",
            Self::Running => "running",
            Self::Planned => "planned",
            Self::Done => "done",
            Self::Partial => "partial",
            Self::Error => "error",
            Self::Ended => "ended",
        }
    }

    /// DB 读取容错:历史/异常行的未知值记 warn 并回退 Pending,不 panic 不丢行。
    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "pending" => Self::Pending,
            "planning" => Self::Planning,
            "running" => Self::Running,
            "planned" => Self::Planned,
            "done" => Self::Done,
            "partial" => Self::Partial,
            "error" => Self::Error,
            "ended" => Self::Ended,
            _ => {
                tracing::warn!(
                    r#type = "task_status",
                    value = s,
                    "任务状态未知值,回退 pending"
                );
                Self::Pending
            }
        }
    }
}

/// 任务计划步骤状态(tasks.plan JSON 数组内 TaskStep.status)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStepStatus {
    Pending,
    Running,
    Done,
    /// 部分完成：工具循环被空转守卫(只读/无进展/语义/重复调用)提前截断。
    /// 带已有产出收尾,但不得声称完成(SKY-6 第 2 项,2026-10-24)。
    Partial,
    Error,
}

impl TaskStepStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Done => "done",
            Self::Partial => "partial",
            Self::Error => "error",
        }
    }

    /// 容错同 TaskStatus::from_str_lossy;plan JSON 反序列化经 de_step_status_lossy 走此处。
    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "done" => Self::Done,
            "partial" => Self::Partial,
            "error" => Self::Error,
            _ => {
                tracing::warn!(
                    r#type = "task_step_status",
                    value = s,
                    "任务状态未知值,回退 pending"
                );
                Self::Pending
            }
        }
    }
}

/// 任务子任务状态(task_subtasks.status 列)。pending 无写入点,仅 stop 的防御性比较保留。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSubtaskStatus {
    Pending,
    Running,
    Done,
    Error,
    Ended,
}

impl TaskSubtaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Done => "done",
            Self::Error => "error",
            Self::Ended => "ended",
        }
    }

    /// 是否终态(done/error/ended):终态不再被后续状态写入改写,首次进入时记 finished_at。
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Error | Self::Ended)
    }

    /// 容错同 TaskStatus::from_str_lossy。
    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "done" => Self::Done,
            "error" => Self::Error,
            "ended" => Self::Ended,
            _ => {
                tracing::warn!(
                    r#type = "task_subtask_status",
                    value = s,
                    "任务状态未知值,回退 pending"
                );
                Self::Pending
            }
        }
    }
}

/// TaskStep.status 容错反序列化:LLM 产出的 plan JSON 里 status 偶发未知值
/// (或旧版执行期写入的中间态),严格 derive 会让整个 plan 解析失败;
/// 先读 String 再 from_str_lossy 回退 Pending。字段缺失仍走 #[serde(default)]。
fn de_step_status_lossy<'de, D>(deserializer: D) -> Result<TaskStepStatus, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    Ok(TaskStepStatus::from_str_lossy(&s))
}

/// 任务计划步骤(plan 以 JSON 数组存于 tasks.plan 列)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskStep {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub goal: String,
    /// pending | running | done | error(类型化为 TaskStepStatus;未知值容错回退 Pending)
    #[serde(
        default = "task_step_default_status",
        deserialize_with = "de_step_status_lossy"
    )]
    pub status: TaskStepStatus,
    #[serde(default)]
    pub result: String,
    /// 该行对应的**流程节点 id**(custom 模式填 `PlanStep.id`;其余模式为 None)。
    ///
    /// 为什么需要它:plan 行由**过滤后的启用步骤**构造(`task_engine/custom.rs`),
    /// 于是 plan 下标 ≠ 流程数组下标——界面上问「这一行是哪个节点」只能靠 id,
    /// 按下标对齐会在停用中间步骤时错位(`遗留.md` IFW-5)。
    ///
    /// 加性字段:`skip_serializing_if` 让 None 时**整键省略**,故 legacy/solo/multi/
    /// plan/team 的 plan JSON 与存量 custom 任务逐字节不变,旧客户端反序列化也不受影响。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    /// 本步骤声明负责的工作区相对文件(TMR-4;team 规划器写入,其余模式为空)。
    ///
    /// 用途:运行期按文件级所有权拒绝跨主写(TMR-4),终态按它校验「必需文件是否缺失」
    /// (TMR-6)。路径已由 team 解析侧用 `models::ownership::normalize_workspace_rel`
    /// 清洗(相对、无 `..`、无通配符、Windows 小写化)。
    ///
    /// 加性字段:空时整键省略,故存量 plan JSON 逐字节不变;前端 `TaskStep.files?`
    /// 按可选容错。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

fn task_step_default_status() -> TaskStepStatus {
    TaskStepStatus::Pending
}

impl Default for TaskStep {
    fn default() -> Self {
        TaskStep {
            name: String::new(),
            goal: String::new(),
            status: TaskStepStatus::Pending,
            result: String::new(),
            node_id: None,
            files: Vec::new(),
        }
    }
}

/// 任务记录(任务工作台的一等公民)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: String,
    pub title: String,
    /// 状态机见 TaskStatus doc:pending | planning | running | done | partial | error | ended
    #[serde(default = "task_default_status")]
    pub status: TaskStatus,
    #[serde(default)]
    pub plan: Vec<TaskStep>,
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub error: String,
    /// 执行者人设角色 id(空 = 通用执行者)。**兼容字段**:执行者改由
    /// `executor_id` 承担(独立执行者库),此列仅供旧任务回退读取——
    /// 新任务不再写它,旧任务重跑仍按原语义注入角色人设(见 prompt.rs 的分支顺序)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// 执行模式(批次 4;缺省 legacy,旧客户端/旧行零变化)
    #[serde(default = "task_default_run_mode")]
    pub task_mode: TaskRunMode,
    /// 执行者 id(执行者库;空 = 通用执行者)。指向 data/task_executors.json。
    /// 与 character_id 的分支优先级:executor_id 命中时用执行者指令,角色卡不参与。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor_id: Option<String>,
    /// **任务绑定的流程 id**(二维批次 5a;空 = 跟随当前流程,旧客户端/旧行零变化)。
    ///
    /// 绑定即冻结:创建时按该 id 落一份 `tasks.flow_snapshot`(见
    /// `services::agent_flow_service::FlowSnapshot`),此后改流程/换当前流程都不影响
    /// 这个任务——这是「文档化的行为漂移」的收口点。未绑定的任务不落这份快照,
    /// 执行开始时才按当时的当前流程捕获一次(语义与旧版一致)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_id: Option<String>,
    /// **对比模式的可调用流程名单**(二维批次 7b;空 = 强制模式,旧客户端/旧行零变化)。
    ///
    /// 非空即「根流程照常执行 + 名单内流程作为 `run_flow` 工具释放给根流程的宽松节点」:
    /// 模型在工具循环里自主调用某套流程、取回其成果(D9 拍板取「甲」)。
    /// 与 `flow_id` 相互独立——`flow_id` 仍是**根流程**(缺省 = 跟随当前流程),
    /// 名单只决定「哪些流程可被调用」;根流程自身即使出现在名单里也不可被调用
    /// (调用链环守卫必然拒绝,故创建期即 400)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_ids: Option<Vec<String>>,
    /// **任务级连接**(A 批 B1;空 = 跟随设置的默认连接,旧客户端/旧行零变化)。
    ///
    /// 语义:该任务**所有** LLM 调用的**缺省连接**(指向 `settings.json` 的
    /// `connections[].id`);节点级 `PlanStep.connection_id` 仍然优先。与 `task_mode`
    /// 无关——它绑的是 provider 而非编排,故六种模式一律适用。
    ///
    /// 创建期**校验引用存在且启用**(400 点名连接):任务不可跨机搬运(对照流程库的
    /// 「保存期不校验引用」——那是为可移植性让路),即时校验更友好。运行期引用失效
    /// (连接被删/被停用)按 5b 口径**明确报错,不静默回退默认连接**。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    /// **任务绑定的工作区**(编码通道批次;空 = 未绑定,旧客户端/旧行零变化)。
    ///
    /// 语义:创建期就绪冻结的**绝对路径**——创建时校验「已存在的目录 + canonicalize
    /// 成功 + 与 DATA_DIR 互不包含」,落库的是 canonicalize 后的结果,此后不再解析
    /// 用户输入。绑定后任务获得工作区文件工具族(`fs_*`)并让 bash 的缺省 cwd 落在
    /// 工作区内;未绑定的任务两者都不给(见 `services/task_engine/tool_policy.rs`)。
    /// 该列追加在表尾,旧库经 `migration::ensure_tasks_workspace_column` 幂等补列。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// **任务模式工具授权档位**(2026-11-06 三档授权)。
    ///
    /// 创建期显式选择并落库:`step`(写/执行类逐条确认)/ `workspace`(工作区内自动
    /// 放行,越界转确认)/ `auto`(任务策略内全部自动执行,屏幕/输入类仍拒)。
    /// `None` = 旧任务/旧客户端,保持改动前的 `deny_dangerous` 行为——旧行零回填。
    /// 列追加在表尾,旧库经 `migration::ensure_tasks_tool_authorization_column` 幂等补列。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_authorization: Option<TaskAuthorizationMode>,
}

/// 一条等待用户确认的任务工具调用（逐步档 / 工作区内越界）。
///
/// 同时用于：① `SseEvent::Task.tool_authorization` 实时载荷；②
/// `TaskDetailResponse.pending_authorizations` 断线/刷新恢复；③ 权限管理器的
/// pending 快照。`session_id` 必须是**精确**的任务虚拟会话 id（`task:{id}` /
/// `task:{id}:main:{n}` / `task:{id}:{phase}:{step}`），resolve 时按它与工具名精确匹配。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskToolAuthorization {
    pub name: String,
    pub risk: ToolRisk,
    pub reason: String,
    pub run_id: String,
    pub call_id: String,
    pub session_id: String,
    /// 机器可读原因码：`step_confirm` / `workspace_escape` / 其它裁决码。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// 工具入参预览（截断后的 JSON 文本；不保证完整，仅供确认卡展示）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_preview: Option<String>,
}

fn task_default_status() -> TaskStatus {
    TaskStatus::Pending
}

/// 任务子任务(独立于 agent_subtasks:任务 id 非 sessions 外键,故单独建表)
#[derive(Debug, Clone, Serialize)]
pub struct TaskSubtaskRecord {
    pub id: String,
    pub task_id: String,
    pub name: String,
    pub instruction: String,
    /// pending | running | done | error | ended
    pub status: TaskSubtaskStatus,
    pub result: String,
    pub error: String,
    pub created_at: String,
    pub updated_at: String,
    /// 首次进入终态(done/error/ended)的时刻;pending/running 期间为空串。
    pub finished_at: String,
}

/// 任务 LLM 调用追踪行(task_llm_calls 表;批次 3「调用情况」面板时间线数据源)。
/// phase:planner | step | summarize | agent | subagent | audit;
/// status:ok | empty | error;摘要为截断文本(不携带全量上下文,面板可展开查看)。
/// finish_reason(可观测性问题①):上游 stop/length/content_filter 等;
/// '' = 未知/未下发(旧行默认值)。length = max_tokens 截断——修复前截断调用
/// 与正常完成同为 status=ok,面板无从区分。
#[derive(Debug, Clone, Serialize)]
pub struct TaskLlmCallRecord {
    pub id: String,
    pub task_id: String,
    pub phase: String,
    pub step_index: Option<i64>,
    pub model: String,
    pub prompt_summary: String,
    pub response_summary: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub reasoning_tokens: i64,
    pub elapsed_ms: i64,
    pub status: String,
    /// 上游 finish_reason(stop/length/...);'' = 未知/未下发(旧行兼容)
    pub finish_reason: String,
    pub created_at: String,
}

/// 任务消息(task_messages 表;批次 R2 多轮用户输入):任务全程的用户输入
///(followup 终态追加指令 / plan_chat 批准环节对话)与助手产出按行落库,
/// GET /api/tasks/{id} 详情响应的 messages 数组(created_at 升序)数据源。
/// 序列化字段 snake_case,与 TaskRecord/TaskSubtaskRecord/TaskLlmCallRecord 同风格;
/// 任务删除经外键 ON DELETE CASCADE 一并清除。
#[derive(Debug, Clone, Serialize)]
pub struct TaskMessageRecord {
    pub id: String,
    pub task_id: String,
    /// user | assistant(建表 CHECK 约束)
    pub role: String,
    /// normal | goal | result | followup | plan_chat(建表期写 goal、
    /// 首轮成果写 result;旧行默认 normal;读取侧不做严格校验,宽容演进)
    pub kind: String,
    pub content: String,
    pub created_at: String,
}

/// 任务执行轨迹(task_trace 表;TMSHOW-1,2026-11-01):任务模式**中间过程**的结构化记录。
///
/// 为什么单独建表而非塞进 `task_llm_calls`/`task_events`:
/// - `task_llm_calls` 是**每次调用一行**的记账口径(工具循环整轮一行,OBS-1 知情接受),
///   其 `prompt_summary` 双截断(每消息 800 / 整体 4000),恢复不出「哪一轮思考了什么」;
/// - `task_events` 的 `agent_status` 只放 200 字人类可读进展,**不承载正文**;
/// - 本表按「一条轨迹一行」记录,顺序由任务内单调 `seq` 决定,前端据此渲染
///   全消息时间线(档 2)或压缩计数(档 3)。
///
/// `phase` + `step_index` 与 `task_llm_calls` **同口径**(前端 `utils/phaseLabel` 直接复用),
/// 不另立归属体系。`kind` 取值见 [`TaskTraceKind`]。
#[derive(Debug, Clone, Serialize)]
pub struct TaskTraceRecord {
    pub id: i64,
    pub task_id: String,
    /// 任务内单调序号(渲染顺序的唯一依据)
    pub seq: i64,
    /// 调用归属阶段(与 `task_llm_calls.phase` 同口径)
    pub phase: String,
    /// 步骤下标(仅步骤类调用携带;非步骤阶段为 None → 序列化为 null)
    pub step_index: Option<i64>,
    /// reasoning | tool_call | tool_result | step_result
    pub kind: String,
    /// 工具名(仅 tool_call/tool_result 携带)
    pub name: Option<String>,
    /// 正文:思考文本 / 工具入参 JSON / 工具出参 JSON / 节点正文产出
    pub content: String,
    /// 正文超出写入侧上限被截断
    pub truncated: bool,
    pub created_at: String,
}

/// 任务轨迹条目分类(`task_trace.kind` 的取值来源;线格式 snake_case)。
///
/// 与 `TaskEventKind` 分开:轨迹是**内容**(要渲染成消息),事件是**通知**(要不要刷新);
/// 混用会让「新增一种可展示内容」逼着前端把事件分发也改一遍。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskTraceKind {
    /// 一轮思考正文(整轮一条,不逐块落库——逐块会让一次思考变成几十行,无法成「一条消息」)
    Reasoning,
    /// 工具调用入参
    ToolCall,
    /// 工具调用出参
    ToolResult,
    /// 流程节点正文产出(custom 模式节点 / 步骤最终产出)
    StepResult,
}

impl TaskTraceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Reasoning => "reasoning",
            Self::ToolCall => "tool_call",
            Self::ToolResult => "tool_result",
            Self::StepResult => "step_result",
        }
    }

    /// `as_str` 的逆(读库回填用);未知值返回 None,由调用方降级跳过。
    pub fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "reasoning" => Self::Reasoning,
            "tool_call" => Self::ToolCall,
            "tool_result" => Self::ToolResult,
            "step_result" => Self::StepResult,
            _ => return None,
        })
    }
}

/// 任务文件变更(task_file_changes 表;2026-09-30 批次 4,PRODCAP-4「交付可审计」):
/// 任务执行期间工作区文件每次被改动记一行。
/// GET /api/tasks/{id}/changes 的数组元素;**不含基线正文**(那份在库里,只由 diff /
/// 回滚端点按需取),清单里成千上万行时正文进响应会把详情点击变成大流量传输。
/// 序列化字段 snake_case,与 TaskMessageRecord 同风格;任务删除经外键 ON DELETE CASCADE 一并清除。
#[derive(Debug, Clone, Serialize)]
pub struct TaskFileChangeRecord {
    pub id: i64,
    pub task_id: String,
    /// 工作区内相对路径(展示口径,不含绝对路径,避免本机路径外泄)
    pub path: String,
    /// create | modify | delete | rollback(建表 CHECK 约束)
    pub op: String,
    /// tool | bash | rollback —— 记账来源。`tool` 是 fs_write/fs_edit **精确**记录;
    /// `bash` 是命令前后树扫描的**启发式**检出(检出预算打满时会显式缺项,见 undected 说明)
    pub source: String,
    /// 改动前内容哈希;None = 新建或当时读取失败
    pub before_hash: Option<String>,
    pub after_hash: String,
    pub before_bytes: u64,
    pub after_bytes: u64,
    /// 基线正文超出留存上限(256KB)→ diff 与回滚都不可用,清单必须看得见这个标记
    pub truncated: bool,
    /// 库里是否留有可用的改动前正文(前端据此决定 diff / 回滚入口是否可点)
    pub has_baseline: bool,
    pub created_at: String,
}

