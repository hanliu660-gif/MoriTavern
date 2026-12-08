// 世界书(World Info / Lorebook)解析
// 兼容两种来源:
//   1. 独立世界书 JSON(SillyTavern 导出格式:顶层 {"entries": {...对象|数组}} 或 {"originalData": {...}})
//   2. 角色卡 data_raw.character_book.entries(数组,snake_case 字段)
// 条目字段同时兼容 camelCase(ST 新格式:keys/uid/disable)与 snake_case(角色卡:keys/id/enabled)。
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// 正则编译缓存(2026-09-14 性能修复)。
///
/// 背景:`entry_matches_texts` 的 use_regex 分支此前**每次调用都现场**
/// `RegexBuilder::new(pat).build()`。正则编译是重量级操作,而世界书条目每轮生成
/// 都要匹配一次——实测(release,真实角色卡 54 条条目)纯正则编译耗时 **9.293 ms/轮**,
/// 而编译后的匹配本身仅 **0.026 ms**,即 99.7% 的时间花在重复编译上。
///
/// 设计取舍:不在 `WorldEntry` 上加预编译字段——该结构派生 Serialize/Deserialize/
/// PartialEq 且有十余处构造点(含跨模块测试),加字段会牵动面过大。正则编译结果
/// 完全由 `(pattern, case_insensitive)` 决定,故用进程级缓存即可,零结构改动、零调用点改动。
/// 容量上限防病态增长(世界书条目是静态数据,实际条目数在数百量级)。
const REGEX_CACHE_CAP: usize = 4096;

type RegexCache = Mutex<HashMap<(String, bool), Option<Arc<regex::Regex>>>>;

fn regex_cache() -> &'static RegexCache {
    static CACHE: OnceLock<RegexCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 按 (pattern, 大小写敏感) 取编译后的正则;编译失败返回 None 并缓存该结果
/// (与既有「编译失败跳过该 pattern、不拖垮整条目」容错语义一致;失败也缓存,
/// 避免每轮对同一坏模式重复尝试编译)。
pub fn compile_regex_cached(pattern: &str, case_sensitive: bool) -> Option<Arc<regex::Regex>> {
    let key = (pattern.to_string(), case_sensitive);
    let cache = regex_cache();
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let compiled = regex::RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .build()
        .ok()
        .map(Arc::new);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= REGEX_CACHE_CAP {
            // 简单清空而非 LRU:条目数远超需求,清空后重建代价可忽略
            guard.clear();
        }
        guard.insert(key, compiled.clone());
    }
    compiled
}

/// 规范化后的世界书条目(可序列化供 API 返回)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorldEntry {
    /// 数值 id:优先 uid/id,缺失时用序号
    pub id: i64,
    /// 注释/标题(如 "地点"、"世界观")
    pub comment: String,
    /// 触发关键字(子串匹配)
    pub keys: Vec<String>,
    /// 副关键词(ST keysecondary / secondary_keys,命中条件与 keys 并列)
    #[serde(default)]
    pub keys_secondary: Vec<String>,
    /// 可选正则表达式(SillyTavern World Info 的 regex 字段);use_regex=true 时优先于 keys 匹配
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    /// 是否启用正则匹配(兼容 useRegex / use_regex)
    #[serde(default)]
    pub use_regex: bool,
    pub content: String,
    /// constant=true 时始终注入,不受 key 匹配限制
    pub constant: bool,
    /// 是否启用(兼容 enabled / disable 两个字段;缺省视为启用)
    pub enabled: bool,
    /// 注入位置权重(0=before_char ... 4=after_char;本项目统一并入 system,仅用于排序)
    pub position: i64,
    /// 插入深度(ST `depth` / `extensions.depth`):position=atDepth 时从末尾算注入位置。
    /// **不是关键词扫描窗口**——扫描窗口见 `scan_depth`。
    #[serde(default = "default_depth")]
    pub depth: i64,
    /// 关键词扫描窗口(ST `scanDepth` / `extensions.scan_depth`):只扫最近 N 条
    /// (0 = 全部历史)。None = 条目未声明,由调用方按场景给兜底(见 `scan_window_len`)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_depth: Option<i64>,
    /// 注入顺序(ST order / insertion_order):同 position 内的条目先后
    #[serde(default = "default_order")]
    pub order: i64,
    /// 关键词大小写敏感(ST caseSensitive / case_sensitive)
    #[serde(default)]
    pub case_sensitive: bool,
    /// 粘性(ST sticky):命中后接下来 N 条消息持续注入
    #[serde(default)]
    pub sticky: i64,
    /// 冷却(ST cooldown):命中后 N 条消息内不再触发
    #[serde(default)]
    pub cooldown: i64,
    /// 命中概率%(ST probability + useProbability)
    #[serde(default = "default_probability")]
    pub probability: i64,
    /// 是否启用概率(useProbability / use_probability;对齐 ST world-info.js:5644 默认 true)
    #[serde(default = "default_use_probability")]
    pub use_probability: bool,
    /// 注入消息角色(system / user / assistant;本项目扩展字段):
    /// None = 缺省按注入位置决定 —— 常驻条目默认 system(并入系统提示词),
    /// 激发条目默认 user(追加最新用户消息尾部)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// ST-Prompt-Template 兼容:内容开头解析出的 `@@` 装饰器行原文
    /// (如 "@@if variables.affection > 50"),对应 content 已剥离装饰器行;
    /// 未识别的装饰器也保留在此(兼容层不丢信息)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decorators: Vec<String>,
    /// ST 扩展匹配与递归控制标记(selective / selective_logic / match_whole_words / recursion)
    #[serde(flatten, default)]
    pub st: super::world_book_match::WorldStFlags,
}

fn default_depth() -> i64 {
    4
}
fn default_order() -> i64 {
    100
}
fn default_probability() -> i64 {
    100
}
fn default_use_probability() -> bool {
    true
}

/// 解析内容开头的 `@@` 装饰器行(ST-Prompt-Template 兼容)。
///
/// 规则:
///   - 装饰器行必须在内容开头、每行一个、相邻行之间不能有空行;
///     遇第一个非装饰器行(不以 `@@` 开头)或空行即停止
///   - 装饰器名称与参数以第一个空格分隔,如 `@@if variables.affection > 50`
///     → decorators 存整行 `"@@if variables.affection > 50"`
///   - `@@@` 前缀转义:`@@@activate` 表示字面 `@@activate`(不生效,保留为内容)
///   - 未识别的 `@@xxx` 仍保留在 decorators(兼容层不丢信息)
///
/// 返回 (装饰器行集合, 剥离装饰器行后的 clean_content)。
pub fn parse_decorators(content: &str) -> (Vec<String>, String) {
    let mut decorators: Vec<String> = Vec::new();
    let mut clean: Vec<String> = Vec::new();
    let mut in_decorator_section = true;
    for line in content.split('\n') {
        // 装饰器行比较前先剥掉行尾空白(兼容 \r\n),内容行保持原文
        let t = line.trim_end();
        if in_decorator_section {
            if t.is_empty() {
                // 空行:装饰器区结束,空行本身保留在内容里
                in_decorator_section = false;
                clean.push(line.to_string());
                continue;
            }
            if let Some(rest) = t.strip_prefix("@@@") {
                // 转义:@@@ 表示字面 @@(剥掉一个 @),保留为内容;
                // 转义只影响本行,装饰器区继续扫描后续 @@ 行
                clean.push(format!("@@{rest}"));
                continue;
            }
            if t.starts_with("@@") {
                decorators.push(t.to_string());
                continue;
            }
            // 非装饰器行:装饰器区结束,该行计入内容
            in_decorator_section = false;
        }
        clean.push(line.to_string());
    }
    (decorators, clean.join("\n"))
}

/// 条目装饰器判定辅助(engine 层直接调用,判定语义集中在此层)。
/// 装饰器名 = 整行的第一个空格前部分(含 `@@` 前缀),如 "@@if"。
#[derive(Debug, Clone, Default)]
pub struct EntryDecorators {
    /// 装饰器整行原文(与 args 一一对应)
    pub all: Vec<String>,
    /// 每个装饰器的参数部分(第一个空格后的内容,无参数为空串)
    pub args: Vec<String>,
}

impl EntryDecorators {
    /// 装饰器名精确匹配(如 "@@if")
    pub fn has(&self, name: &str) -> bool {
        self.all.iter().any(|l| decorator_name(l) == name)
    }

    /// 命中任意一个装饰器名
    pub fn has_any(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.has(n))
    }

    /// 取该装饰器的参数(第一个空格后的内容;无参数返回空串;装饰器不存在返回 None)
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.all
            .iter()
            .position(|l| decorator_name(l) == name)
            .map(|i| self.args[i].as_str())
    }
}

/// 装饰器名:整行第一个空格前的部分(无空格则整行)
fn decorator_name(line: &str) -> &str {
    let t = line.trim();
    match t.find(' ') {
        Some(i) => &t[..i],
        None => t,
    }
}

/// 从条目提取装饰器判定辅助(engine 层直接调用)
pub fn parse_entry_decorators(e: &WorldEntry) -> EntryDecorators {
    let mut all = Vec::new();
    let mut args = Vec::new();
    for line in &e.decorators {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        // 参数 = 第一个空格后的内容;无空格 → 无参数
        let arg = match t.find(' ') {
            Some(i) => t[i + 1..].trim().to_string(),
            None => String::new(),
        };
        all.push(t.to_string());
        args.push(arg);
    }
    EntryDecorators { all, args }
}

/// 解析结果(独立世界书文件)
pub struct ParsedWorldBook {
    /// 世界书名称:data.name || character_book.name || 文件名去扩展名
    pub name: String,
    /// 规范化条目(按 position,id 稳定排序)
    pub entries: Vec<WorldEntry>,
    /// 原始 JSON 完整保留(无损)
    pub data_raw: Value,
}

/// 从文件字节解析独立世界书(UTF-8 JSON)
pub fn parse_world_book_file(
    buffer: &[u8],
    original_name: &str,
) -> Result<ParsedWorldBook, String> {
    let text = String::from_utf8_lossy(buffer);
    let data: Value = serde_json::from_str(&text)
        .map_err(|e| format!("无法解析世界书 \"{original_name}\":不是有效的 JSON({e})"))?;
    if !data.is_object() {
        return Err(format!(
            "无法解析世界书 \"{original_name}\":JSON 顶层须为对象"
        ));
    }
    let entries = collect_entries(&data);
    if entries.is_empty() {
        return Err(format!(
            "无法解析世界书 \"{original_name}\":未找到任何有效条目(entries)"
        ));
    }
    let name = pick_name(&data, original_name);
    Ok(ParsedWorldBook {
        name,
        entries,
        data_raw: data,
    })
}

/// 从任意 JSON 收集规范化条目:
///   - value["entries"] 为对象(ST 用数字 uid 作键)或数组
///   - value 本身为数组
///   - value 本身为单条目对象(含 content 或 keys)
pub fn collect_entries(value: &Value) -> Vec<WorldEntry> {
    let mut out: Vec<WorldEntry> = Vec::new();
    if let Some(entries) = value.get("entries") {
        if let Some(arr) = entries.as_array() {
            for v in arr {
                if let Some(e) = normalize_entry(v) {
                    out.push(e);
                }
            }
        } else if let Some(map) = entries.as_object() {
            // 对象形式:遍历 value(uid 作键),顺序不保证,靠 position+id 排序兜底
            for v in map.values() {
                if let Some(e) = normalize_entry(v) {
                    out.push(e);
                }
            }
        }
    } else if let Some(arr) = value.as_array() {
        for v in arr {
            if let Some(e) = normalize_entry(v) {
                out.push(e);
            }
        }
    } else if value.is_object()
        && (value.get("content").is_some()
            || value.get("keys").is_some()
            || value.get("key").is_some())
    {
        if let Some(e) = normalize_entry(value) {
            out.push(e);
        }
    }
    // 稳定排序:position 升序 → order(注入顺序)升序 → id 升序(与酒馆 displayIndex/insertion_order 一致)
    out.sort_by(|a, b| {
        a.position
            .cmp(&b.position)
            .then(a.order.cmp(&b.order))
            .then(a.id.cmp(&b.id))
    });
    out
}

/// 从角色卡 data_raw 提取内嵌世界书条目(character_book.entries)
/// 兼容 V2(顶层 character_book)与 V3(data.character_book)两种布局。
pub fn character_book_entries(data_raw: &Value) -> Vec<WorldEntry> {
    let candidates = [
        data_raw.get("character_book"),
        data_raw.get("data").and_then(|d| d.get("character_book")),
    ];
    for cb in candidates.into_iter().flatten() {
        let entries = collect_entries(cb);
        if !entries.is_empty() {
            return entries;
        }
    }
    Vec::new()
}

/// 读取角色卡内嵌世界书的递归扫描声明（character_book.recursive_scanning / recursiveScanning）。
/// ST V2/V3 规范默认关闭递归（false/None），避免全城索引类常驻条目递归引爆整本世界书。
pub fn character_book_recursive_scanning(data_raw: &Value) -> Option<bool> {
    let candidates = [
        data_raw.get("character_book"),
        data_raw.get("data").and_then(|d| d.get("character_book")),
    ];
    for cb in candidates.into_iter().flatten() {
        if let Some(b) = cb
            .get("recursive_scanning")
            .or_else(|| cb.get("recursiveScanning"))
            .and_then(|v| v.as_bool())
        {
            return Some(b);
        }
    }
    None
}

/// 单条规范化;无 content 且无 keys 且无 regex 的条目视为无效,返回 None
fn normalize_entry(v: &Value) -> Option<WorldEntry> {
    let content = v
        .get("content")
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .to_string();
    let keys = read_keys(v);
    let regex = v
        .get("regex")
        .and_then(|r| r.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    // ST-Prompt-Template 装饰器:内容开头的 @@ 行被剥离存 decorators,剩余为实际内容
    let (decorators, content) = parse_decorators(&content);
    if content.is_empty() && keys.is_empty() && regex.is_none() {
        return None;
    }
    let id = v
        .get("uid")
        .or_else(|| v.get("id"))
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    let comment = v
        .get("comment")
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .to_string();
    let constant = v.get("constant").and_then(|c| c.as_bool()).unwrap_or(false);
    // 正则:regex 字符串 + use_regex(兼容 useRegex)。
    // ST 语义:use_regex=true 时 keys/keys_secondary 本身就是正则模式列表
    // (角色卡条目常无独立 regex 字段,如板板鸭卡全条目 use_regex=true + keys 触发词);
    // 独立 regex 字段优先,缺失时命中阶段把 keys 当正则编译,全无效才判不命中。
    let use_regex = v
        .get("use_regex")
        .or_else(|| v.get("useRegex"))
        .and_then(|u| u.as_bool())
        .unwrap_or(false);
    // enabled 字段优先;其次 disable(ST 导出用 disable 表示停用);缺省视为启用
    let enabled = match v.get("enabled") {
        Some(e) => e.as_bool().unwrap_or(true),
        None => match v.get("disable") {
            Some(d) => !d.as_bool().unwrap_or(false),
            None => true,
        },
    };
    // 副关键词:keysecondary / secondary_keys(与 keys 同样兼容 string/array)
    let keys_secondary = read_field_list(v, &["keysecondary", "secondary_keys"]);
    // 位置:数字 0-4,或 ST 导出字符串 before_char/1/2/3/after_char
    let position = read_position(v);
    // 扫描深度(ST depth;数字)。角色卡导出常把 depth 放在 extensions 内
    // (与 probability 同一形态,见下方),顶层优先、extensions 兜底。
    // 注意:这是**插入深度**(position=atDepth 用),不是关键词扫描窗口。
    let depth = v
        .get("depth")
        .or_else(|| v.get("extensions").and_then(|e| e.get("depth")))
        .and_then(|d| d.as_i64())
        .unwrap_or(default_depth());
    // 关键词扫描窗口:ST 的 scanDepth(角色卡落在 extensions.scan_depth)。
    // 与 depth 是**两个字段**,不可互换(2026-09-14 吸血鬼卡「丢格式」根因:
    // 格式条目 extensions.depth=1 曾被当成扫描窗口,窗口收窄到 1 条 →
    // 带触发词的 chat_history 永不命中 → 响应格式规范不注入)。
    let scan_depth = v
        .get("scan_depth")
        .or_else(|| v.get("scanDepth"))
        .or_else(|| v.get("extensions").and_then(|e| e.get("scan_depth")))
        .and_then(|d| d.as_i64());
    // 注入顺序:order(ST) / insertion_order(originalData);缺省 100
    let order = v
        .get("order")
        .or_else(|| v.get("insertion_order"))
        .and_then(|o| o.as_i64())
        .unwrap_or(default_order());
    // 大小写敏感:caseSensitive / case_sensitive(顶层优先,extensions 兜底)
    let case_sensitive = v
        .get("case_sensitive")
        .or_else(|| v.get("caseSensitive"))
        .or_else(|| v.get("extensions").and_then(|e| e.get("case_sensitive")))
        .or_else(|| v.get("extensions").and_then(|e| e.get("caseSensitive")))
        .and_then(|c| c.as_bool())
        .unwrap_or(false);
    // 粘性/冷却:sticky / cooldown(顶层优先,extensions 兜底)
    let sticky = v
        .get("sticky")
        .or_else(|| v.get("extensions").and_then(|e| e.get("sticky")))
        .and_then(|s| s.as_i64())
        .unwrap_or(0);
    let cooldown = v
        .get("cooldown")
        .or_else(|| v.get("extensions").and_then(|e| e.get("cooldown")))
        .and_then(|c| c.as_i64())
        .unwrap_or(0);
    // 概率:probability + useProbability(顶层优先,extensions 兜底;缺省 true 对齐 ST world-info.js:5644)
    let probability = v
        .get("probability")
        .or_else(|| v.get("extensions").and_then(|e| e.get("probability")))
        .and_then(|p| p.as_i64())
        .unwrap_or(default_probability());
    let use_probability = v
        .get("use_probability")
        .or_else(|| v.get("useProbability"))
        .or_else(|| v.get("extensions").and_then(|e| e.get("use_probability")))
        .or_else(|| v.get("extensions").and_then(|e| e.get("useProbability")))
        .and_then(|u| u.as_bool())
        .unwrap_or(default_use_probability());
    // 注入角色(system / user / assistant;缺省 None = 按位置语义决定)
    let role = read_role(v);
    let st = super::world_book_match::read_st_flags(v);
    Some(WorldEntry {
        id,
        comment,
        keys,
        keys_secondary,
        regex,
        use_regex,
        content,
        constant,
        enabled,
        position,
        depth,
        scan_depth,
        order,
        case_sensitive,
        sticky,
        cooldown,
        probability,
        use_probability,
        role,
        decorators,
        st,
    })
}

/// 读取 position:优先顶层数字,其次 extensions.position(ST V2/V3 真实位 0..=4),最后兜底顶层字符串
fn read_position(v: &Value) -> i64 {
    super::world_book_convert::read_entry_position(v)
}

/// 读取注入角色:接受字符串 system/user/assistant,或 ST 数字 0/1/2
/// (0=system, 1=user, 2=assistant)。角色卡导出常把 role 放在 extensions 内,
/// 故顶层 role 优先、extensions.role 兜底;无法识别时返回 None(按位置语义取缺省角色)。
fn read_role(v: &Value) -> Option<String> {
    let raw = v
        .get("role")
        .or_else(|| v.get("extensions").and_then(|e| e.get("role")))?;
    if let Some(s) = raw.as_str() {
        let t = s.trim();
        return match t {
            "system" | "user" | "assistant" => Some(t.to_string()),
            "0" => Some("system".to_string()),
            "1" => Some("user".to_string()),
            "2" => Some("assistant".to_string()),
            _ => None,
        };
    }
    match raw.as_i64() {
        Some(0) => Some("system".to_string()),
        Some(1) => Some("user".to_string()),
        Some(2) => Some("assistant".to_string()),
        _ => None,
    }
}

/// 读取字符串/数组字段(keysecondary / secondary_keys 等)
fn read_field_list(v: &Value, fields: &[&str]) -> Vec<String> {
    for field in fields {
        if let Some(k) = v.get(field) {
            if let Some(s) = k.as_str() {
                if !s.is_empty() {
                    return vec![s.to_string()];
                }
            }
            if let Some(arr) = k.as_array() {
                let mut out = Vec::new();
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if !s.is_empty() {
                            out.push(s.to_string());
                        }
                    }
                }
                return out;
            }
        }
    }
    Vec::new()
}

/// 关键词扫描窗口长度(主引擎与 generate-raw 共用,避免两侧口径漂移)。
///
/// ST 语义:窗口由条目 `scanDepth`(角色卡 `extensions.scan_depth`)决定;
/// `depth`(`extensions.depth`)是**插入深度**,只在 `position=atDepth` 时生效,
/// 不能当扫描窗口用——混用会把窗口错误收窄(2026-09-14 吸血鬼卡「丢格式」根因:
/// 响应格式条目 extensions.depth=1 被误当窗口 → 带 `system log` 触发词的
/// chat_history 落在窗口外 → 格式规范不注入 → 卡片 JSON 解析失败)。
///
/// `texts_len` 为可扫描消息条数;条目未声明 scan_depth 时用 `fallback`
/// (<=0 表示不限制 = 全部)。返回实际窗口长度,恒不超过 `texts_len`。
pub fn scan_window_len(e: &WorldEntry, texts_len: usize, fallback: i64) -> usize {
    let depth = e.scan_depth.unwrap_or(fallback);
    if depth <= 0 {
        texts_len
    } else {
        (depth as usize).min(texts_len)
    }
}

/// 条目内容匹配判定(主引擎与 generate-raw 共用):
/// 在扫描窗口 texts(已按条目 depth 截取)内任一文本命中即 true。
/// - use_regex=true:独立 regex 字段优先;否则按 ST 语义把 keys/keys_secondary 当正则逐个编译,
///   编译失败的模式跳过(不拖垮整条目);case_sensitive=false 时大小写不敏感
/// - use_regex=false:keys + 副关键词子串命中,大小写敏感按条目设置
pub fn entry_matches_texts(e: &WorldEntry, texts: &[String]) -> bool {
    entry_matches_texts_prepared(e, texts, None)
}

/// 与 [`entry_matches_texts`] 同语义,但允许调用方复用**已小写化**的文本池。
///
/// `lowered` 为 `None` 时按需现算(既有调用方);`Some` 时必须与 `texts` 等长且逐条
/// 对应——由 `WorldScanPool` 每轮构建一次,
/// 避免「每个大小写不敏感条目都把整段历史重新小写化」的 O(条目数×历史) 开销。
pub fn entry_matches_texts_prepared(
    e: &WorldEntry,
    texts: &[String],
    lowered: Option<&[String]>,
) -> bool {
    super::world_book_match::entry_matches_texts_st(e, texts, lowered)
}

/// 该条目在子串分支是否可能消费小写池(ALGO-6,2026-11-05)。
pub fn entry_needs_lowered(e: &WorldEntry) -> bool {
    if e.use_regex || e.case_sensitive {
        return false;
    }
    e.keys
        .iter()
        .chain(e.keys_secondary.iter())
        .any(|k| !k.trim().is_empty())
}

/// 命中后的概率闸(use_probability + probability%;0 永不过,100 恒过)
pub fn entry_probability_pass(e: &WorldEntry, roll: i64) -> bool {
    if !e.use_probability {
        return true;
    }
    e.probability > 0 && roll < e.probability
}

/// WorldEntry → 编辑视图(含 position/depth/order 等,供前端展示/编辑)
pub fn entry_to_view(e: &WorldEntry) -> crate::models::types::WorldBookEntryView {
    crate::models::types::WorldBookEntryView {
        id: e.id,
        comment: e.comment.clone(),
        keys: e.keys.clone(),
        keys_secondary: e.keys_secondary.clone(),
        regex: e.regex.clone(),
        use_regex: e.use_regex,
        constant: e.constant,
        enabled: e.enabled,
        content: e.content.clone(),
        position: e.position,
        depth: e.depth,
        scan_depth: e.scan_depth,
        order: e.order,
        case_sensitive: e.case_sensitive,
        sticky: e.sticky,
        cooldown: e.cooldown,
        probability: e.probability,
        use_probability: e.use_probability,
        role: e.role.clone(),
    }
}

/// 编辑视图 → JSON 对象(写回 data_raw.entries 用)
/// 统一输出 ST/角色卡兼容字段:uid/id、keys(数组)、use_regex、disable(ST 惯用,enabled 反转)、
/// position、depth、order、keysecondary、case_sensitive、sticky、cooldown、probability。
/// 注意:未改动的 extensions 保留(data_raw 全量持久化,此处仅补写条目顶层字段)。
pub fn view_to_value(v: &crate::models::types::WorldBookEntryView) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("id".into(), serde_json::json!(v.id));
    m.insert("uid".into(), serde_json::json!(v.id));
    m.insert("comment".into(), serde_json::json!(v.comment));
    m.insert("keys".into(), serde_json::json!(v.keys));
    m.insert("keysecondary".into(), serde_json::json!(v.keys_secondary));
    if let Some(r) = &v.regex {
        m.insert("regex".into(), serde_json::json!(r));
    } else {
        // 显式 null:合并时覆盖原始值,避免用户清空正则后旧值"复活"
        m.insert("regex".into(), Value::Null);
    }
    m.insert("use_regex".into(), serde_json::json!(v.use_regex));
    m.insert("constant".into(), serde_json::json!(v.constant));
    // 用 disable 字段承载启用状态(与 ST/角色卡 V2 惯用一致),enabled 也一并写保证兼容
    m.insert("disable".into(), serde_json::json!(!v.enabled));
    m.insert("enabled".into(), serde_json::json!(v.enabled));
    m.insert("content".into(), serde_json::json!(v.content));
    m.insert("position".into(), serde_json::json!(v.position));
    m.insert("depth".into(), serde_json::json!(v.depth));
    // 扫描窗口:仅在有值时写顶层(顶层优先于 extensions,见 parse 侧优先级)。
    // None 刻意**不产出键、也不写 null**:null/0 经 scan_window_len 会把已声明窗口打回
    // depth 兜底(0 = 扫全部),一次无关编辑即静默改变触发行为——与 regex/role 的清空惯例相反。
    if let Some(sd) = v.scan_depth {
        m.insert("scan_depth".into(), serde_json::json!(sd));
    }
    m.insert("order".into(), serde_json::json!(v.order));
    m.insert("case_sensitive".into(), serde_json::json!(v.case_sensitive));
    m.insert("sticky".into(), serde_json::json!(v.sticky));
    m.insert("cooldown".into(), serde_json::json!(v.cooldown));
    m.insert("probability".into(), serde_json::json!(v.probability));
    m.insert(
        "use_probability".into(),
        serde_json::json!(v.use_probability),
    );
    // 角色卡惯用 secondary_keys、ST 惯用 keysecondary:两侧同写,避免原始键残留成"影子值"
    m.insert("secondary_keys".into(), serde_json::json!(v.keys_secondary));
    if let Some(r) = &v.role {
        m.insert("role".into(), serde_json::json!(r));
    } else {
        m.insert("role".into(), Value::Null);
    }
    Value::Object(m)
}

/// 取条目 uid:兼容 uid / id(与 normalize_entry 同口径)
fn value_uid(v: &Value) -> Option<i64> {
    v.get("uid")
        .or_else(|| v.get("id"))
        .and_then(|x| x.as_i64())
}

/// 把视图字段叠加到原始条目对象上,**未承载的字段原样保留**(extensions、author 自定义键等)。
///
/// 原实现是整体替换条目对象 → 角色卡把 depth/role/scan_depth 写在 `extensions` 内时,
/// 任何一次编辑保存都会静默抹掉这些字段(与本节注释承诺的「保留」不符);
/// 抹掉后就退化成缺省值,世界书触发行为随之改变。
fn overlay_view(original: Option<&Value>, view_json: Value) -> Value {
    let mut base = original
        .and_then(|o| o.as_object())
        .cloned()
        .unwrap_or_default();
    if let Some(fields) = view_json.as_object() {
        for (k, v) in fields {
            base.insert(k.clone(), v.clone());
        }
    }
    Value::Object(base)
}

/// 写回条目容器:PUT 的语义是「**叠加视图 + 显式 removed 删除**」。
///
/// - 不在视图内、也不在 `removed` 里的条目**一律保留**——前端打开编辑器时取的是快照,
///   保存前窗口期内模型/卡脚本的写入不得被「全量回写」静默删除;
/// - 只有 `removed` 显式列出的 uid 才删除;
/// - 视图命中的条目做**字段叠加**(保留 extensions/作者自定义键);
/// - 未命中的视图条目追加为新条目。
///
/// 数组形态与对象形态同口径:此前数组是整组替换,角色卡内嵌书(常为数组)同样会
/// 在窗口期删除他人写入。
pub fn merge_entries_into(
    entries_value: &mut Value,
    views: &[crate::models::types::WorldBookEntryView],
    removed: &[i64],
) {
    let removed: std::collections::HashSet<i64> = removed.iter().copied().collect();
    if let Some(map) = entries_value.as_object_mut() {
        let mut new_map: serde_json::Map<String, Value> = serde_json::Map::new();
        // 保留非条目字段与未删除的条目
        for (k, v) in map.iter() {
            let key_uid = k.parse::<i64>().ok();
            let val_uid = value_uid(v);
            if key_uid.is_some_and(|u| removed.contains(&u))
                || val_uid.is_some_and(|u| removed.contains(&u))
            {
                continue;
            }
            new_map.insert(k.clone(), v.clone());
        }
        for v in views {
            // removed 优先于视图:同一 uid 同时出现在两处时按删除处理
            if removed.contains(&v.id) {
                continue;
            }
            let key = new_map.iter().find_map(|(k, val)| {
                let key_uid = k.parse::<i64>().ok();
                (key_uid == Some(v.id) || value_uid(val) == Some(v.id)).then(|| k.clone())
            });
            match key {
                Some(key) => {
                    let original = new_map.get(&key).cloned();
                    new_map.insert(key, overlay_view(original.as_ref(), view_to_value(v)));
                }
                None => {
                    new_map.insert(v.id.to_string(), view_to_value(v));
                }
            }
        }
        *map = new_map;
    } else if let Some(arr) = entries_value.as_array_mut() {
        let mut merged: Vec<Value> = Vec::with_capacity(arr.len().max(views.len()));
        let mut matched: std::collections::HashSet<i64> = std::collections::HashSet::new();
        for original in arr.iter() {
            let uid = value_uid(original);
            if uid.is_some_and(|u| removed.contains(&u)) {
                continue;
            }
            match uid.and_then(|uid| views.iter().find(|v| v.id == uid)) {
                Some(view) => {
                    merged.push(overlay_view(Some(original), view_to_value(view)));
                    matched.insert(view.id);
                }
                None => merged.push(original.clone()),
            }
        }
        for view in views {
            if removed.contains(&view.id) || matched.contains(&view.id) {
                continue;
            }
            merged.push(overlay_view(None, view_to_value(view)));
        }
        *arr = merged;
    } else {
        // 非对象/数组容器(异常形态):退化为仅保存视图,避免把标量写坏
        *entries_value = Value::Array(views.iter().map(view_to_value).collect());
    }
}

/// 条目容器内现有最大 uid:**计入未归一化条目**(空条目等),对象形态同时计入数字键。
/// 只按归一化条目取 max 会让新 uid 与「隐性」条目撞车(对象形态直接覆盖旧条目)。
pub fn max_entry_uid(entries_value: &Value) -> Option<i64> {
    let mut max: Option<i64> = None;
    let mut bump = |u: Option<i64>| {
        if let Some(u) = u {
            max = Some(max.map_or(u, |m| m.max(u)));
        }
    };
    match entries_value {
        Value::Object(map) => {
            for (k, v) in map {
                bump(k.parse::<i64>().ok());
                bump(value_uid(v));
            }
        }
        Value::Array(arr) => {
            for v in arr {
                bump(value_uid(v));
            }
        }
        _ => {}
    }
    max
}

/// 为客户端显式标记的新行分配 uid(**只看 `added` 集合,不靠「uid 是否已存在」推断**)。
///
/// 为什么需要显式信号:用户打开编辑器时本地新增行的 id 是草稿 max+1,窗口期内模型
/// 创建条目也从同一个 max 出发——两者撞号时,若服务端按「uid 已存在 = 更新」处理,
/// 就会把模型新条目覆盖掉。`added` 由前端用「当前草稿 id − 打开时基线 id」算出,
/// 服务端对其中每个 id **无条件**重分配(锁内当前 max+1),从根上消除这种误判。
pub fn assign_added_uids(
    entries_value: &Value,
    views: &mut [crate::models::types::WorldBookEntryView],
    added: &[i64],
) {
    if added.is_empty() {
        return;
    }
    let added: std::collections::HashSet<i64> = added.iter().copied().collect();
    let mut next = max_entry_uid(entries_value).unwrap_or(0);
    for v in views.iter_mut() {
        if added.contains(&v.id) {
            next += 1;
            v.id = next;
        }
    }
}

fn pick_name(data: &Value, original_name: &str) -> String {
    if let Some(n) = data.get("name").and_then(|n| n.as_str()) {
        if !n.is_empty() {
            return n.to_string();
        }
    }
    if let Some(cb) = data
        .get("character_book")
        .and_then(|cb| cb.get("name"))
        .and_then(|n| n.as_str())
    {
        if !cb.is_empty() {
            return cb.to_string();
        }
    }
    strip_image_ext(original_name)
}

/// keys 兼容 string 与 array 两种形态(字段名 keys / key)
fn read_keys(v: &Value) -> Vec<String> {
    for field in ["keys", "key"] {
        if let Some(k) = v.get(field) {
            if let Some(s) = k.as_str() {
                if !s.is_empty() {
                    return vec![s.to_string()];
                }
            }
            if let Some(arr) = k.as_array() {
                let mut out = Vec::new();
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if !s.is_empty() {
                            out.push(s.to_string());
                        }
                    }
                }
                return out;
            }
        }
    }
    Vec::new()
}

fn strip_image_ext(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with(".json") {
        name[..name.len() - 5].to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
#[path = "world_book_tests.rs"]
mod tests;
