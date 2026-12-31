// 运行期设置服务:API 连接(Base URL / Key / 模型)与生成参数(temperature/top_p/max_tokens/上下文窗口)
// 持久化到 data/settings.json;存在则优先于 .env,支持前端直接编辑(PUT /api/settings)。
//
// 凭据安全:openai_api_key 字段在内存中始终是明文(供连接器直接使用),但落盘前经
// secret_store::protect 加密(Windows DPAPI,绑定当前用户),load 时解密。旧版明文
// settings.json 可直接读取,并在下次保存时自动升级为密文。
//
use serde::{Deserialize, Serialize};
mod connection;
mod connector_pool;
mod params;
mod prompts_literary;
mod secret;

pub use connection::{
    mask_key, normalize_base_url, resolve_connector_target, strip_endpoint_suffix, vision_enabled,
    ConnectionProfile, CONNECTOR_TYPE_MOCK, CONNECTOR_TYPE_OPENAI, MAX_CONNECTIONS,
};
pub use connector_pool::{connection_label, ConnectorPool};
pub use params::{
    default_literary_reflect_prompt, default_literary_roleplay_agent_prompt,
    default_reflect_prompt, default_roleplay_agent_prompt, is_valid_literary_recommend_preset,
    is_valid_literary_style_preset, literary_recommend_values, literary_style_text,
    RoleplayPromptConfig,
};
pub use prompts_literary::{LiteraryRecommendSnapshot, LiteraryRecommendValues};

use params::{
    default_compaction_keep_recent, default_compaction_mode, default_compaction_snip_bytes,
    default_compaction_threshold, default_emit_reasoning, default_loop_guard_semantic_max_distinct,
    default_loop_guard_semantic_min_calls, default_loop_guard_semantic_window,
    default_max_tool_rounds, default_memory_inject_char_budget, default_memory_inject_limit,
    default_memory_max_entries, default_session_budget_action, default_session_token_budget,
    default_tool_history_budget_tokens, default_tool_history_keep_rounds, default_undo_enabled,
    default_user_role, default_worldbook_sync_character_enabled,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeSettings {
    pub openai_base_url: String,
    /// API Key:内存中为明文;持久化时由 save() 加密、load() 解密(见 secret_store)
    pub openai_api_key: String,
    pub model: String,
    /// 多套连接配置(2026-09-22 多套连接批次):**真源**。
    /// 上面的 openai_base_url / openai_api_key / model 自本批次起降为
    /// 「默认连接(active_connection_id)的派生视图」,由 normalize_connections 投影,
    /// 旧客户端、embedding、启动装配仍读扁平字段,行为不变。
    /// 空数组 = 尚未播种(load 时按扁平字段播种一条),故**必须** serde default:
    /// 缺键时若整文件反序列化失败,load 会整体回退环境配置(用户设置静默丢失)。
    #[serde(default)]
    pub connections: Vec<ConnectionProfile>,
    /// 默认连接 id;指向不存在或已停用的连接时回退「第一个启用的连接」,全停用则空投影
    #[serde(default)]
    pub active_connection_id: Option<String>,
    pub default_temperature: f64,
    pub default_top_p: f64,
    pub default_max_tokens: u32,
    /// 上下文窗口上限(token):历史超出后按时间裁剪
    pub max_context_tokens: u32,
    /// Agent 系统提示词(roleplay 权威值,类型化隔离;空 = 使用内置默认模板;
    /// 支持 {{character_name}} {{character_description}} {{world_info}} 占位符)。
    #[serde(default)]
    pub agent_system_prompt: RoleplayPromptConfig,
    /// mvu 变量状态注入位置:system(默认,世界书并入 system 提示词)/
    /// user_tail(追加到最新用户消息尾部,system+早期历史前缀稳定,前缀缓存友好)
    #[serde(default)]
    pub mvu_vars_position: String,
    /// 变量两步生成独立温度档(默认 None = 沿用内置 0.3;范围 0..=2.0)。
    /// 与正文 default_temperature 解耦,允许变量调用单独降温度以提高结构化遵循度(G3)。
    #[serde(default)]
    pub mvu_temperature: Option<f64>,
    /// 变量两步生成独立模型(默认 None = 与正文共用同一连接器/模型)。
    /// P2 仅预留字段,暂不接双模型(文档 D-1:先独立温度档,独立模型按需)。
    #[serde(default)]
    pub mvu_model: Option<String>,
    /// 反思提示词(空 = 使用机械规则检查;非空 = 反思步骤改为调用 LLM 按本提示词判定)
    #[serde(default)]
    pub reflect_prompt: String,
    /// 复杂模式预设尾部提示词(空 = 禁用):拼入最新用户消息尾部,位于位置1 世界书激发之后
    #[serde(default)]
    pub preset_tail_prompt: String,
    /// 预设尾部提示词注入角色(user / assistant;system 钳制为 user)
    #[serde(default = "default_user_role")]
    pub preset_tail_role: String,
    /// 反思失败建议的可选补充说明(空 = 仅自动建议):主体建议由引擎自动生成(≤200 token),
    /// 反思未通过放弃重试时注入位置0(位置1 激发之后、预设尾部之前);本字段附加在自动建议之后
    #[serde(default)]
    pub reflect_advice_prompt: String,
    /// 反思失败建议注入角色(user / assistant;system 钳制为 user)
    #[serde(default = "default_user_role")]
    pub reflect_advice_role: String,
    /// 酒馆工具每轮回复的循环上限，每轮可执行多个工具。
    #[serde(default = "default_max_tool_rounds")]
    pub max_tool_rounds: u32,
    /// 工具循环历史保留的最近完整轮数(R3b;TPROF-2 起默认 16,钳 1..=32):
    /// 超出后最老轮的 tool 结果原地替换为短摘要(配对不破坏),防止全量回灌无界膨胀
    #[serde(default = "default_tool_history_keep_rounds")]
    pub tool_history_keep_rounds: u32,
    /// 工具循环历史 token 预算(R3b;TPROF-2 起默认 131072,钳 1024..=1M;0 = 禁用预算闸门,
    /// 仅 keep_rounds 生效):估算超预算时从最老完整轮起继续摘要,保底最近 1 轮完整
    #[serde(default = "default_tool_history_budget_tokens")]
    pub tool_history_budget_tokens: u32,
    /// 单次生成的 token 预算(HB-1 成本护栏;0 = 关闭,默认 0;否则钳 1024..=1e9):
    /// 工具循环累计 prompt+completion 达到该值即按 session_budget_action 处置。
    /// 与 tool_history_budget_tokens 不同——后者管上下文裁剪,本项管成本上限。
    #[serde(default = "default_session_token_budget")]
    pub session_token_budget: u32,
    /// 预算超限动作(HB-1;warn = 只提示一次后继续(默认),stop = 提示并停止本轮工具循环)
    #[serde(default = "default_session_budget_action")]
    pub session_budget_action: String,
    /// 语义熔断窗口(HB-2;默认 16,钳 4..=64):近 W 次工具调用内做「同工具 + 输出无变化」判定
    #[serde(default = "default_loop_guard_semantic_window")]
    pub loop_guard_semantic_window: u32,
    /// 语义熔断同工具调用次数下限(HB-2;默认 12;0 = 关闭本闸门,否则钳 4..=64):
    /// 窗口内同工具累计达到该次数且输出去重不超过上限即判空转
    #[serde(default = "default_loop_guard_semantic_min_calls")]
    pub loop_guard_semantic_min_calls: u32,
    /// 语义熔断输出指纹去重上限(HB-2;默认 2,钳 1..=8):去重后不超过该值即判空转
    #[serde(default = "default_loop_guard_semantic_max_distinct")]
    pub loop_guard_semantic_max_distinct: u32,
    /// 新资料默认显示静态 HTML。旧文件缺省时沿用关闭状态，角色卡脚本仍独立授权。
    #[serde(default)]
    pub render_html: bool,
    /// 上下文压缩模式:off(默认,不压缩)/ manual(手动触发)/ auto(token 超阈值自动压缩)
    #[serde(default = "default_compaction_mode")]
    pub compaction_mode: String,
    /// 上下文压缩触发阈值(0.5..=0.95,默认 0.8):auto 模式下历史 token 占比达到该值即压缩
    #[serde(default = "default_compaction_threshold")]
    pub compaction_threshold: f32,
    /// 压缩后保留的最近消息条数(缓存感知管线;默认 4,钳制 >= 2)
    #[serde(default = "default_compaction_keep_recent")]
    pub compaction_keep_recent: u32,
    /// snip 零成本裁剪的消息长度阈值(字节;默认 8192 = 8KB,0 = 禁用 snip)
    #[serde(default = "default_compaction_snip_bytes")]
    pub compaction_snip_bytes: u32,
    /// LLM 请求快照开关(第四点·主题 A):true = 每次下发前把完整消息数组落 llm_requests 表
    /// (含 system/注入/工具消息,可回放调试;默认关闭避免占用磁盘)
    #[serde(default)]
    pub llm_request_log: bool,
    /// 跨会话记忆蒸馏开关(落地项 2):开启后 /api/memory/distill 可用(默认关闭)
    #[serde(default)]
    pub memory_distill_enabled: bool,
    /// 记忆槽注入条数上限(默认 8,钳 0..=50;0 = 等价关闭注入)
    #[serde(default = "default_memory_inject_limit")]
    pub memory_inject_limit: u32,
    /// 记忆槽字符预算(升级工作流 B2;通道 1+2 合计,默认 2000,钳 0..=20000;
    /// 0 = 不限制;超预算截断并在槽内加显式提示)
    #[serde(default = "default_memory_inject_char_budget")]
    pub memory_inject_char_budget: u32,
    /// 每角色记忆容量上限(升级工作流 B3;默认 200,钳 0..=10000;0 = 不淘汰):
    /// 超限时把最低分条目置 selected=0 归档(只归档不删除)
    #[serde(default = "default_memory_max_entries")]
    pub memory_max_entries: u32,
    /// 剧情推演词条同步·角色档(RPFLOW-2):deep/agent 归档步的 `worldbook_update`
    /// 可更新「绑定到当前角色的世界书 + 角色卡内嵌条目」中的绿灯(触发)词条;
    /// 命中蓝灯(常驻)条目时不改写,改为新建绿灯条目。默认开启。
    #[serde(default = "default_worldbook_sync_character_enabled")]
    pub worldbook_sync_character_enabled: bool,
    /// 剧情推演词条同步·全局档(RPFLOW-2):同上,作用范围为全局世界书(未绑定角色)。
    /// 默认关闭——全局书常服务多个角色,改动影响面更大。
    #[serde(default)]
    pub worldbook_sync_global_enabled: bool,
    /// 向量化(embedding)开关:开启且凭据齐全时,记忆写入同步生成向量、召回走混合打分
    #[serde(default)]
    pub embedding_enabled: bool,
    /// embedding 服务地址(OpenAI 兼容 /embeddings;独立于聊天 Base URL)
    #[serde(default)]
    pub embedding_base_url: String,
    /// embedding API Key:内存明文,落盘经 secret_store 加密(与 openai_api_key 同策略)
    #[serde(default)]
    pub embedding_api_key: String,
    /// embedding 模型名(如 text-embedding-3-small / embedding-3 / bge-m3)
    #[serde(default)]
    pub embedding_model: String,
    /// 向量维度(0 = 由首次调用探测并回填;非 0 时校验实际返回维度是否一致)
    #[serde(default)]
    pub embedding_dim: u32,
    /// 回退快照开关(批次 6.1;默认开启):写工具执行前把逆操作负载落 undo_snapshots 表,
    /// Agent 面板「回退到此处」按快照逆序恢复;关闭后不再产生新快照(存量快照仍可恢复)
    #[serde(default = "default_undo_enabled")]
    pub undo_enabled: bool,
    /// 思考模型流式透传开关(Phase 2 · P2-2;默认开启):聊天路径透出 reasoning 增量并落库 extra.thinking
    #[serde(default = "default_emit_reasoning")]
    pub emit_reasoning: bool,
    /// 文学能力包开关(2026-10-05,LIT-1;默认 false = 不启用,旧配置缺省由 serde default
    /// 填 false,零迁移)。启用后角色扮演侧三件事生效(自 LIT-2/LIT-3 起):缺省提示词取
    /// 文学增强版、system 尾追加文学增强段、最新用户消息尾追加 Author's Note 段;
    /// 已填写的自定义提示词优先。
    #[serde(default)]
    pub literary_bundle_enabled: bool,
    /// 文学包**文风预设**(LIT-6,2026-10-06;默认空 = 不注入)。纯扁平字段(该侧无覆盖层)。
    /// 取值集合见 `params::LITERARY_STYLE_PRESETS`(`plain` / `classical` / `lightnovel` /
    /// `hardboiled`);**未知取值在新写入时 400、load 时归一化为空串**(不静默注入未知档)。
    /// 生效面:开关开且取值非空时,在位置 0(最新消息尾)追加一段经 untrusted 包裹的文风素材段。
    #[serde(default)]
    pub literary_style_preset: String,
    /// 文学包**长程一致性推荐档**(LIT-7,2026-10-06;默认空 = 不改变任何既有值)。
    /// 取值 `""` / `medium`(中篇)/ `long`(长篇);用户**显式选档**才把该档的一组值写入
    /// `compaction_mode` / `compaction_threshold` / `compaction_keep_recent` 三项,写入前原值
    /// 存进 [`Self::literary_recommend_snapshot`],选回空串即按快照恢复。
    /// 该档**不随文学包开关门控**——它只写通用字段,门控会让「回退」入口不可达。
    #[serde(default)]
    pub literary_recommend_preset: String,
    /// 采纳推荐档**之前**的压缩三项快照(LIT-7):仅在用户选档时拍摄,选回「不改变」时恢复并清空。
    /// `#[serde(default)]` = 旧配置零迁移;为空时序列化省略(不给空配置引入新键)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub literary_recommend_snapshot: Option<LiteraryRecommendSnapshot>,
}
#[cfg(test)]
mod tests;
