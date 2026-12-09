// SillyTavern 原生预设无损解析与 12 个内建锚点管理(L1 老层 · parsing):
// 与 legacy `preset.rs`(映射为 PromptFloor)并行共存,零回归保留旧楼层模式;
// 本模块完整保留 ST 原始字段:
// - prompts[] 全部字段(identifier/name/role/content/system_prompt/marker/enabled/
//   injection_position[0=RELATIVE,1=ABSOLUTE]/injection_depth/injection_order/
//   forbid_overrides/injection_trigger + extra 透传)
// - prompt_order(优选 character_id=100001 → 最大组 → 首组;清洗悬空引用;补齐 12 个内建锚点)
// - sampling 采样参数(仅按需一键同步,切换预设绝不静默覆写用户设置)
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// ST 12 个内建锚点 identifier(不可删;缺失自动补回)
pub const PINNED_IDENTIFIERS: [&str; 12] = [
    "main",
    "worldInfoBefore",
    "worldInfoAfter",
    "charDescription",
    "charPersonality",
    "scenario",
    "personaDescription",
    "dialogueExamples",
    "chatHistory",
    "nsfw",
    "jailbreak",
    "enhanceDefinitions",
];

/// ST 写死的 7 个先占位锚点评估顺序(prompt.pinned.identifiers)
pub const FIXED_SEVEN_ANCHORS: [&str; 7] = [
    "worldInfoBefore",
    "main",
    "worldInfoAfter",
    "charDescription",
    "charPersonality",
    "scenario",
    "personaDescription",
];

/// ST 注入位置常量:0 = RELATIVE(参与 prompt_order 槽位), 1 = ABSOLUTE(按 depth 插进对话流)
pub const INJECTION_POSITION_RELATIVE: u8 = 0;
pub const INJECTION_POSITION_ABSOLUTE: u8 = 1;
pub const DEFAULT_INJECTION_ORDER: i32 = 100;

pub fn is_pinned_identifier(id: &str) -> bool {
    PINNED_IDENTIFIERS.contains(&id)
}

fn default_true() -> bool {
    true
}

fn default_role() -> String {
    "system".to_string()
}

fn default_injection_order() -> i32 {
    DEFAULT_INJECTION_ORDER
}

/// 单条 ST 原生提示词条目(无损保留 ST 关键字段 + extra)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StPromptItem {
    pub identifier: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_role")]
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub system_prompt: bool,
    #[serde(default)]
    pub marker: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 0 = RELATIVE(默认), 1 = ABSOLUTE(In-chat 深度插入)
    #[serde(default)]
    pub injection_position: u8,
    /// 仅 ABSOLUTE(1) 时生效;None 表示未设置(ST 契约:无数据层默认值)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub injection_depth: Option<u32>,
    /// 仅 ABSOLUTE(1) 时生效;默认 100;同深度内顺序值大先写(翻转后小值更近最新消息)
    #[serde(default = "default_injection_order")]
    pub injection_order: i32,
    #[serde(default)]
    pub forbid_overrides: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub injection_trigger: Vec<String>,
    /// 透传保留未显式建模的 ST 扩展字段,保证导出无损
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// `prompt_order` 顺序表中的单条引用
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StPromptOrderEntry {
    pub identifier: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 从 ST 预设顶层提取的采样与格式参数(按需一键同步,切换预设时不自动覆盖)
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StSamplingParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_k: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency_penalty: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence_penalty: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repetition_penalty: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openai_max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openai_max_context: Option<u32>,
    #[serde(default)]
    pub squash_system_messages: bool,
    #[serde(default)]
    pub pin_examples: bool,
    #[serde(default)]
    pub continue_prefill: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_postfix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wi_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personality_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_chat_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_example_chat_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impersonation_prompt: Option<String>,
}

impl StSamplingParams {
    pub fn has_any(&self) -> bool {
        self.temperature.is_some()
            || self.top_p.is_some()
            || self.top_k.is_some()
            || self.min_p.is_some()
            || self.frequency_penalty.is_some()
            || self.presence_penalty.is_some()
            || self.repetition_penalty.is_some()
            || self.openai_max_tokens.is_some()
            || self.openai_max_context.is_some()
    }
}

/// 会话级作者注(Author's Note)配置(对应 ST authorNote / ANTop / ANBottom)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthorNoteConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub content: String,
    /// 深度(0 = 最新消息后,默认 4;仅 position == "in_chat" 时生效)
    #[serde(default = "default_an_depth")]
    pub depth: u32,
    /// 注入角色:system / user / assistant(默认 system)
    #[serde(default = "default_role")]
    pub role: String,
    /// 频率间隔(1 = 每轮注入,N = 每 N 轮注入一次,0 = 暂停)
    #[serde(default = "default_an_interval")]
    pub interval: u32,
    /// 位置:"in_chat"(按 depth 插入聊天流,默认)或 "in_prompt"(随主提示词槽位注入)
    #[serde(default = "default_an_position")]
    pub position: String,
}

fn default_an_depth() -> u32 {
    4
}
fn default_an_interval() -> u32 {
    1
}
fn default_an_position() -> String {
    "in_chat".to_string()
}

impl Default for AuthorNoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            content: String::new(),
            depth: 4,
            role: "system".to_string(),
            interval: 1,
            position: "in_chat".to_string(),
        }
    }
}

/// 完整的无损 ST 原生预设文档
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StPresetDocument {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub prompts: Vec<StPromptItem>,
    #[serde(default)]
    pub prompt_order: Vec<StPromptOrderEntry>,
    #[serde(default)]
    pub sampling: StSamplingParams,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub raw_extra: Map<String, Value>,
}

impl StPresetDocument {
    /// 提取当前 ST 预设专属作用域正则脚本（兼容无损透传的 `raw_extra.extensions.regex_scripts`、
    /// `raw_extra.extensions.SPreset.RegexBinding.regexes` 与顶层 `regex_scripts`，合并去重），
    /// 切换 ST 预设时自动跟随生效，避免多预设上百条正则互相污染全局正则库。
    pub fn extract_regex_scripts(&self) -> Vec<crate::parsing::regex_script::RegexScript> {
        let spreset_binding = self
            .raw_extra
            .get("extensions")
            .and_then(|e| e.get("SPreset"))
            .and_then(|sp| sp.get("RegexBinding"));
        let candidates = [
            self.raw_extra
                .get("extensions")
                .and_then(|e| e.get("regex_scripts"))
                .and_then(Value::as_array),
            spreset_binding
                .and_then(|rb| rb.get("regexes"))
                .and_then(Value::as_array),
            spreset_binding
                .and_then(|rb| rb.get("regex_scripts"))
                .and_then(Value::as_array),
            self.raw_extra
                .get("regex_scripts")
                .and_then(Value::as_array),
        ];
        let mut out = Vec::new();
        for arr in candidates.into_iter().flatten() {
            for v in arr {
                if let Some(s) = crate::parsing::regex_script::normalize_script(v) {
                    out.push(s);
                }
            }
        }
        crate::parsing::regex_script::deduplicate_regex_scripts(out)
    }
}

impl Default for StPresetDocument {
    fn default() -> Self {
        let mut doc = Self {
            name: "默认预设".to_string(),
            prompts: Vec::new(),
            prompt_order: Vec::new(),
            sampling: StSamplingParams::default(),
            raw_extra: Map::new(),
        };
        ensure_pinned_identifiers(&mut doc);
        doc
    }
}

/// 构造单个默认内建锚点定义(与 ST PromptManager.js 12 锚点定义一致)
fn default_pinned_item(id: &str) -> StPromptItem {
    let (name, marker, content) = match id {
        "main" => (
            "Main Prompt",
            false,
            "Write {{char}}'s next reply in a fictional chat between {{char}} and {{user}}.",
        ),
        "worldInfoBefore" => ("World Info (before)", true, ""),
        "worldInfoAfter" => ("World Info (after)", true, ""),
        "charDescription" => ("Char Description", true, ""),
        "charPersonality" => ("Char Personality", true, ""),
        "scenario" => ("Scenario", true, ""),
        "personaDescription" => ("Persona Description", true, ""),
        "dialogueExamples" => ("Chat Examples", true, ""),
        "chatHistory" => ("Chat History", true, ""),
        "nsfw" => ("Auxiliary Prompt", false, ""),
        "jailbreak" => ("Post-History Instructions", false, ""),
        "enhanceDefinitions" => ("Enhance Definitions", false, ""),
        _ => (id, false, ""),
    };
    StPromptItem {
        identifier: id.to_string(),
        name: name.to_string(),
        role: "system".to_string(),
        content: content.to_string(),
        system_prompt: true,
        marker,
        enabled: matches!(
            id,
            "main"
                | "worldInfoBefore"
                | "worldInfoAfter"
                | "charDescription"
                | "charPersonality"
                | "scenario"
                | "personaDescription"
                | "dialogueExamples"
                | "chatHistory"
        ),
        injection_position: INJECTION_POSITION_RELATIVE,
        injection_depth: None,
        injection_order: DEFAULT_INJECTION_ORDER,
        forbid_overrides: false,
        injection_trigger: Vec::new(),
        extra: Map::new(),
    }
}

/// ST 清洗与缺失锚点补回(prompt.pinned.identifiers & prompt.slot.assignment):
/// 1) 补回 prompts 中缺失的 12 个内建锚点(保持 system_prompt=true);
/// 2) 若 prompt_order 为空,填入 ST 默认 12 项顺序 + 其余自定义项;
/// 3) 删掉 prompt_order 中指向不存在 identifier 的悬空引用,并去重。
pub fn ensure_pinned_identifiers(doc: &mut StPresetDocument) {
    let existing: HashSet<String> = doc.prompts.iter().map(|p| p.identifier.clone()).collect();
    for id in PINNED_IDENTIFIERS {
        if !existing.contains(id) {
            doc.prompts.push(default_pinned_item(id));
        }
    }
    let valid_ids: HashSet<&str> = doc.prompts.iter().map(|p| p.identifier.as_str()).collect();
    if doc.prompt_order.is_empty() {
        let mut seen = HashSet::new();
        for id in [
            "main",
            "worldInfoBefore",
            "personaDescription",
            "charDescription",
            "charPersonality",
            "scenario",
            "enhanceDefinitions",
            "nsfw",
            "worldInfoAfter",
            "dialogueExamples",
            "chatHistory",
            "jailbreak",
        ] {
            let enabled = doc
                .prompts
                .iter()
                .find(|p| p.identifier == id)
                .map(|p| p.enabled)
                .unwrap_or(true);
            doc.prompt_order.push(StPromptOrderEntry {
                identifier: id.to_string(),
                enabled,
            });
            seen.insert(id.to_string());
        }
        for p in &doc.prompts {
            if !seen.contains(&p.identifier) {
                doc.prompt_order.push(StPromptOrderEntry {
                    identifier: p.identifier.clone(),
                    enabled: p.enabled,
                });
                seen.insert(p.identifier.clone());
            }
        }
    } else {
        // 清洗悬空引用与重复项
        let mut seen = HashSet::new();
        doc.prompt_order.retain(|e| {
            valid_ids.contains(e.identifier.as_str()) && seen.insert(e.identifier.clone())
        });
    }
}

/// 无损解析 ST 原生预设 JSON → `StPresetDocument`
pub fn parse_st_preset_native(
    json_text: &str,
    fallback_name: Option<&str>,
) -> Result<StPresetDocument, String> {
    let root: Value =
        serde_json::from_str(json_text).map_err(|e| format!("预设不是有效 JSON: {e}"))?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| "预设根对象必须是 JSON Object".to_string())?;
    let prompts_arr = root_obj
        .get("prompts")
        .and_then(Value::as_array)
        .ok_or_else(|| "不是有效的酒馆预设:缺少 prompts 数组".to_string())?;

    let name = root_obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(fallback_name.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("未命名预设")
        .to_string();

    let mut prompts = Vec::with_capacity(prompts_arr.len());
    let mut used_ids = HashSet::new();
    for (idx, item) in prompts_arr.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let raw_id = obj
            .get("identifier")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("prompt-{idx}"));
        let id = if used_ids.insert(raw_id.clone()) {
            raw_id
        } else {
            let dedup = format!("{raw_id}-dup{idx}");
            used_ids.insert(dedup.clone());
            dedup
        };
        let role = match obj.get("role").and_then(Value::as_str) {
            Some("system") => "system",
            Some("user") => "user",
            Some("assistant") => "assistant",
            _ => "system",
        }
        .to_string();
        // 严格遵循 ST 契约:injection_position 严格 == 1 才是 ABSOLUTE,其它/缺省一律 RELATIVE(0)
        let injection_position = match obj.get("injection_position").and_then(Value::as_u64) {
            Some(1) => INJECTION_POSITION_ABSOLUTE,
            _ => INJECTION_POSITION_RELATIVE,
        };
        // ST 契约:injection_depth 必须是真实数值(不接受字符串 "0")
        let injection_depth = obj
            .get("injection_depth")
            .and_then(Value::as_u64)
            .map(|v| v.min(u32::MAX as u64) as u32);
        let injection_order = obj
            .get("injection_order")
            .and_then(Value::as_i64)
            .map(|v| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(DEFAULT_INJECTION_ORDER);
        let injection_trigger = obj
            .get("injection_trigger")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        // 保留未显式建模的字段到 extra
        let known = [
            "identifier",
            "name",
            "role",
            "content",
            "system_prompt",
            "marker",
            "enabled",
            "injection_position",
            "injection_depth",
            "injection_order",
            "forbid_overrides",
            "injection_trigger",
        ];
        let mut extra = Map::new();
        for (k, v) in obj {
            if !known.contains(&k.as_str()) {
                extra.insert(k.clone(), v.clone());
            }
        }

        prompts.push(StPromptItem {
            identifier: id,
            name: obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            role,
            content: obj
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            system_prompt: obj
                .get("system_prompt")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            marker: obj.get("marker").and_then(Value::as_bool).unwrap_or(false),
            enabled: obj.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            injection_position,
            injection_depth,
            injection_order,
            forbid_overrides: obj
                .get("forbid_overrides")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            injection_trigger,
            extra,
        });
    }

    // prompt_order:优选 character_id == 100001 → 最大组 → 首组
    let prompt_map: HashMap<&str, bool> = prompts
        .iter()
        .map(|p| (p.identifier.as_str(), p.enabled))
        .collect();
    let mut prompt_order = Vec::new();
    match root_obj.get("prompt_order") {
        Some(Value::Array(arr)) => {
            let chosen = arr
                .iter()
                .find(|g| g.get("character_id").and_then(Value::as_i64) == Some(100001))
                .or_else(|| {
                    arr.iter().max_by_key(|g| {
                        g.get("order")
                            .and_then(Value::as_array)
                            .map(Vec::len)
                            .unwrap_or(0)
                    })
                })
                .or_else(|| arr.first());
            if let Some(group) = chosen {
                collect_order_entries(group, &prompt_map, &mut prompt_order);
            }
        }
        Some(Value::Object(map)) => {
            if let Some(group) = map.get("100001").or_else(|| map.values().next()) {
                collect_order_entries(group, &prompt_map, &mut prompt_order);
            }
        }
        _ => {}
    }

    let sampling = extract_sampling(root_obj);
    let mut raw_extra = Map::new();
    for (k, v) in root_obj {
        if !matches!(k.as_str(), "name" | "prompts" | "prompt_order") {
            raw_extra.insert(k.clone(), v.clone());
        }
    }

    let mut doc = StPresetDocument {
        name,
        prompts,
        prompt_order,
        sampling,
        raw_extra,
    };
    ensure_pinned_identifiers(&mut doc);
    Ok(doc)
}

fn collect_order_entries(
    group: &Value,
    prompt_enabled: &HashMap<&str, bool>,
    out: &mut Vec<StPromptOrderEntry>,
) {
    let Some(arr) = group.get("order").and_then(Value::as_array) else {
        return;
    };
    for item in arr {
        if let Some(id) = item.get("identifier").and_then(Value::as_str) {
            let enabled = item
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| *prompt_enabled.get(id).unwrap_or(&true));
            out.push(StPromptOrderEntry {
                identifier: id.to_string(),
                enabled,
            });
        }
    }
}

fn extract_sampling(obj: &Map<String, Value>) -> StSamplingParams {
    let f = |k: &str| obj.get(k).and_then(Value::as_f64);
    let i = |k: &str| obj.get(k).and_then(Value::as_i64);
    let u = |k: &str| {
        obj.get(k)
            .and_then(Value::as_u64)
            .map(|v| v.min(u32::MAX as u64) as u32)
    };
    let b = |k: &str| obj.get(k).and_then(Value::as_bool).unwrap_or(false);
    let s = |k: &str| {
        obj.get(k)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    StSamplingParams {
        temperature: f("temperature"),
        top_p: f("top_p"),
        top_k: i("top_k"),
        min_p: f("min_p"),
        frequency_penalty: f("frequency_penalty"),
        presence_penalty: f("presence_penalty"),
        repetition_penalty: f("repetition_penalty"),
        openai_max_tokens: u("openai_max_tokens"),
        openai_max_context: u("openai_max_context"),
        squash_system_messages: b("squash_system_messages"),
        pin_examples: b("pin_examples"),
        continue_prefill: b("continue_prefill"),
        continue_postfix: s("continue_postfix"),
        wi_format: s("wi_format"),
        scenario_format: s("scenario_format"),
        personality_format: s("personality_format"),
        new_chat_prompt: s("new_chat_prompt"),
        new_example_chat_prompt: s("new_example_chat_prompt"),
        impersonation_prompt: s("impersonation_prompt"),
    }
}

/// 将 Kedai 无损 `StPresetDocument` 导出为 SillyTavern `OpenAI Settings/*.json` 原生格式。
/// 保留全部 12 锚点、prompts[] 扩展字段、prompt_order(character_id=100001) 与非空采样参数。
pub fn export_st_preset_native(doc: &StPresetDocument) -> Value {
    let mut root = doc.raw_extra.clone();
    // 写入采样与格式参数
    let s = &doc.sampling;
    if let Some(v) = s.temperature {
        root.insert("temperature".into(), Value::from(v));
    }
    if let Some(v) = s.top_p {
        root.insert("top_p".into(), Value::from(v));
    }
    if let Some(v) = s.top_k {
        root.insert("top_k".into(), Value::from(v));
    }
    if let Some(v) = s.min_p {
        root.insert("min_p".into(), Value::from(v));
    }
    if let Some(v) = s.frequency_penalty {
        root.insert("frequency_penalty".into(), Value::from(v));
    }
    if let Some(v) = s.presence_penalty {
        root.insert("presence_penalty".into(), Value::from(v));
    }
    if let Some(v) = s.repetition_penalty {
        root.insert("repetition_penalty".into(), Value::from(v));
    }
    if let Some(v) = s.openai_max_tokens {
        root.insert("openai_max_tokens".into(), Value::from(v));
    }
    if let Some(v) = s.openai_max_context {
        root.insert("openai_max_context".into(), Value::from(v));
    }
    root.insert(
        "squash_system_messages".into(),
        Value::Bool(s.squash_system_messages),
    );
    root.insert("pin_examples".into(), Value::Bool(s.pin_examples));
    root.insert("continue_prefill".into(), Value::Bool(s.continue_prefill));
    if let Some(ref v) = s.continue_postfix {
        root.insert("continue_postfix".into(), Value::String(v.clone()));
    }
    if let Some(ref v) = s.wi_format {
        root.insert("wi_format".into(), Value::String(v.clone()));
    }
    if let Some(ref v) = s.scenario_format {
        root.insert("scenario_format".into(), Value::String(v.clone()));
    }
    if let Some(ref v) = s.personality_format {
        root.insert("personality_format".into(), Value::String(v.clone()));
    }
    if let Some(ref v) = s.new_chat_prompt {
        root.insert("new_chat_prompt".into(), Value::String(v.clone()));
    }
    if let Some(ref v) = s.new_example_chat_prompt {
        root.insert("new_example_chat_prompt".into(), Value::String(v.clone()));
    }
    if let Some(ref v) = s.impersonation_prompt {
        root.insert("impersonation_prompt".into(), Value::String(v.clone()));
    }

    let prompts: Vec<Value> = doc
        .prompts
        .iter()
        .map(|item| {
            let mut m = item.extra.clone();
            m.insert("identifier".into(), Value::String(item.identifier.clone()));
            m.insert("name".into(), Value::String(item.name.clone()));
            m.insert("role".into(), Value::String(item.role.clone()));
            m.insert("content".into(), Value::String(item.content.clone()));
            m.insert("system_prompt".into(), Value::Bool(item.system_prompt));
            m.insert("marker".into(), Value::Bool(item.marker));
            m.insert("enabled".into(), Value::Bool(item.enabled));
            m.insert(
                "injection_position".into(),
                Value::from(item.injection_position),
            );
            if let Some(d) = item.injection_depth {
                m.insert("injection_depth".into(), Value::from(d));
            }
            m.insert("injection_order".into(), Value::from(item.injection_order));
            m.insert(
                "forbid_overrides".into(),
                Value::Bool(item.forbid_overrides),
            );
            if !item.injection_trigger.is_empty() {
                m.insert(
                    "injection_trigger".into(),
                    Value::Array(
                        item.injection_trigger
                            .iter()
                            .cloned()
                            .map(Value::String)
                            .collect(),
                    ),
                );
            }
            Value::Object(m)
        })
        .collect();
    root.insert("prompts".into(), Value::Array(prompts));

    let order_entries: Vec<Value> = doc
        .prompt_order
        .iter()
        .map(|e| {
            serde_json::json!({
                "identifier": e.identifier,
                "enabled": e.enabled,
            })
        })
        .collect();
    root.insert(
        "prompt_order".into(),
        serde_json::json!([
            {
                "character_id": 100001,
                "order": order_entries,
            }
        ]),
    );
    Value::Object(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_native_st_preset_losslessly_and_backfills_12_anchors() {
        let raw = r#"{
            "name": "测试原生预设",
            "temperature": 0.85,
            "top_p": 0.92,
            "openai_max_tokens": 2048,
            "prompts": [
                { "identifier": "main", "name": "Main", "role": "system", "content": "主提示词", "system_prompt": true },
                { "identifier": "abs1", "name": "深度提醒", "role": "system", "content": "记住风格", "injection_position": 1, "injection_depth": 2, "injection_order": 50 },
                { "identifier": "prefill", "name": "预填", "role": "assistant", "content": "好的：", "injection_position": 0 }
            ],
            "prompt_order": [
                { "character_id": 100000, "order": [{ "identifier": "main", "enabled": false }] },
                { "character_id": 100001, "order": [
                    { "identifier": "main", "enabled": true },
                    { "identifier": "dangling_ghost", "enabled": true },
                    { "identifier": "chatHistory", "enabled": true },
                    { "identifier": "abs1", "enabled": true },
                    { "identifier": "prefill", "enabled": true }
                ] }
            ]
        }"#;
        let doc = parse_st_preset_native(raw, None).unwrap();
        assert_eq!(doc.name, "测试原生预设");
        // 12 个内建锚点全部存在(缺失的自动补回)
        for id in PINNED_IDENTIFIERS {
            assert!(
                doc.prompts.iter().any(|p| p.identifier == id),
                "missing pinned anchor: {id}"
            );
        }
        // 优先取 100001 组,悬空引用 dangling_ghost 被清洗,chatHistory 因已补回而保留
        let order_ids: Vec<&str> = doc
            .prompt_order
            .iter()
            .map(|e| e.identifier.as_str())
            .collect();
        assert_eq!(order_ids, vec!["main", "chatHistory", "abs1", "prefill"]);
        let abs1 = doc.prompts.iter().find(|p| p.identifier == "abs1").unwrap();
        assert_eq!(abs1.injection_position, INJECTION_POSITION_ABSOLUTE);
        assert_eq!(abs1.injection_depth, Some(2));
        assert_eq!(abs1.injection_order, 50);
        // 采样参数完整提取
        assert_eq!(doc.sampling.temperature, Some(0.85));
        assert_eq!(doc.sampling.top_p, Some(0.92));
        assert_eq!(doc.sampling.openai_max_tokens, Some(2048));

        // 原生导出往返验证：保留 100001 prompt_order、采样参数、绝对深度定位
        let exported = export_st_preset_native(&doc);
        let exported_str = serde_json::to_string(&exported).unwrap();
        let reparsed = parse_st_preset_native(&exported_str, None).unwrap();
        assert_eq!(reparsed.sampling.temperature, Some(0.85));
        assert_eq!(reparsed.sampling.top_p, Some(0.92));
        assert_eq!(reparsed.sampling.openai_max_tokens, Some(2048));
        assert_eq!(
            reparsed
                .prompt_order
                .iter()
                .map(|e| e.identifier.as_str())
                .collect::<Vec<_>>(),
            vec!["main", "chatHistory", "abs1", "prefill"]
        );
        let reparsed_abs = reparsed
            .prompts
            .iter()
            .find(|p| p.identifier == "abs1")
            .unwrap();
        assert_eq!(reparsed_abs.injection_position, INJECTION_POSITION_ABSOLUTE);
        assert_eq!(reparsed_abs.injection_depth, Some(2));
        assert_eq!(reparsed_abs.injection_order, 50);
    }

    #[test]
    fn extracts_preset_scoped_regex_scripts_from_raw_extra() {
        let raw = r#"{
            "name": "小猫之神",
            "prompts": [],
            "prompt_order": [],
            "extensions": {
                "regex_scripts": [
                    {
                        "id": "r1",
                        "scriptName": "思维链折叠",
                        "findRegex": "<think_nya>([\\s\\S]*?)</think_nya>",
                        "replaceString": "<details>$1</details>",
                        "placement": [2],
                        "markdownOnly": true,
                        "promptOnly": false,
                        "disabled": false
                    }
                ]
            }
        }"#;
        let doc = parse_st_preset_native(raw, None).unwrap();
        let scripts = doc.extract_regex_scripts();
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].script_name, "思维链折叠");
        assert!(scripts[0].markdown_only);
        assert!(scripts[0].enabled);

        let dup = crate::parsing::regex_script::deduplicate_regex_scripts(vec![
            scripts[0].clone(),
            scripts[0].clone(),
        ]);
        assert_eq!(dup.len(), 1);
    }

    #[test]
    fn extracts_spreset_regex_binding_and_prefers_enabled_on_dedup() {
        let raw = r#"{
            "name": "SPreset 小猫预设",
            "prompts": [],
            "prompt_order": [],
            "extensions": {
                "SPreset": {
                    "RegexBinding": {
                        "regexes": [
                            {
                                "id": "sp-1",
                                "scriptName": "思维链折叠",
                                "findRegex": "/<think_nya>([\\s\\S]*?)<\\/think_nya>/g",
                                "replaceString": "<details>$1</details>",
                                "placement": [2],
                                "markdownOnly": true,
                                "promptOnly": false,
                                "disabled": false
                            }
                        ]
                    }
                }
            }
        }"#;
        let doc = parse_st_preset_native(raw, None).unwrap();
        let scripts = doc.extract_regex_scripts();
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].script_name, "思维链折叠");
        assert!(scripts[0].enabled);

        let mut disabled_copy = scripts[0].clone();
        disabled_copy.enabled = false;
        let merged = crate::parsing::regex_script::deduplicate_regex_scripts(vec![
            disabled_copy,
            scripts[0].clone(),
        ]);
        assert_eq!(merged.len(), 1);
        assert!(
            merged[0].enabled,
            "先出现的停用副本不得吞掉后出现的启用规则"
        );
    }
}
