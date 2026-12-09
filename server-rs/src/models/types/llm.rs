use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------- Agent 计划 ----------
/// 执行步骤(三模式静态模板 与 自定义流程共用):
/// 自定义流程(custom 模式)由用户在设置中编辑,extra 字段缺省时行为与三模式模板一致。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanStep {
    /// 自定义流程步骤 id(模板步骤为空串)
    #[serde(default)]
    pub id: String,
    /// 步骤名称(自定义流程展示用;模板步骤为空串)
    #[serde(default)]
    pub name: String,
    /// 是否启用(仅配置层语义;make_custom_plan 已过滤,引擎执行时恒为启用步骤)
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub goal: String,
    /// direct | reflect(校验见 `services/agent_flow_service/`;`tool` 不在支持范围)
    #[serde(default)]
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generates: Option<bool>,
    /// 步骤级系统提示词(追加到 system 末尾,支持酒馆宏;None = 不追加)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    /// 步骤级温度覆盖(0.0-2.0;None = 用全局参数)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// 步骤级输出上限覆盖(1-32768;None = 用全局参数)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// 步骤级工具:None=不使用工具;Some([])=全部工具;Some(list)=白名单
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// 步骤级工具选择策略:auto | none | required | function;None = auto
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<String>,
    /// tool_choice=function 时指定的工具名
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice_function: Option<String>,
    /// 是否允许模型单轮返回多个工具调用;None = 使用后端默认
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    /// 上游节点 id 列表(二维流程依赖边;空 = 线性串联或源节点,语义见
    /// `services/agent_flow_service/` 的 `effective_inputs`)。缺省序列化省略:
    /// 存量一维流程 JSON 读写逐字节不变。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// 是否显式标注为最终成果节点(Some(true) 标注;None = 按无后继汇点自动判定)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_output: Option<bool>,
    /// 画布横坐标(二维批次 3 画布用;列表视图不写,缺省省略)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// 画布纵坐标(同上)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// 节点档位(二维批次 6a):缺省/`loose` = 允许多轮工具自循环;
    /// `strict` = 单次模型调用、**不下发任何工具**(档位优先于 `tools` 配置,见 `is_strict`)。
    /// 其余取值在保存期被 `validate_flow` 拒绝。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// 挂载的静态子流程 id(二维批次 6b):非空时本节点**不自己发起模型调用**,
    /// 而是把被引用流程的步骤当作子图执行,子图成果即本节点产出。
    ///
    /// 与 6a 的档位同一纪律——**执行参数被旁路但原样保留**:本节点的
    /// `goal`/`action`(reflect 除外,保存期拒绝)/`kind`/`tools`/`system_prompt`/
    /// `temperature`/`max_tokens` 都不参与执行,清空本字段即恢复生效
    /// (编辑器按此提示用户);`name`/`generates`/`inputs`/`is_output` 仍生效
    /// ——它们是**展示与图结构**字段,不是执行参数。
    ///
    /// 引用合法性(存在性/跨流程环/嵌套深度)由 `agent_flow_service::validate_sub_flows`
    /// 在保存期校验,运行期再以调用链守卫兜底(见 `task_engine/custom.rs`)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_flow_id: Option<String>,
    /// 节点级连接(二维批次 5b):该节点走哪一套 API 连接(`ConnectionProfile.id`)。
    /// 缺省 = 用默认连接(行为与 5b 之前一致);provider 与模型随该连接
    /// (`ConnectionProfile.model`),故「节点级模型」= 选连接。
    ///
    /// **不做保存期校验**:流程库可导出/跨机导入,而连接是本机设置(settings.json),
    /// 保存期拒绝会把可移植流程变成本机绑定。运行期按「引用的连接已删除/已停用」明确报错,
    /// **不静默回退默认连接**(口径与 5a「有 flow_id 却无快照」、6b「子流程不在快照内」一致)。
    ///
    /// 挂载子流程的节点上本字段被旁路(子图各节点各自解析自己的连接),配置保留。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    /// 节点级工具循环轮次上限(二维批次 5b;2026-10-19 起 None = **不限轮次**,
    /// 任务模式不再回退全局 `settings.max_tool_rounds`)。显式 Some(1-200) 仍是
    /// 该节点作者主动设置的预算;严格档下无意义——配置保留,与「严格档保留工具配置」
    /// 同一纪律(见 `is_strict`)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tool_rounds: Option<u32>,
    /// 节点级上下文上限(二维批次 8;None = **不裁剪**,与批次 8 之前逐字节一致)。
    ///
    /// 语义:**进入本节点的输入整体**的 token 预算——系统提示 + 节点消息(后者含任务目标与
    /// 各上游产出)。超预算时从**最旧的上游产出段**起省略(正文换成省略标记、标签行保留),
    /// 任务目标恒保留:它单独超预算即本节点**明确报错**,不静默截断(口径同 5b「引用失效
    /// 不静默回退」)。裁剪的判定与共享原语在 `services/prompt_kit.rs`。
    ///
    /// 范围 256..=1_048_576,保存期校验(上限与全局 `max_context_tokens` 同口径;
    /// 下限刻意低于全局的 65536——本字段的用途正是「给单个节点设**更小**的窗口」)。
    /// **不裁工具轮内历史**:那是 `tool_history_keep_rounds` / `tool_history_budget_tokens`
    /// 的职责,两者口径不同(见 `契约-协议与配置.md`)。
    /// 挂载子流程的节点上本字段被旁路(子图各节点各自裁剪)、配置保留。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_context: Option<u32>,
    /// 节点级单次调用超时(秒;A 批 A1)。`None` = 用宿主缺省看门狗
    /// (任务侧两条路径各自 300s),行为与本批之前**逐字节一致**;`Some(n)` = **覆盖**
    /// 本节点每次 LLM 调用的时间预算——既可收紧(如 60)也可放宽(如 900)。
    /// 宽松档工具循环**逐轮**各按该值计(与宿主既有 300s 是同一粒度,不是「节点总预算」)。
    ///
    /// 范围 30..=3600,保存期校验。超时 = 本节点**失败**(走既有降级口径),
    /// **不自动重试**——重试是 [`Self::max_retries`] 的显式配置(两者刻意不叠加,
    /// 避免「超时了再重试」把同一份成本重复烧在上游停滞上)。
    /// 挂载子流程的节点上本字段被旁路(子图各节点各自的超时生效),配置保留。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_timeout_secs: Option<u32>,
    /// 节点级空产出重试次数(A 批 A2)。`None` = 不重试(行为与本批之前一致);
    /// `Some(n)` = 本节点产出为空时最多**再试 n 次**(n = 额外尝试上限,总尝试 = 1 + n)。
    ///
    /// **只重试空产出**:连接失效、超时、上游报错等硬错误一律不重试——重试只会把成本
    /// 翻倍地耗在同一个坏引用上,且会与 [`Self::call_timeout_secs`] 的语义互相掩盖。
    /// **记账**:每次尝试各记一行 `task_llm_calls`,phase 与首次相同(沿用 legacy/plan 侧
    /// `generate_step_retry` 的既有先例),故「各行求和 == `usage_total`」不变量不变。
    /// 只重试本节点,不重试下游;退避期间响应取消。
    /// 范围 1..=5,保存期校验。挂载子流程的节点上本字段被旁路,配置保留。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_retries: Option<u32>,
}

impl PlanStep {
    /// 是否严格档(单次模型调用,不进入工具自循环)。
    ///
    /// **档位优先于 `tools`**:严格节点即使声明了工具也不下发——配置保留在流程里,
    /// 切回宽松档即生效(编辑器按此提示用户)。任务侧 `task_engine/custom.rs::execute_node`
    /// 与聊天侧 `agents/engine/messages/steps.rs::step_params_for` 共用本判定,
    /// 避免同一语义出现两份实现导致两条执行路径行为分裂。
    pub fn is_strict(&self) -> bool {
        matches!(self.kind.as_deref(), Some("strict"))
    }

    /// 是否挂载了静态子流程(二维批次 6b)。空串按未挂载处理(与 `inputs` 同一「空值即缺省」口径)。
    pub fn is_sub_flow(&self) -> bool {
        self.sub_flow_id
            .as_deref()
            .map(str::trim)
            .is_some_and(|id| !id.is_empty())
    }

    /// 挂载的子流程 id(已按 `is_sub_flow` 的口径 trim;未挂载返回 None)。
    pub fn sub_flow_ref(&self) -> Option<&str> {
        self.sub_flow_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
    }

    /// 节点级连接 id(二维批次 5b;空白串按「未设置」处理,与 `sub_flow_ref` 同一口径)。
    /// 返回 None = 用默认连接。
    pub fn connection_ref(&self) -> Option<&str> {
        self.connection_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub steps: Vec<PlanStep>,
    pub summary: String,
}

// ---------- Token ----------
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TokenUsage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub context_tokens: i64,
    /// prompt 缓存命中 token(DeepSeek 等提供商的 prompt_cache_hit_tokens,
    /// 用于前端「当前命中率」展示;无缓存字段的提供商恒为 0)
    #[serde(default)]
    pub prompt_cache_hit_tokens: i64,
    /// prompt 缓存未命中 token(DeepSeek prompt_cache_miss_tokens;OpenAI 风格由
    /// prompt_tokens - cached_tokens 推导;无缓存字段的提供商恒为 0)
    #[serde(default)]
    pub prompt_cache_miss_tokens: i64,
}

// ---------- LLM ----------

/// 一条随消息下发的图像引用(视觉能力包 D2)。
///
/// 双形态一体化:
/// - **存储形态**(消息 extra 的 `image_refs`):只有 `id/name/mime`,`data_url` 留空
///   (skip_serializing_if 省略)——落库/导出透传的永远只是引用,不含像素;
/// - **下发形态**(`LlmMessage.images`):引擎组装历史时把 `data_url` 解析为
///   `data:<mime>;base64,...`(见 `services::image_service::resolve_recent`),
///   连接器序列化时直接消费,不再触盘。
///
/// `id` 是 DATA_DIR/images 下的文件名(含扩展名,uuid 生成)——**独立于消息 id**:
/// 聊天导入会重排消息 id,按文件 id 关联才不会悬空。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageRef {
    pub id: String,
    /// 原始文件名(展示用;前端渲染与导出保留)
    pub name: String,
    pub mime: String,
    /// data URL(仅下发形态携带;存储形态为空并被 serde 省略)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub data_url: String,
    /// 下发标注(仅大图拆分产物携带,如「原图总览」「第 r 行/第 c 列」)。
    /// 连接器序列化时在图像 part 前以 text part 输出(三方言同款);存储形态为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ImageRef {
    /// 从消息 extra 解析引用列表(存储形态);缺键/形状不符一律返回空
    /// (旧数据无此键,静默兼容)。
    pub fn refs_from_extra(extra: &Value) -> Vec<ImageRef> {
        extra
            .get("image_refs")
            .and_then(|v| serde_json::from_value::<Vec<ImageRef>>(v.clone()).ok())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessage {
    pub role: String, // system | user | assistant | tool
    pub content: String,
    /// 思考模式(thinking)的推理内容;DeepSeek 系后端要求多轮工具调用时原样回传,否则 400
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    /// assistant 消息携带的工具调用(function calling);None = 普通消息
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallArgs>>,
    /// role="tool" 消息对应的工具调用 id
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// 随消息下发的图像(视觉能力包 D2;空 = 纯文本消息,序列化形态与加字段前逐字节一致)。
    /// **不进 token 计数**——token_service 只数 content/tool_calls,图像按引用与
    /// 上游计费口径由提供商自行折算。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageRef>,
}

impl LlmMessage {
    /// 构造普通消息(system/user/assistant;不含图像)
    pub fn plain(role: &str, content: &str) -> Self {
        LlmMessage {
            role: role.to_string(),
            content: content.to_string(),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
            images: Vec::new(),
        }
    }
}

// ---------- 提示词楼层(L1:与 DB/服务无关,parsing 预设导入与 services 注入共用) ----------

/// 楼层注入位置(与 SillyTavern Prompt Manager 语义对齐)
///
/// **注意**:引擎注入路径已统一归位「系统提示词内」——`Before`/`After`/`Depth`
/// 不再参与注入(见 `agents/engine/messages/build.rs` 位置4 注释)。三个变体仅保留
/// 解析能力,用于兼容导入的酒馆预设(`parsing/preset.rs`),新配置应一律用 `System`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FloorPosition {
    /// 拼入系统提示词末尾
    #[default]
    System,
    /// 对话历史最前(开场白之前)——已废弃,不参与注入
    Before,
    /// 对话历史最后(最新消息之后)——已废弃,不参与注入
    After,
    /// 深度:从历史末尾往前数第 N 条之后插入(0 = 最新消息后)——已废弃,不参与注入
    Depth,
}

/// 楼层消息角色(自由选择)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FloorRole {
    #[default]
    System,
    User,
    Assistant,
}

impl FloorRole {
    /// LLM 消息角色字符串(system/user/assistant)
    pub fn as_str(&self) -> &'static str {
        match self {
            FloorRole::System => "system",
            FloorRole::User => "user",
            FloorRole::Assistant => "assistant",
        }
    }
}

/// 单条提示词楼层
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptFloor {
    pub id: String,
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub role: FloorRole,
    #[serde(default)]
    pub position: FloorPosition,
    /// position = depth 时的深度(0 = 最新消息后)
    #[serde(default)]
    pub depth: usize,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 拖拽排序序号(同级内按 order 升序)
    #[serde(default)]
    pub order: usize,
}

fn default_true() -> bool {
    true
}

/// 楼层 ID 生成(uuid v4,与 skill_service 一致)
pub fn new_floor_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallArgs {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// 连接器流式产出块
#[derive(Debug, Clone)]
pub enum LlmStreamChunk {
    Token(String),
    ToolCall(ToolCallArgs),
    /// 思考模式(thinking)的 reasoning_content,多轮工具调用时必须随 assistant 消息回传
    Reasoning(String),
    Usage {
        prompt_tokens: i64,
        completion_tokens: i64,
        total_tokens: i64,
        /// prompt 缓存命中 token(DeepSeek 等提供商;其余为 0)
        prompt_cache_hit_tokens: i64,
        /// prompt 缓存未命中 token(DeepSeek 风格原样透传;OpenAI 风格由推导得出)
        prompt_cache_miss_tokens: i64,
        /// completion 中推理消耗的 token(DeepSeek 推理模型 completion_tokens_details.
        /// reasoning_tokens;无此字段的提供商为 0)。诊断「空输出 = 推理耗尽预算」的关键证据
        reasoning_tokens: i64,
    },
    /// 流正常结束时的 finish_reason(stop/length/content_filter 等;tool_calls 不单独产出)
    Finish {
        reason: String,
    },
    /// 上游请求重试中的提示(HB-4):由引擎翻译为 SseEvent::Retry 透出给界面
    Retry {
        attempt: usize,
        max: usize,
        reason: String,
    },
    /// 上游流式响应真实元数据(路由体检灯只读观测)
    ResponseMeta {
        response_model: Option<String>,
        response_id: Option<String>,
        system_fingerprint: Option<String>,
        has_thought_signature: bool,
    },
}
