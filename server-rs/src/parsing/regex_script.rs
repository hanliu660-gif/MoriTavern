// 角色卡正则脚本(regex_scripts)解析与消息处理
// 兼容两种位置:
//   1. extensions.regex_scripts[] (V2 常见)
//   2. 顶层 regex_scripts[] (部分导出格式)
// 用途:AI 输出(或输入)中的占位符/变量标记按正则替换为 display HTML(如状态栏、提示词标记),
//       替换结果用于前端可选 HTML 渲染,不注入 LLM system。
use crate::parsing::macros::{expand_macros_readonly, expand_macros_readonly_for_regex, MacroCtx};
use crate::parsing::scopes::{Scope, ScopeVars};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// 规范化后的正则脚本
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RegexScript {
    pub id: String,
    /// 脚本名(如 "状态栏"、"去除变量更新")
    pub script_name: String,
    /// 查找模式(JS 风格,如 "/<StatusPlaceHolderImpl/>" 或 "pattern"/"gmi")
    pub find_regex: String,
    /// 替换字符串
    pub replace_string: String,
    /// markdownOnly=true 表示仅作用于用户可见消息(本客户端一律作用于消息渲染,不区分 role)
    pub markdown_only: bool,
    /// promptOnly=true 表示仅作用于发往 LLM 的提示词,不作用于前端显示渲染
    #[serde(default)]
    pub prompt_only: bool,
    /// ST 编辑消息时是否触发该脚本(`runOnEdit`,默认 false)
    #[serde(default, alias = "runOnEdit")]
    pub run_on_edit: bool,
    /// 是否启用
    pub enabled: bool,
    /// 酒馆楼层深度下限:仅对深度 >= min_depth 的消息生效(深度 0 = 最新一条)。
    /// 「删除远楼层开场标记」类脚本靠它避免误删当前开场(wuwa 卡主开场空白根因:
    /// 归一化丢弃该字段后,渲染层对所有楼层无差别删除占位符)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_depth: Option<u32>,
    /// 酒馆楼层深度上限:仅对深度 <= max_depth 的消息生效
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<u32>,
    /// ST 作用位点:1=用户输入, 2=AI输出, 3=斜杠命令, 5=世界书, 6=推理内容;空数组表示永不自动触发
    #[serde(default = "default_legacy_placement")]
    pub placement: Vec<u8>,
    /// ST 正则宏替换模式:0=不替换, 1=原文展开, 2=展开后正则转义
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub substitute_regex: u8,
    /// ST 捕获组/匹配文本在插值前剥除的子串列表
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trim_strings: Vec<String>,
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// 正则脚本去重（按 `(script_name.to_lowercase(), find_regex)` 保留首次出现；
/// 若先出现的是停用项而后出现的是启用项，则保留启用项避免停用旧副本吞掉生效规则）
pub fn deduplicate_regex_scripts(scripts: Vec<RegexScript>) -> Vec<RegexScript> {
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let mut out: Vec<RegexScript> = Vec::with_capacity(scripts.len());
    for s in scripts {
        let key = (s.script_name.trim().to_lowercase(), s.find_regex.clone());
        if let Some(&idx) = seen.get(&key) {
            if !out[idx].enabled && s.enabled {
                out[idx] = s;
            }
            continue;
        }
        seen.insert(key, out.len());
        out.push(s);
    }
    out
}

/// 从角色卡或预设 JSON 提取正则脚本（兼容 `extensions.regex_scripts`、`extensions.SPreset.RegexBinding.regexes`、
/// 顶层 `regex_scripts` 与 V3 `data.extensions.regex_scripts`，合并去重）
pub fn extract_regex_scripts(data_raw: &Value) -> Vec<RegexScript> {
    let spreset_binding = data_raw
        .get("extensions")
        .and_then(|e| e.get("SPreset"))
        .and_then(|sp| sp.get("RegexBinding"));
    let candidates = [
        data_raw
            .get("extensions")
            .and_then(|e| e.get("regex_scripts"))
            .and_then(|r| r.as_array()),
        spreset_binding
            .and_then(|rb| rb.get("regexes"))
            .and_then(|r| r.as_array()),
        spreset_binding
            .and_then(|rb| rb.get("regex_scripts"))
            .and_then(|r| r.as_array()),
        data_raw.get("regex_scripts").and_then(|r| r.as_array()),
        // V3 布局:data.extensions.regex_scripts
        data_raw
            .get("data")
            .and_then(|d| d.get("extensions"))
            .and_then(|e| e.get("regex_scripts"))
            .and_then(|r| r.as_array()),
    ];
    let mut out: Vec<RegexScript> = Vec::new();
    for arr in candidates.into_iter().flatten() {
        for v in arr {
            if let Some(s) = normalize_script(v) {
                out.push(s);
            }
        }
    }
    deduplicate_regex_scripts(out)
}

/// 多键名兼容取字符串:酒馆生态脚本键名有 camelCase(findRegex)与
/// snake_case(find_regex)两种写法,只认一种会导致脚本被静默丢弃(界面无 HTML 可渲染)
fn get_str<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v.get(*k).and_then(|x| x.as_str()))
}

fn get_bool(v: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_bool()))
}

fn parse_u32_val(val: &Value) -> Option<u32> {
    if let Some(n) = val.as_u64() {
        return u32::try_from(n).ok();
    }
    if let Some(s) = val.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            return t.parse::<u32>().ok();
        }
    }
    None
}

fn get_u32(v: &Value, keys: &[&str]) -> Option<u32> {
    keys.iter().find_map(|k| v.get(*k).and_then(parse_u32_val))
}

fn default_legacy_placement() -> Vec<u8> {
    vec![PLACEMENT_USER_INPUT, PLACEMENT_AI_OUTPUT]
}

/// 解析并执行 ST 历史老数据迁移(`regex.migration` + `regex.placement.constants`):
/// - 缺失 `placement` 键或 `null`(旧版 Kedai 无 placement 格式):回退默认 `[1, 2]`
/// - 显式空数组 `[]`:原样保留 `vec![]`(ST 契约:空数组 = 永不自动触发)
/// - 含历史 `0`(`MD_DISPLAY`):剔除 `0`,若变空则铺满全部有效值 `[1, 2, 3, 5, 6]`,并同时将 `markdown_only` 与 `prompt_only` 置 `true`
/// - 含历史空号 `4`(原 `sendAs`):若仅剩 `4` 则替换为 `[3]`(`SLASH_COMMAND`),否则剔除 `4`
fn parse_and_migrate_placement(
    v: &Value,
    markdown_only: &mut bool,
    prompt_only: &mut bool,
) -> Vec<u8> {
    let Some(arr) = v.get("placement").and_then(|x| x.as_array()) else {
        return default_legacy_placement();
    };
    let mut placement: Vec<u8> = arr
        .iter()
        .filter_map(|x| {
            x.as_u64()
                .or_else(|| x.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
                .and_then(|n| u8::try_from(n).ok())
        })
        .collect();

    if placement.contains(&PLACEMENT_MD_DISPLAY_LEGACY) {
        placement.retain(|&p| p != PLACEMENT_MD_DISPLAY_LEGACY);
        if placement.is_empty() {
            placement = ALL_VALID_PLACEMENTS.to_vec();
        }
        *markdown_only = true;
        *prompt_only = true;
    }

    if placement.contains(&PLACEMENT_SEND_AS_LEGACY) {
        if placement.iter().all(|&p| p == PLACEMENT_SEND_AS_LEGACY) {
            placement = vec![PLACEMENT_SLASH_COMMAND];
        } else {
            placement.retain(|&p| p != PLACEMENT_SEND_AS_LEGACY);
        }
    }

    placement
}

fn get_string_vec(v: &Value, keys: &[&str]) -> Vec<String> {
    for k in keys {
        if let Some(arr) = v.get(*k).and_then(|x| x.as_array()) {
            return arr
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    Vec::new()
}

/// 归一化单条外部正则脚本条目(键名 camelCase/snake_case 都收)。
///
/// **调用方不止角色卡**:全局正则库(IMPHUB ⑥,`services/regex_service.rs`)的落盘文件与
/// 导入入参也走这里——同一套键名映射只有这一处实现,库里的条目与卡里的条目口径不会分叉。
/// 取不到查找模式的条目返回 `None`(调用方负责跳过并计数,不得静默丢弃)。
pub fn normalize_script(v: &Value) -> Option<RegexScript> {
    let find_regex = get_str(v, &["findRegex", "find_regex"])
        .unwrap_or("")
        .trim()
        .to_string();
    if find_regex.is_empty() {
        // 有替换体但取不到查找模式 = 键名变体不识别,记录下来而不是静默丢弃
        if get_str(v, &["replaceString", "replace_string"]).is_some() {
            let keys: Vec<&str> = v
                .as_object()
                .map(|o| o.keys().map(|k| k.as_str()).collect())
                .unwrap_or_default();
            eprintln!("[regex_scripts] 丢弃脚本:取不到 findRegex/find_regex(实际键:{keys:?})");
        }
        return None;
    }
    // 启用态:本机形态写 `enabled`,酒馆形态写 `disabled`(取反)。**先认 enabled**——
    // 全局正则库的往返读写用的就是本机形态,若只认 disabled,库里停用的条目会在
    // 「读—归一—写回」后被静默复活(找不到 disabled 键 → 缺省 true)。
    let enabled = get_bool(v, &["enabled"])
        .or_else(|| get_bool(v, &["disabled"]).map(|d| !d))
        .unwrap_or(true);
    let mut markdown_only = get_bool(v, &["markdownOnly", "markdown_only"]).unwrap_or(false);
    let mut prompt_only = get_bool(v, &["promptOnly", "prompt_only"]).unwrap_or(false);
    let placement = parse_and_migrate_placement(v, &mut markdown_only, &mut prompt_only);
    Some(RegexScript {
        id: get_str(v, &["id"]).unwrap_or("").to_string(),
        script_name: get_str(v, &["scriptName", "script_name"])
            .unwrap_or("")
            .to_string(),
        find_regex,
        replace_string: get_str(v, &["replaceString", "replace_string"])
            .unwrap_or("")
            .to_string(),
        markdown_only,
        prompt_only,
        run_on_edit: get_bool(v, &["runOnEdit", "run_on_edit"]).unwrap_or(false),
        enabled,
        min_depth: get_u32(v, &["minDepth", "min_depth"]),
        max_depth: get_u32(v, &["maxDepth", "max_depth"]),
        placement,
        substitute_regex: get_u32(v, &["substituteRegex", "substitute_regex"])
            .map(|n| n.min(2) as u8)
            .unwrap_or(0),
        trim_strings: get_string_vec(v, &["trimStrings", "trim_strings"]),
    })
}

/// 将 JS 风格模式(可选 /pattern/flags 包裹)拆分为 (pattern, flags)
fn split_js_regex(find_regex: &str) -> (String, String) {
    let t = find_regex.trim();
    if t.len() >= 2 && t.starts_with('/') {
        // 找到最后一个未转义的 '/'
        let mut i = t.len() - 1;
        while i > 0 {
            let c = t.as_bytes()[i];
            if c == b'/' {
                let count = t.as_bytes()[..i]
                    .iter()
                    .rev()
                    .take_while(|&&b| b == b'\\')
                    .count();
                if count % 2 == 0 {
                    let pattern = t[1..i].to_string();
                    let flags = t[i + 1..].to_string();
                    return (pattern, flags);
                }
            }
            i -= 1;
        }
    }
    (t.to_string(), String::new())
}

/// 从 JS flags 生成 regex 编译配置(regex crate)
fn build_regex(pattern: &str, flags: &str) -> Result<regex::Regex, String> {
    let mut b = regex::RegexBuilder::new(pattern);
    for ch in flags.chars() {
        match ch {
            'i' => {
                b.case_insensitive(true);
            }
            'm' => {
                b.multi_line(true);
            }
            's' => {
                b.dot_matches_new_line(true);
            }
            _ => {}
        }
    }
    b.build().map_err(|e| e.to_string())
}

/// 对文本执行全部启用的显示层 AI 输出正则脚本替换(委托统一管线 `apply_regex_scripts_with_options`,
/// 与提示词管线共享同一引擎、零语义分叉;支持空替换删除与捕获组)。
pub fn apply_regex_scripts(text: &str, scripts: &[RegexScript]) -> String {
    apply_regex_scripts_with_options(
        text,
        scripts,
        RegexApplyOptions::for_markdown(PLACEMENT_AI_OUTPUT, None, None),
    )
}

/// 后端正则宏上下文(用于 `substitute_regex` = 1/2、`trim_strings` 与 `replace_string` 的全量只读宏展开)
#[derive(Debug, Clone, Copy, Default)]
pub struct RegexMacroCtx<'a> {
    pub user_name: &'a str,
    pub char_name: &'a str,
    /// 会话级扁平变量只读视图(供 `{{getvar::...}}` 等宏读取)
    pub session_vars: Option<&'a HashMap<String, String>>,
    /// 全局变量只读视图(供 `{{getglobalvar::...}}` 等宏读取)
    pub global_vars: Option<&'a HashMap<String, String>>,
    /// 完整 7 作用域变量只读视图(提供 global/character/preset/chat_tree/message 读取)
    pub scopes: Option<&'a ScopeVars>,
}

impl<'a> RegexMacroCtx<'a> {
    pub fn new(user_name: &'a str, char_name: &'a str) -> Self {
        Self {
            user_name,
            char_name,
            session_vars: None,
            global_vars: None,
            scopes: None,
        }
    }

    pub fn with_session_vars(mut self, session_vars: &'a HashMap<String, String>) -> Self {
        self.session_vars = Some(session_vars);
        self
    }

    pub fn with_global_vars(mut self, global_vars: &'a HashMap<String, String>) -> Self {
        self.global_vars = Some(global_vars);
        self
    }

    pub fn with_scopes(mut self, scopes: &'a ScopeVars) -> Self {
        self.scopes = Some(scopes);
        self
    }
}

/// ST 完整语义正则应用选项(对齐 ST `engine.js:getRegexedString`):
/// - 无损策略下 DB 始终保存原文,`!markdown_only && !prompt_only` 脚本在显示层(`is_markdown`)
///   与提示词装配层(`is_prompt`)以及直接执行层(`!is_markdown && !is_prompt`)均按需生效,
///   与 ST 最终呈现/发往 LLM 的文本 100% 对齐;
/// - `is_edit = true` 时对齐 ST `engine.js:356-359`:跳过 `!script.run_on_edit` 的脚本。
#[derive(Debug, Clone, Copy)]
pub struct RegexApplyOptions<'a> {
    pub placement: u8,
    pub is_markdown: bool,
    pub is_prompt: bool,
    pub is_edit: bool,
    pub depth: Option<u32>,
    pub macros: Option<RegexMacroCtx<'a>>,
}

impl Default for RegexApplyOptions<'_> {
    fn default() -> Self {
        Self {
            placement: PLACEMENT_AI_OUTPUT,
            is_markdown: false,
            is_prompt: true,
            is_edit: false,
            depth: Some(0),
            macros: None,
        }
    }
}

impl<'a> RegexApplyOptions<'a> {
    pub fn for_prompt(
        placement: u8,
        depth: Option<u32>,
        macros: Option<RegexMacroCtx<'a>>,
    ) -> Self {
        Self {
            placement,
            is_markdown: false,
            is_prompt: true,
            is_edit: false,
            depth,
            macros,
        }
    }

    pub fn for_markdown(
        placement: u8,
        depth: Option<u32>,
        macros: Option<RegexMacroCtx<'a>>,
    ) -> Self {
        Self {
            placement,
            is_markdown: true,
            is_prompt: false,
            is_edit: false,
            depth,
            macros,
        }
    }

    pub fn for_edit(
        placement: u8,
        is_markdown: bool,
        is_prompt: bool,
        depth: Option<u32>,
        macros: Option<RegexMacroCtx<'a>>,
    ) -> Self {
        Self {
            placement,
            is_markdown,
            is_prompt,
            is_edit: true,
            depth,
            macros,
        }
    }
}

/// ST 已弃用 `placement` 旧值:0=MD_DISPLAY(仅显示,迁移时剔除并置双 only 为真)
pub const PLACEMENT_MD_DISPLAY_LEGACY: u8 = 0;
/// ST `placement` 五个有效常量:1=用户输入, 2=AI 输出, 3=斜杠命令, 5=世界书, 6=推理内容
/// (注:4 为历史 sendAs 空号,枚举无定义,迁移时单独 [4] 转为 [3]、其余剔除)
pub const PLACEMENT_USER_INPUT: u8 = 1;
pub const PLACEMENT_AI_OUTPUT: u8 = 2;
pub const PLACEMENT_SLASH_COMMAND: u8 = 3;
pub const PLACEMENT_SEND_AS_LEGACY: u8 = 4;
pub const PLACEMENT_WORLD_INFO: u8 = 5;
pub const PLACEMENT_REASONING: u8 = 6;
/// ST 现行全部非 0 有效 `placement` 取值集合(供 `[0]` 迁移铺满全链路)
pub const ALL_VALID_PLACEMENTS: [u8; 5] = [
    PLACEMENT_USER_INPUT,
    PLACEMENT_AI_OUTPUT,
    PLACEMENT_SLASH_COMMAND,
    PLACEMENT_WORLD_INFO,
    PLACEMENT_REASONING,
];

enum PromptRegex {
    Standard(regex::Regex),
    Fancy(fancy_regex::Regex),
}

fn compile_prompt_regex(pattern: &str, flags: &str) -> Option<PromptRegex> {
    if let Ok(re) = build_regex(pattern, flags) {
        return Some(PromptRegex::Standard(re));
    }
    let mut prefix = String::new();
    for ch in flags.chars() {
        if matches!(ch, 'i' | 'm' | 's') && !prefix.contains(ch) {
            prefix.push(ch);
        }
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
        .map(PromptRegex::Fancy)
}

fn apply_trim_strings(
    mut val: String,
    trims: &[String],
    macros: Option<RegexMacroCtx<'_>>,
) -> String {
    for t in trims {
        let needle = substitute_regex_macros(t, 1, false, macros);
        if !needle.is_empty() {
            val = val.replace(&needle, "");
        }
    }
    val
}

fn replace_match_ci(s: &str) -> String {
    let (mut out, bytes, mut i) = (String::with_capacity(s.len()), s.as_bytes(), 0usize);
    while i < bytes.len() {
        // 按字节切片比对 ASCII 固定串,避免 i+9 落入多字节 UTF-8 字符内部触发 panic
        if i + 9 <= bytes.len() && bytes[i..i + 9].eq_ignore_ascii_case(b"{{match}}") {
            out.push_str("$0");
            i += 9;
        } else if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn expand_prompt_replace<'a>(
    replace_template: &str,
    full_match: &str,
    groups: &[Option<&'a str>],
    named: impl Fn(&str) -> Option<&'a str>,
    trims: &[String],
    macros: Option<RegexMacroCtx<'_>>,
) -> String {
    let src = replace_match_ci(replace_template);
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next.is_ascii_digit() {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if let Ok(idx) = src[start..end].parse::<usize>() {
                    let raw = if idx == 0 {
                        Some(full_match)
                    } else {
                        groups.get(idx).copied().flatten()
                    };
                    if let Some(v) = raw {
                        out.push_str(&apply_trim_strings(v.to_string(), trims, macros));
                    }
                    i = end;
                    continue;
                }
            } else if next == b'<' {
                if let Some(close_rel) = src[i + 2..].find('>') {
                    if let Some(v) = named(&src[i + 2..i + 2 + close_rel]) {
                        out.push_str(&apply_trim_strings(v.to_string(), trims, macros));
                    }
                    i = i + 2 + close_rel + 1;
                    continue;
                }
            }
        }
        let Some(ch) = src[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    // ST 契约:替换后置宏展开(仅实际命中时运行,零命中不改原串)
    substitute_regex_macros(&out, 1, false, macros)
}

fn substitute_regex_macros(
    text: &str,
    mode: u8,
    is_find_pattern: bool,
    macros: Option<RegexMacroCtx<'_>>,
) -> String {
    let Some(ctx) = macros else {
        return text.to_string();
    };
    if mode == 0 || (!text.contains("{{") && !text.contains("<USER>") && !text.contains("<BOT>")) {
        return text.to_string();
    }
    let mut vars_buf: HashMap<String, String> = ctx.session_vars.cloned().unwrap_or_default();
    let mut scopes_buf: Option<ScopeVars> = match (ctx.scopes, ctx.global_vars) {
        (Some(s), Some(g)) => {
            let mut cloned = s.clone();
            for (k, v) in g {
                cloned.write(Scope::Global, k, Value::String(v.clone()));
            }
            Some(cloned)
        }
        (Some(s), None) => Some(s.clone()),
        (None, Some(g)) => {
            let mut sv = ScopeVars::new();
            for (k, v) in g {
                sv.write(Scope::Global, k, Value::String(v.clone()));
            }
            Some(sv)
        }
        (None, None) => None,
    };
    let mut mctx = MacroCtx {
        character_name: ctx.char_name,
        character_description: "",
        user_name: ctx.user_name,
        user_description: "",
        personality: "",
        scenario: "",
        mes_example: "",
        user_input: "",
        history: &[],
        vars: &mut vars_buf,
        assistant_vars: None,
        scopes: scopes_buf.as_mut(),
        user_avatar_path: "",
        char_avatar_path: "",
        last_swipe_id: None,
        current_swipe_id: None,
    };
    if is_find_pattern {
        expand_macros_readonly_for_regex(text, &mut mctx, mode == 2)
    } else {
        expand_macros_readonly(text, &mut mctx)
    }
}

fn script_matches_options(s: &RegexScript, opts: RegexApplyOptions<'_>) -> bool {
    if !s.enabled {
        return false;
    }
    let scope_matches = (s.markdown_only && opts.is_markdown)
        || (s.prompt_only && opts.is_prompt)
        || (!s.markdown_only && !s.prompt_only);
    if !scope_matches {
        return false;
    }
    if opts.is_edit && !s.run_on_edit {
        return false;
    }
    s.placement.contains(&opts.placement)
}

/// 完整 ST 语义正则执行入口(支持 `is_markdown`/`is_prompt`/`is_edit`/`placement`/`depth`/全量宏上下文)。
pub fn apply_regex_scripts_with_options(
    text: &str,
    scripts: &[RegexScript],
    opts: RegexApplyOptions<'_>,
) -> String {
    apply_regex_scripts_with_options_and_depth(text, scripts, opts, |_, _| opts.depth)
}

/// 支持按单条正则动态计算有效深度的完整 ST 正则执行入口(供缓存护盾分桶稳定历史前缀)。
pub fn apply_regex_scripts_with_options_and_depth<F>(
    text: &str,
    scripts: &[RegexScript],
    opts: RegexApplyOptions<'_>,
    mut depth_for: F,
) -> String
where
    F: FnMut(Option<u32>, Option<u32>) -> Option<u32>,
{
    let mut out = text.to_string();
    for s in scripts {
        if !script_matches_options(s, opts) {
            continue;
        }
        if let Some(depth) = depth_for(s.min_depth, s.max_depth) {
            if let Some(min) = s.min_depth {
                if depth < min {
                    continue;
                }
            }
            if let Some(max) = s.max_depth {
                if depth > max {
                    continue;
                }
            }
        }
        let trimmed = s.find_regex.trim();
        let has_js_delims = trimmed.len() >= 2 && trimmed.starts_with('/');
        let (raw_pattern, flags) = split_js_regex(trimmed);
        let pattern = substitute_regex_macros(&raw_pattern, s.substitute_regex, true, opts.macros);
        if pattern.is_empty() {
            continue;
        }
        let global = !has_js_delims || flags.contains('g');
        let Some(re) = compile_prompt_regex(&pattern, &flags) else {
            continue;
        };
        out = match re {
            PromptRegex::Standard(re) => {
                let mut next = String::with_capacity(out.len());
                let mut last = 0usize;
                for cap in re.captures_iter(&out) {
                    let Some(m) = cap.get(0) else { continue };
                    next.push_str(&out[last..m.start()]);
                    let groups: Vec<Option<&str>> = (0..cap.len())
                        .map(|idx| cap.get(idx).map(|g| g.as_str()))
                        .collect();
                    let rep = expand_prompt_replace(
                        &s.replace_string,
                        m.as_str(),
                        &groups,
                        |name| cap.name(name).map(|g| g.as_str()),
                        &s.trim_strings,
                        opts.macros,
                    );
                    next.push_str(&rep);
                    last = m.end();
                    if !global {
                        break;
                    }
                }
                next.push_str(&out[last..]);
                next
            }
            PromptRegex::Fancy(re) => {
                let mut next = String::with_capacity(out.len());
                let mut last = 0usize;
                for cap_res in re.captures_iter(&out) {
                    let Ok(cap) = cap_res else { break };
                    let Some(m) = cap.get(0) else { continue };
                    next.push_str(&out[last..m.start()]);
                    let groups: Vec<Option<&str>> = (0..cap.len())
                        .map(|idx| cap.get(idx).map(|g| g.as_str()))
                        .collect();
                    let rep = expand_prompt_replace(
                        &s.replace_string,
                        m.as_str(),
                        &groups,
                        |name| cap.name(name).map(|g| g.as_str()),
                        &s.trim_strings,
                        opts.macros,
                    );
                    next.push_str(&rep);
                    last = m.end();
                    if !global {
                        break;
                    }
                }
                next.push_str(&out[last..]);
                next
            }
        };
    }
    out
}

/// 后端提示词侧完整 ST 正则管线(C8):
/// - 仅运行 `enabled && (prompt_only || !markdown_only)` 的规则(无损策略下 `!markdown_only && !prompt_only` 恒执行)
/// - 按 `placement`(1=user, 2=assistant, 3=slash, 5=world_info, 6=reasoning;空数组永不自动触发)与 `min_depth`/`max_depth`(0=最新消息)精准过滤
/// - 支持空替换删除、无限次匹配、捕获组(`$1`/`$0`/`$<name>`/`{{match}}`)、`trim_strings`、`substitute_regex` 与 `fancy-regex` 前瞻回退
pub fn apply_prompt_regex_scripts(
    text: &str,
    scripts: &[RegexScript],
    placement: u8,
    depth: u32,
    macros: Option<RegexMacroCtx<'_>>,
) -> String {
    apply_regex_scripts_with_options(
        text,
        scripts,
        RegexApplyOptions::for_prompt(placement, Some(depth), macros),
    )
}

/// 支持按单条正则动态计算有效深度（供缓存护盾分桶稳定历史前缀，防止 minDepth>=2 每轮改写中段楼层）。
pub fn apply_prompt_regex_scripts_with_depth<F>(
    text: &str,
    scripts: &[RegexScript],
    placement: u8,
    mut depth_for: F,
    macros: Option<RegexMacroCtx<'_>>,
) -> String
where
    F: FnMut(Option<u32>, Option<u32>) -> u32,
{
    apply_regex_scripts_with_options_and_depth(
        text,
        scripts,
        RegexApplyOptions::for_prompt(placement, None, macros),
        |min, max| Some(depth_for(min, max)),
    )
}

/// 对文本中内嵌推理/思考标签块(`<think>`/`<thinking>`/`<reasoning>`/`<thought>`)的内部正文
/// 应用 `PLACEMENT_REASONING` (6) 提示词正则,标签外正文保持原样;支持按单条正则动态计算深度。
pub fn apply_reasoning_regex_in_content_with_depth<F>(
    text: &str,
    scripts: &[RegexScript],
    mut depth_for: F,
    macros: Option<RegexMacroCtx<'_>>,
) -> String
where
    F: FnMut(Option<u32>, Option<u32>) -> u32,
{
    apply_reasoning_regex_in_content_with_options_and_depth(
        text,
        scripts,
        RegexApplyOptions::for_prompt(PLACEMENT_REASONING, None, macros),
        |min, max| Some(depth_for(min, max)),
    )
}

/// 支持 `RegexApplyOptions`(含 `is_edit` / `is_markdown` / `is_prompt`)的内嵌推理标签块正则管线。
pub fn apply_reasoning_regex_in_content_with_options_and_depth<F>(
    text: &str,
    scripts: &[RegexScript],
    mut opts: RegexApplyOptions<'_>,
    mut depth_for: F,
) -> String
where
    F: FnMut(Option<u32>, Option<u32>) -> Option<u32>,
{
    opts.placement = PLACEMENT_REASONING;
    let has_reasoning_rule = scripts.iter().any(|s| script_matches_options(s, opts));
    if !has_reasoning_rule || !text.contains('<') {
        return text.to_string();
    }
    static OPEN_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let open_re = OPEN_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)<\s*(think|thinking|reasoning|thought)\b[^>]*>")
            .expect("reasoning 开标签正则为常量,编译必然成功")
    });
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut changed = false;
    while let Some(cap) = open_re.captures(&text[cursor..]) {
        let Some(open_m) = cap.get(0) else { break };
        let Some(tag_m) = cap.get(1) else { break };
        let inner_start = cursor + open_m.end();
        let tag_lower = tag_m.as_str().to_ascii_lowercase();
        let close_pat = format!(r"(?i)</\s*{tag_lower}\s*>");
        let Ok(close_re) = regex::Regex::new(&close_pat) else {
            break;
        };
        let Some(close_m) = close_re.find(&text[inner_start..]) else {
            break;
        };
        let inner_end = inner_start + close_m.start();
        let close_end = inner_start + close_m.end();
        let inner = &text[inner_start..inner_end];
        let replaced =
            apply_regex_scripts_with_options_and_depth(inner, scripts, opts, &mut depth_for);
        out.push_str(&text[cursor..inner_start]);
        out.push_str(&replaced);
        out.push_str(&text[inner_end..close_end]);
        if replaced != inner {
            changed = true;
        }
        cursor = close_end;
    }
    if !changed {
        return text.to_string();
    }
    out.push_str(&text[cursor..]);
    out
}

/// 固定深度的推理标签块提示词正则入口(供测试与简单调用方使用)。
pub fn apply_reasoning_regex_in_content(
    text: &str,
    scripts: &[RegexScript],
    depth: u32,
    macros: Option<RegexMacroCtx<'_>>,
) -> String {
    apply_reasoning_regex_in_content_with_depth(text, scripts, |_, _| depth, macros)
}

/// 导出为 SillyTavern 原生 camelCase 正则脚本 JSON 对象。
pub fn to_st_regex_json(s: &RegexScript) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("id".into(), Value::String(s.id.clone()));
    m.insert("scriptName".into(), Value::String(s.script_name.clone()));
    m.insert("findRegex".into(), Value::String(s.find_regex.clone()));
    m.insert(
        "replaceString".into(),
        Value::String(s.replace_string.clone()),
    );
    m.insert(
        "trimStrings".into(),
        Value::Array(s.trim_strings.iter().cloned().map(Value::String).collect()),
    );
    m.insert(
        "placement".into(),
        Value::Array(s.placement.iter().map(|&p| Value::from(p)).collect()),
    );
    m.insert("disabled".into(), Value::Bool(!s.enabled));
    m.insert("markdownOnly".into(), Value::Bool(s.markdown_only));
    m.insert("promptOnly".into(), Value::Bool(s.prompt_only));
    m.insert("runOnEdit".into(), Value::Bool(s.run_on_edit));
    m.insert("substituteRegex".into(), Value::from(s.substitute_regex));
    if let Some(d) = s.min_depth {
        m.insert("minDepth".into(), Value::from(d));
    } else {
        m.insert("minDepth".into(), Value::Null);
    }
    if let Some(d) = s.max_depth {
        m.insert("maxDepth".into(), Value::from(d));
    } else {
        m.insert("maxDepth".into(), Value::Null);
    }
    Value::Object(m)
}

/// 批量导出为 ST 正则 JSON 数组。
pub fn export_st_regex_scripts(scripts: &[RegexScript]) -> Value {
    Value::Array(scripts.iter().map(to_st_regex_json).collect())
}

#[cfg(test)]
#[path = "regex_script_tests.rs"]
mod tests;
