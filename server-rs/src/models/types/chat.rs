use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------- 角色 ----------
#[derive(Debug, Clone, Serialize)]
pub struct CharacterRecord {
    pub id: String,
    /// 原始文件名(去扩展名,非法字符替换为 _)
    pub name: String,
    /// V2 规范 name
    pub chara_name: String,
    pub description: String,
    pub file_path: String,
    pub avatar_path: Option<String>,
    /// 完整 V2 JSON,未知字段无损保留;列表接口序列化为 null 时省略
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_raw: Option<Value>,
    /// 与书架共用的轻量标签，未设置时为 []。
    pub tags: Vec<String>,
    /// 开场白(first_mes,从 data_raw 提取,供编辑弹窗)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_mes: Option<String>,
    /// 备用开场列表(alternate_greetings,从 data_raw 提取;多开场切换用)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternate_greetings: Option<Vec<String>>,
    /// 角色卡正则脚本(从 data_raw 提取,前端可选 HTML 渲染)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regex_scripts: Option<Vec<crate::parsing::regex_script::RegexScript>>,
    /// 角色卡内嵌插件检测结果(酒馆助手等;仅详情接口填充,列表不携带)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_plugins: Option<Vec<crate::parsing::assistant::CardPluginInfo>>,
    /// 卡元数据(从 data_raw 提取,列表也携带):远程资源卡(酒馆助手式资源页)
    /// 需要 creator/character_version/creator_notes 推导资源包口令(见 resource_frame 模板
    /// 的 TavernHelper shim),体积小,列表/详情均返回
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_notes: Option<String>,
    pub created_at: String,
}

// ---------- 会话 / 消息 ----------
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub character_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

/// 会话 + 角色名(聊天记录面板用)
#[derive(Debug, Clone, Serialize)]
pub struct SessionWithCharacter {
    pub id: String,
    pub character_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_name: Option<String>,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

// ---------- 世界书 ----------
/// 世界书记录(对应 world_books 表)
#[derive(Debug, Clone, Serialize)]
pub struct WorldBookRecord {
    pub id: String,
    pub name: String,
    /// 绑定角色 id;None = 全局
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_id: Option<String>,
    /// 绑定角色名(联表查询填充,列表展示用)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_name: Option<String>,
    pub enabled: bool,
    /// upload=独立上传;character_card=来自角色卡内嵌
    pub source: String,
    /// 有效条目数
    pub entry_count: i64,
    /// 原始 JSON 完整保留(无损)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_raw: Option<Value>,
    /// 上传时的自动转换统计(仅上传响应返回;不落库)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversion: Option<crate::parsing::world_book_convert::ConversionReport>,
    pub created_at: String,
}

/// 世界书条目编辑视图(API 预览/编辑返回;可 Deserialize 回写 data_raw)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorldBookEntryView {
    /// 数值 id:优先 uid/id,缺失时用序号
    #[serde(default)]
    pub id: i64,
    /// 注释/标题(如 "地点"、"世界观")
    #[serde(default)]
    pub comment: String,
    /// 触发关键字(子串匹配,大小写不敏感)
    #[serde(default)]
    pub keys: Vec<String>,
    /// 副关键词(酒馆 keysecondary / secondary_keys)
    #[serde(default)]
    pub keys_secondary: Vec<String>,
    /// 可选正则表达式(use_regex=true 时优先于 keys 匹配)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    /// 是否启用正则匹配
    #[serde(default)]
    pub use_regex: bool,
    /// constant=true 时始终注入,不受 key 匹配限制(酒馆「全局」)
    #[serde(default)]
    pub constant: bool,
    /// 是否启用(酒馆「激发状态」)
    #[serde(default)]
    pub enabled: bool,
    pub content: String,
    /// 注入位置权重(0=before_char ... 4=after_char;本项目统一并入 system,仅用于排序)
    #[serde(default)]
    pub position: i64,
    /// 插入深度(酒馆 `depth` / `extensions.depth`):`position=atDepth` 时从末尾算注入位置。
    /// **不是关键词扫描窗口**——窗口是下面的 `scan_depth`(2026-10-11 WB-D 前本字段注释误标为「扫描深度」)。
    /// 仅在条目未声明 `scan_depth` 时充当窗口兜底(引擎侧 `scan_window_len` 的 fallback)。
    #[serde(default)]
    pub depth: i64,
    /// 关键词扫描窗口(酒馆 `scanDepth` / `extensions.scan_depth`):只扫最近 N 条消息(0 = 全部)。
    /// `None` = 条目未声明,**写回时不产出该键**(保持原值)——与 `regex`/`role` 的「为空写显式 null」
    /// 惯例相反:这里写 null/0 会把已声明窗口打回 `depth` 兜底(0 = 扫全部),静默改变触发行为。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_depth: Option<i64>,
    /// 注入顺序(酒馆 order / insertion_order):同 position 内先后
    #[serde(default)]
    pub order: i64,
    /// 关键词大小写敏感(酒馆 caseSensitive)
    #[serde(default)]
    pub case_sensitive: bool,
    /// 粘性(酒馆 sticky):命中后接下来 N 条消息持续注入
    #[serde(default)]
    pub sticky: i64,
    /// 冷却(酒馆 cooldown):命中后 N 条消息内不再次触发
    #[serde(default)]
    pub cooldown: i64,
    /// 命中概率%(酒馆 probability + useProbability)
    #[serde(default)]
    pub probability: i64,
    /// 是否启用概率
    #[serde(default)]
    pub use_probability: bool,
    /// 注入消息角色(system / user / assistant;None = 缺省按位置决定:常驻→system,激发→user)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageRecord {
    /// 自增数字 id
    pub id: i64,
    pub session_id: String,
    pub role: String, // user | assistant | system
    pub content: String,
    pub extra: Value,
    pub created_at: String,
}

/// 导入导出用的 SillyTavern 兼容消息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
}

// ---------- Agent ----------
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSessionRecord {
    pub id: String,
    pub session_id: String,
    pub state: String,
    pub plan: Vec<String>,
    pub steps: Vec<ToolCallRecord>,
    pub step_index: i64,
    pub agent_mode: String,
    pub started_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub id: String,
    pub agent_session_id: String,
    pub name: String,
    pub input: Value,
    pub output: Value,
    pub duration_ms: i64,
    pub created_at: String,
    /// 本次调用成功落库的回退快照 id(批 D-1;可空:非写工具/开关关/旧行 → 缺省)。
    /// 历史重载后前端据此精确绑定「回退到此处」;旧行没有身份,不伪造(按钮禁用)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
}
