// 世界书完整 ST 匹配引擎(C7):
//   1. JS 风格 /pattern/flags 拆分 + regex 线性引擎优先、fancy-regex 前瞻回退(带进程级缓存)
//   2. selective + selectiveLogic(0=AND_ANY / 1=NOT_ALL / 2=NOT_ANY / 3=AND_ALL)
//   3. match_whole_words(ASCII 词边界判定,不误伤中文等非 ASCII 字符)
//   4. 递归控制标记(exclude_recursion / prevent_recursion / delay_until_recursion)
//
// 从 parsing/world_book.rs 拆出以遵守 check-file-size 上限,同属 L1 解析层(零上层依赖)。
use crate::parsing::world_book::WorldEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// ST 世界书角色过滤器(`characterFilter` / `character_filter`):
/// - `is_exclude == false`(默认白名单):仅 names/tags 命中的角色可激活;
/// - `is_exclude == true`(黑名单):names/tags 命中的角色跳过该条目。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CharacterFilter {
    #[serde(default, alias = "isExclude", skip_serializing_if = "is_false")]
    pub is_exclude: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// ST 世界书扩展匹配、包含组与递归控制标记(扁平序列化到 WorldEntry)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorldStFlags {
    /// 是否启用主/副关键词选择性逻辑(false 时保持旧兼容:keys 与 keys_secondary 并列 OR)
    #[serde(default, skip_serializing_if = "is_false")]
    pub selective: bool,
    /// 副关键词逻辑:0=AND_ANY(默认), 1=NOT_ALL, 2=NOT_ANY, 3=AND_ALL
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub selective_logic: u8,
    /// 英文整词匹配(对 ASCII 字母/数字/下划线边界生效)
    #[serde(default, skip_serializing_if = "is_false")]
    pub match_whole_words: bool,
    /// 禁止被其他世界书条目输出递归触发
    #[serde(default, skip_serializing_if = "is_false")]
    pub exclude_recursion: bool,
    /// 本条目输出不参与触发后续递归条目
    #[serde(default, skip_serializing_if = "is_false")]
    pub prevent_recursion: bool,
    /// 仅在递归扫描阶段触发(第 0 轮历史消息扫描跳过)
    #[serde(default, skip_serializing_if = "is_false")]
    pub delay_until_recursion: bool,
    /// 包含组名(ST `group`,逗号分隔多组;空串不参与竞争)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// 组内优先(ST `groupOverride`:true 时同组按最高 order 胜出,不走加权随机)
    #[serde(default, skip_serializing_if = "is_false")]
    pub group_override: bool,
    /// 组内权重(ST `groupWeight`,默认 100,范围 1..=10000)
    #[serde(
        default = "default_group_weight",
        skip_serializing_if = "is_default_group_weight"
    )]
    pub group_weight: i64,
    /// 启用组内关键词命中评分(ST `useGroupScoring`)
    #[serde(default, skip_serializing_if = "is_false")]
    pub use_group_scoring: bool,
    /// 初始延迟(ST `delay`:会话消息数低于该值时不触发)
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub delay: i64,
    /// 忽略字符/token 预算上限(ST `ignoreBudget`)
    #[serde(default, skip_serializing_if = "is_false")]
    pub ignore_budget: bool,
    /// Outlet 桶名(ST `outletName`,仅 position == 7 时生效)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outlet_name: String,
    /// 额外扫描字段:用户设定描述(`matchPersonaDescription` / `match_persona_description`)
    #[serde(
        default,
        alias = "matchPersonaDescription",
        skip_serializing_if = "is_false"
    )]
    pub match_persona_description: bool,
    /// 额外扫描字段:角色卡描述(`matchCharacterDescription` / `match_character_description`)
    #[serde(
        default,
        alias = "matchCharacterDescription",
        skip_serializing_if = "is_false"
    )]
    pub match_character_description: bool,
    /// 额外扫描字段:角色性格(`matchCharacterPersonality` / `match_character_personality`)
    #[serde(
        default,
        alias = "matchCharacterPersonality",
        skip_serializing_if = "is_false"
    )]
    pub match_character_personality: bool,
    /// 额外扫描字段:角色深度提示/作者注(`matchCharacterDepthPrompt` / `match_character_depth_prompt`)
    #[serde(
        default,
        alias = "matchCharacterDepthPrompt",
        skip_serializing_if = "is_false"
    )]
    pub match_character_depth_prompt: bool,
    /// 额外扫描字段:场景设定(`matchScenario` / `match_scenario`)
    #[serde(default, alias = "matchScenario", skip_serializing_if = "is_false")]
    pub match_scenario: bool,
    /// 额外扫描字段:作者备注(`matchCreatorNotes` / `match_creator_notes`)
    #[serde(default, alias = "matchCreatorNotes", skip_serializing_if = "is_false")]
    pub match_creator_notes: bool,
    /// 角色过滤器(`characterFilter` / `character_filter`)
    #[serde(
        default,
        alias = "characterFilter",
        skip_serializing_if = "Option::is_none"
    )]
    pub character_filter: Option<CharacterFilter>,
    /// 生成类型触发过滤(`triggers`: normal / continue / swipe / regenerate / quiet;空列表表示全类型)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<String>,
}

impl Default for WorldStFlags {
    fn default() -> Self {
        Self {
            selective: false,
            selective_logic: 0,
            match_whole_words: false,
            exclude_recursion: false,
            prevent_recursion: false,
            delay_until_recursion: false,
            group: String::new(),
            group_override: false,
            group_weight: 100,
            use_group_scoring: false,
            delay: 0,
            ignore_budget: false,
            outlet_name: String::new(),
            match_persona_description: false,
            match_character_description: false,
            match_character_personality: false,
            match_character_depth_prompt: false,
            match_scenario: false,
            match_creator_notes: false,
            character_filter: None,
            triggers: Vec::new(),
        }
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}
fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}
fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}
fn default_group_weight() -> i64 {
    100
}
fn is_default_group_weight(v: &i64) -> bool {
    *v == 100
}

/// 从条目 JSON(顶层优先,extensions 兜底)提取 ST 扩展匹配与递归标记
pub(crate) fn read_st_flags(v: &Value) -> WorldStFlags {
    let ext = v.get("extensions");
    let read_bool = |keys: &[&str]| -> bool {
        for k in keys {
            if let Some(b) = v.get(*k).and_then(|x| x.as_bool()) {
                return b;
            }
        }
        if let Some(e) = ext {
            for k in keys {
                if let Some(b) = e.get(*k).and_then(|x| x.as_bool()) {
                    return b;
                }
            }
        }
        false
    };
    let selective = read_bool(&["selective"]);
    let selective_logic = v
        .get("selectiveLogic")
        .or_else(|| v.get("selective_logic"))
        .or_else(|| ext.and_then(|e| e.get("selectiveLogic")))
        .or_else(|| ext.and_then(|e| e.get("selective_logic")))
        .and_then(|x| x.as_u64())
        .map(|n| n.min(3) as u8)
        .unwrap_or(0);
    let read_str = |keys: &[&str]| -> String {
        for k in keys {
            if let Some(s) = v.get(*k).and_then(|x| x.as_str()) {
                return s.to_string();
            }
        }
        if let Some(e) = ext {
            for k in keys {
                if let Some(s) = e.get(*k).and_then(|x| x.as_str()) {
                    return s.to_string();
                }
            }
        }
        String::new()
    };
    let read_i64 = |keys: &[&str], default: i64| -> i64 {
        for k in keys {
            if let Some(n) = v.get(*k).and_then(|x| x.as_i64()) {
                return n;
            }
        }
        if let Some(e) = ext {
            for k in keys {
                if let Some(n) = e.get(*k).and_then(|x| x.as_i64()) {
                    return n;
                }
            }
        }
        default
    };
    let match_whole_words = read_bool(&["match_whole_words", "matchWholeWords"]);
    let exclude_recursion = read_bool(&["exclude_recursion", "excludeRecursion"]);
    let prevent_recursion = read_bool(&["prevent_recursion", "preventRecursion"]);
    let delay_until_recursion = read_bool(&["delay_until_recursion", "delayUntilRecursion"]);
    let group = read_str(&["group"]);
    let group_override = read_bool(&["groupOverride", "group_override"]);
    let group_weight = read_i64(&["groupWeight", "group_weight"], 100).clamp(1, 10000);
    let use_group_scoring = read_bool(&["useGroupScoring", "use_group_scoring"]);
    let delay = read_i64(&["delay"], 0).max(0);
    let ignore_budget = read_bool(&["ignoreBudget", "ignore_budget"]);
    let outlet_name = read_str(&["outletName", "outlet_name"]).trim().to_string();
    let match_persona_description =
        read_bool(&["match_persona_description", "matchPersonaDescription"]);
    let match_character_description =
        read_bool(&["match_character_description", "matchCharacterDescription"]);
    let match_character_personality =
        read_bool(&["match_character_personality", "matchCharacterPersonality"]);
    let match_character_depth_prompt =
        read_bool(&["match_character_depth_prompt", "matchCharacterDepthPrompt"]);
    let match_scenario = read_bool(&["match_scenario", "matchScenario"]);
    let match_creator_notes = read_bool(&["match_creator_notes", "matchCreatorNotes"]);
    let character_filter = read_character_filter(v, ext);
    let triggers = read_str_list(v, ext, &["triggers"]);
    WorldStFlags {
        selective,
        selective_logic,
        match_whole_words,
        exclude_recursion,
        prevent_recursion,
        delay_until_recursion,
        group,
        group_override,
        group_weight,
        use_group_scoring,
        delay,
        ignore_budget,
        outlet_name,
        match_persona_description,
        match_character_description,
        match_character_personality,
        match_character_depth_prompt,
        match_scenario,
        match_creator_notes,
        character_filter,
        triggers,
    }
}

fn read_str_list(v: &Value, ext: Option<&Value>, keys: &[&str]) -> Vec<String> {
    let raw = keys
        .iter()
        .find_map(|k| v.get(*k))
        .or_else(|| ext.and_then(|e| keys.iter().find_map(|k| e.get(*k))));
    let Some(arr) = raw.and_then(|x| x.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()))
        .map(str::to_string)
        .collect()
}

fn read_character_filter(v: &Value, ext: Option<&Value>) -> Option<CharacterFilter> {
    let raw = v
        .get("character_filter")
        .or_else(|| v.get("characterFilter"))
        .or_else(|| ext.and_then(|e| e.get("character_filter")))
        .or_else(|| ext.and_then(|e| e.get("characterFilter")))?;
    let obj = raw.as_object()?;
    let is_exclude = obj
        .get("is_exclude")
        .or_else(|| obj.get("isExclude"))
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    let read_arr = |k: &str| -> Vec<String> {
        obj.get(k)
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|item| item.as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let names = read_arr("names");
    let tags = read_arr("tags");
    if names.is_empty() && tags.is_empty() && !is_exclude {
        return None;
    }
    Some(CharacterFilter {
        is_exclude,
        names,
        tags,
    })
}

/// 编译后正则:标准线性 regex 优先,前瞻/反向引用等特性回退 fancy_regex
pub(crate) enum CompiledRegex {
    Standard(regex::Regex),
    Fancy(fancy_regex::Regex),
}

impl CompiledRegex {
    pub(crate) fn is_match(&self, text: &str) -> bool {
        match self {
            CompiledRegex::Standard(re) => re.is_match(text),
            CompiledRegex::Fancy(re) => re.is_match(text).unwrap_or(false),
        }
    }
}

const REGEX_CACHE_CAP: usize = 4096;
type CompiledRegexCache = Mutex<HashMap<(String, bool), Option<Arc<CompiledRegex>>>>;

fn compiled_regex_cache() -> &'static CompiledRegexCache {
    static CACHE: OnceLock<CompiledRegexCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 拆分 JS 正则字面量 `/pattern/flags`;非 `/.../` 形式返回 `(raw, None)`
pub(crate) fn parse_js_regex_literal(raw: &str) -> (&str, Option<&str>) {
    let t = raw.trim();
    if t.len() >= 2 && t.starts_with('/') {
        let bytes = t.as_bytes();
        let mut i = bytes.len() - 1;
        while i > 0 {
            if bytes[i] == b'/' {
                let slashes = bytes[..i].iter().rev().take_while(|&&b| b == b'\\').count();
                if slashes % 2 == 0 {
                    let flags = &t[i + 1..];
                    if flags
                        .bytes()
                        .all(|b| matches!(b, b'g' | b'i' | b'm' | b's' | b'u' | b'y' | b'd' | b'v'))
                    {
                        return (&t[1..i], Some(flags));
                    }
                    break;
                }
            }
            i -= 1;
        }
    }
    (t, None)
}

/// 编译并缓存正则(兼容 JS `/pattern/flags` 与 `(?=...)` 前瞻回退)
pub(crate) fn compile_world_regex_cached(
    raw_pattern: &str,
    case_sensitive: bool,
) -> Option<Arc<CompiledRegex>> {
    let key = (raw_pattern.to_string(), case_sensitive);
    let cache = compiled_regex_cache();
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let (pattern, js_flags) = parse_js_regex_literal(raw_pattern);
    if pattern.is_empty() {
        return None;
    }
    let (ci, multi_line, dot_nl) = match js_flags {
        Some(flags) => (
            flags.contains('i'),
            flags.contains('m'),
            flags.contains('s'),
        ),
        None => (!case_sensitive, false, false),
    };
    let compiled = regex::RegexBuilder::new(pattern)
        .case_insensitive(ci)
        .multi_line(multi_line)
        .dot_matches_new_line(dot_nl)
        .build()
        .ok()
        .map(CompiledRegex::Standard)
        .or_else(|| {
            // 回退 fancy-regex(支持 (?=...) / (?!...) / (?<=...) / 反向引用)
            let mut prefix = String::new();
            if ci {
                prefix.push('i');
            }
            if multi_line {
                prefix.push('m');
            }
            if dot_nl {
                prefix.push('s');
            }
            let pat = if prefix.is_empty() {
                pattern.to_string()
            } else {
                format!("(?{prefix}){pattern}")
            };
            fancy_regex::RegexBuilder::new(&pat)
                .backtrack_limit(100_000)
                .build()
                .ok()
                .map(CompiledRegex::Fancy)
        })
        .map(Arc::new);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= REGEX_CACHE_CAP {
            guard.clear();
        }
        guard.insert(key, compiled.clone());
    }
    compiled
}

fn is_ascii_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// 子串匹配(可选英文整词边界:仅当 needle 首/尾是 ASCII 词字符时约束对应边界)
fn contains_with_boundary(haystack: &str, needle: &str, whole_word: bool) -> bool {
    if !whole_word {
        return haystack.contains(needle);
    }
    if needle.is_empty() {
        return false;
    }
    let nb = needle.as_bytes();
    let check_left = is_ascii_word_byte(nb[0]);
    let check_right = is_ascii_word_byte(nb[nb.len() - 1]);
    if !check_left && !check_right {
        return haystack.contains(needle);
    }
    let hb = haystack.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let pos = start + rel;
        let end = pos + needle.len();
        let left_ok = !check_left || pos == 0 || !is_ascii_word_byte(hb[pos - 1]);
        let right_ok = !check_right || end >= hb.len() || !is_ascii_word_byte(hb[end]);
        if left_ok && right_ok {
            return true;
        }
        // 推进到下一个 UTF-8 字符边界
        let step = haystack[pos..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        start = pos + step;
    }
    false
}

/// 单个 key 在文本池中是否命中(支持独立 `/regex/flags` 字面量、use_regex、whole_word)
fn key_matches_pool(
    raw_key: &str,
    use_regex: bool,
    case_sensitive: bool,
    whole_word: bool,
    texts: &[String],
    lowered: Option<&[String]>,
) -> bool {
    let key = raw_key.trim();
    if key.is_empty() {
        return false;
    }
    // ST 语义:use_regex=true 或 key 本身是 /pattern/flags 字面量时走正则匹配
    let is_regex_lit = parse_js_regex_literal(key).1.is_some();
    if use_regex || is_regex_lit {
        return compile_world_regex_cached(key, case_sensitive)
            .is_some_and(|re| texts.iter().any(|t| re.is_match(t)));
    }
    if case_sensitive {
        texts
            .iter()
            .any(|t| contains_with_boundary(t, key, whole_word))
    } else {
        let lower_key = key.to_lowercase();
        match lowered {
            Some(pool) => pool
                .iter()
                .any(|t| contains_with_boundary(t, &lower_key, whole_word)),
            None => texts
                .iter()
                .any(|t| contains_with_boundary(&t.to_lowercase(), &lower_key, whole_word)),
        }
    }
}

/// 判断单个关键词字符串是否包含需要展开的酒馆宏(`{{...}}` / `<USER>` / `<BOT>`)
fn text_may_contain_macro(s: &str) -> bool {
    if s.contains("{{") {
        return true;
    }
    if s.contains('<') {
        let upper = s.to_ascii_uppercase();
        return upper.contains("<USER>") || upper.contains("<BOT>");
    }
    false
}

/// 判断条目的主/副关键词或独立 regex 是否包含酒馆宏
pub fn entry_keys_have_macros(e: &WorldEntry) -> bool {
    e.keys.iter().any(|k| text_may_contain_macro(k))
        || e.keys_secondary.iter().any(|k| text_may_contain_macro(k))
        || e.regex.as_deref().is_some_and(text_may_contain_macro)
}

/// 对世界书条目的 key / keysecondary / regex 执行只读宏替换(对齐 ST world-info.js:4914):
/// - 无宏条目零拷贝返回 `Cow::Borrowed(e)`
/// - 含宏条目展开 `{{user}}`/`{{char}}`/`{{getvar::...}}`/`{{getglobalvar::...}}` 等,
///   展开后变空的键自动剔除,展开后形成的 `/pattern/flags` 正则字面量可正常编译匹配。
pub fn expand_entry_keys_with_macros<'a>(
    e: &'a WorldEntry,
    macro_ctx: &mut crate::parsing::macros::MacroCtx<'_>,
) -> Cow<'a, WorldEntry> {
    if !entry_keys_have_macros(e) {
        return Cow::Borrowed(e);
    }
    let expand_list = |list: &[String], ctx: &mut crate::parsing::macros::MacroCtx<'_>| {
        list.iter()
            .filter_map(|k| {
                let expanded = if text_may_contain_macro(k) {
                    crate::parsing::macros::expand_macros_readonly(k, ctx)
                } else {
                    k.clone()
                };
                let trimmed = expanded.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            })
            .collect::<Vec<_>>()
    };
    let mut cloned = e.clone();
    cloned.keys = expand_list(&e.keys, macro_ctx);
    cloned.keys_secondary = expand_list(&e.keys_secondary, macro_ctx);
    if let Some(ref r) = e.regex {
        if text_may_contain_macro(r) {
            let expanded = crate::parsing::macros::expand_macros_readonly(r, macro_ctx);
            let trimmed = expanded.trim();
            cloned.regex = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
    }
    Cow::Owned(cloned)
}

/// 带宏替换的世界书匹配入口:先展开 key / keysecondary / regex 中的宏,再走完整 ST 匹配。
pub fn entry_matches_texts_with_macros(
    e: &WorldEntry,
    texts: &[String],
    lowered: Option<&[String]>,
    macro_ctx: &mut crate::parsing::macros::MacroCtx<'_>,
) -> bool {
    let resolved = expand_entry_keys_with_macros(e, macro_ctx);
    entry_matches_texts_st(&resolved, texts, lowered)
}

/// 完整 ST 语义条目匹配判定(替代旧简单子串/纯 regex 实现,完全兼容既有单测):
/// - `use_regex && e.regex.is_some()` 时独立 regex 字段优先
/// - `!e.st.selective`:保持旧口径(`keys` 与 `keys_secondary` 并列 OR)
/// - `e.st.selective && !keys_secondary.is_empty()`:
///   主关键词须至少命中一个,且副关键词满足 `selective_logic`:
///   0=AND_ANY, 1=NOT_ALL, 2=NOT_ANY, 3=AND_ALL
pub(crate) fn entry_matches_texts_st(
    e: &WorldEntry,
    texts: &[String],
    lowered: Option<&[String]>,
) -> bool {
    if texts.is_empty() {
        return false;
    }
    // 独立 regex 字段(兼容旧结构):use_regex=true 且 regex 非空时直接判定
    if e.use_regex {
        if let Some(r) = e.regex.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return compile_world_regex_cached(r, e.case_sensitive)
                .is_some_and(|re| texts.iter().any(|t| re.is_match(t)));
        }
    }
    // 若未传入预构建小写池且大小写不敏感的非正则匹配需要多 key 复用,局部构建一次
    let owned_lowered: Option<Vec<String>> =
        if lowered.is_none() && !e.use_regex && !e.case_sensitive {
            let has_plain = e
                .keys
                .iter()
                .chain(e.keys_secondary.iter())
                .any(|k| !k.trim().is_empty() && parse_js_regex_literal(k).1.is_none());
            has_plain.then(|| texts.iter().map(|t| t.to_lowercase()).collect())
        } else {
            None
        };
    let lower_ref = lowered.or(owned_lowered.as_deref());
    let match_one = |k: &str| {
        key_matches_pool(
            k,
            e.use_regex,
            e.case_sensitive,
            e.st.match_whole_words,
            texts,
            lower_ref,
        )
    };

    let primary_keys: Vec<&str> = e
        .keys
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let secondary_keys: Vec<&str> = e
        .keys_secondary
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();

    if !e.st.selective || secondary_keys.is_empty() {
        // 未开 selective:兼容旧语义(主词与副词并列 OR);开启但无副词:只看主词
        if !e.st.selective {
            return primary_keys
                .iter()
                .chain(secondary_keys.iter())
                .any(|k| match_one(k));
        }
        return primary_keys.iter().any(|k| match_one(k));
    }

    // selective=true 且存在副关键词:主关键词必须先命中
    if !primary_keys.iter().any(|k| match_one(k)) {
        return false;
    }
    match e.st.selective_logic {
        1 => !secondary_keys.iter().all(|k| match_one(k)), // NOT_ALL
        2 => !secondary_keys.iter().any(|k| match_one(k)), // NOT_ANY
        3 => secondary_keys.iter().all(|k| match_one(k)),  // AND_ALL
        _ => secondary_keys.iter().any(|k| match_one(k)),  // 0: AND_ANY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsing::world_book::collect_entries;
    use serde_json::json;

    #[test]
    fn fancy_regex_lookahead_and_js_flags_work() {
        // 实卡 WuWa 前瞻正则形态
        let raw = json!({
            "entries": [{
                "uid": 1,
                "comment": "拉海洛美食",
                "keys": ["/^(?=.*(?:星炬学院|拉海洛))(?=.*(?:美食|吃的)).*$/s"],
                "use_regex": true,
                "constant": false,
                "content": "美食设定"
            }]
        });
        let entries = collect_entries(&raw);
        assert_eq!(entries.len(), 1);
        assert!(entry_matches_texts_st(
            &entries[0],
            &["我们在星炬学院附近\n找点好吃的美食吧".to_string()],
            None
        ));
        assert!(!entry_matches_texts_st(
            &entries[0],
            &["今天去了星炬学院上课".to_string()],
            None
        ));
    }

    #[test]
    fn selective_logic_all_four_modes() {
        let make = |logic: u8| {
            let raw = json!({
                "entries": [{
                    "uid": 1,
                    "keys": ["学院"],
                    "secondary_keys": ["食堂", "夜晚"],
                    "selective": true,
                    "selectiveLogic": logic,
                    "constant": false,
                    "content": "设定"
                }]
            });
            collect_entries(&raw).into_iter().next().unwrap()
        };
        // 0: AND_ANY
        let and_any = make(0);
        assert!(!entry_matches_texts_st(&and_any, &["学院".into()], None));
        assert!(entry_matches_texts_st(&and_any, &["学院食堂".into()], None));
        // 1: NOT_ALL
        let not_all = make(1);
        assert!(entry_matches_texts_st(&not_all, &["学院食堂".into()], None));
        assert!(!entry_matches_texts_st(
            &not_all,
            &["夜晚的学院食堂".into()],
            None
        ));
        // 2: NOT_ANY
        let not_any = make(2);
        assert!(entry_matches_texts_st(&not_any, &["学院广场".into()], None));
        assert!(!entry_matches_texts_st(
            &not_any,
            &["学院食堂".into()],
            None
        ));
        // 3: AND_ALL
        let and_all = make(3);
        assert!(!entry_matches_texts_st(
            &and_all,
            &["学院食堂".into()],
            None
        ));
        assert!(entry_matches_texts_st(
            &and_all,
            &["夜晚的学院食堂".into()],
            None
        ));
    }

    #[test]
    fn match_whole_words_respects_ascii_boundaries_and_keeps_cjk() {
        let raw = json!({
            "entries": [{
                "uid": 1,
                "keys": ["cat", "星炬"],
                "match_whole_words": true,
                "constant": false,
                "content": "设定"
            }]
        });
        let e = collect_entries(&raw).into_iter().next().unwrap();
        assert!(!entry_matches_texts_st(&e, &["category".into()], None));
        assert!(entry_matches_texts_st(&e, &["a cat sat".into()], None));
        assert!(entry_matches_texts_st(&e, &["来到星炬学院".into()], None));
    }

    #[test]
    fn macro_keys_expand_user_char_vars_and_regex_literals() {
        let raw = json!({
            "entries": [
                {
                    "uid": 1,
                    "keys": ["{{user}}的护身符"],
                    "keysecondary": ["{{getvar::weapon}}"],
                    "selective": true,
                    "selectiveLogic": 0,
                    "constant": false,
                    "content": "命中1"
                },
                {
                    "uid": 2,
                    "keys": ["/{{char}}的(?:长剑|佩剑)/i"],
                    "constant": false,
                    "content": "命中2"
                },
                {
                    "uid": 3,
                    "keys": ["{{getglobalvar::secret_city}}"],
                    "constant": false,
                    "content": "命中3"
                },
                {
                    "uid": 4,
                    "keys": ["{{getvar::missing_var}}"],
                    "constant": false,
                    "content": "空展开不得误命中"
                }
            ]
        });
        let entries = collect_entries(&raw);
        let mut session_vars = HashMap::from([("weapon".to_string(), "霜刃".to_string())]);
        let mut scopes = crate::parsing::scopes::ScopeVars::default();
        scopes.with_scope(
            crate::parsing::scopes::Scope::Global,
            "",
            json!({ "secret_city": "银月城" }),
        );
        let mut mctx = crate::parsing::macros::MacroCtx {
            character_name: "爱丽丝",
            character_description: "",
            user_name: "旅人",
            user_description: "",
            personality: "",
            scenario: "",
            mes_example: "",
            user_input: "",
            history: &[],
            vars: &mut session_vars,
            assistant_vars: None,
            scopes: Some(&mut scopes),
            user_avatar_path: "",
            char_avatar_path: "",
            last_swipe_id: None,
            current_swipe_id: None,
        };
        assert!(entry_matches_texts_with_macros(
            &entries[0],
            &["旅人的护身符与霜刃发光了".into()],
            None,
            &mut mctx
        ));
        assert!(!entry_matches_texts_with_macros(
            &entries[0],
            &["旅人的护身符发光了".into()],
            None,
            &mut mctx
        ));
        assert!(entry_matches_texts_with_macros(
            &entries[1],
            &["她拔出爱丽丝的佩剑".into()],
            None,
            &mut mctx
        ));
        assert!(!entry_matches_texts_with_macros(
            &entries[1],
            &["她拔出别人的佩剑".into()],
            None,
            &mut mctx
        ));
        assert!(entry_matches_texts_with_macros(
            &entries[2],
            &["出发前往银月城".into()],
            None,
            &mut mctx
        ));
        assert!(!entry_matches_texts_with_macros(
            &entries[3],
            &["任意文本".into()],
            None,
            &mut mctx
        ));
    }
}
