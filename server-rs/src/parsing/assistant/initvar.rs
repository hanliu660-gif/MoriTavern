// [InitVar] 初始变量收集(L1 老层 · parsing/assistant):
// 世界书条目 comment 含 [InitVar]/[InitialVariables] 的初始变量收集与深度合并;
// 内容支持 _.set(...) 语句 / 完整 YAML 1.2(serde_yml:序列/行内数组/VWD 元组/merge key `<<:`/多行块标量)
// / JSON & JSON5 容错回退(兼容 MagVarUpdate 与 ST-Prompt-Template)。
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

use crate::parsing::world_book::WorldEntry;

use super::json5_repair::{parse_json_tolerant, strip_code_fence};
use super::patch::parse_set_statements;
use super::vars::AssistantVars;

// ===================== [InitVar] 初始变量 =====================

/// MVU 数组可扩展魔法标记(初始化清理阶段移除,不占 token)。
pub const MVU_EXTENSIBLE_SENTINEL: &str = "$__META_EXTENSIBLE__$";

fn initvar_tag_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"(?is)<\s*initvar\b[^>]*>([\s\S]*?)</\s*initvar\s*>")
            .expect("initvar 标签正则为常量,编译必然成功")
    })
}

/// [InitVar] 条目判定(大小写不敏感,兼容 [InitialVariables] 别名)。
/// 社区卡标签大小写随意(如碧蓝卡 `[initvar]变量初始化` 全小写),
/// init-vars 端点与引擎收集必须走同一谓词,否则前端与提示词两侧变量源分叉。
pub fn is_init_var_comment(comment: &str) -> bool {
    let upper = comment.to_uppercase();
    upper.contains("[INITVAR]") || upper.contains("[INITIALVARIABLES]")
}

/// 从任意文本(如开场白 message 0)中提取全部 `<initvar>...</initvar>` 块内容。
pub fn extract_initvar_blocks(text: &str) -> Vec<String> {
    initvar_tag_re()
        .captures_iter(text)
        .filter_map(|cap| cap.get(1).map(|m| strip_code_fence(m.as_str()).to_string()))
        .filter(|s| !s.is_empty())
        .collect()
}

/// 从世界书条目(角色卡内嵌 + 独立世界书)收集 [InitVar] 初始变量。
/// 与前端 initvar.ts 约定一致:只看 comment 含 [InitVar] 的条目(不要求 enabled),
/// 条目内容支持 _.set(...) 语句 / 真实 YAML / JSON & JSON5;
/// 同书多条目按顺序深度合并(对象深合并,数组整体替换),并清理声明期 `$meta` 标记。
pub fn collect_init_vars(entries: &[WorldEntry]) -> AssistantVars {
    let mut tree = json!({});
    for e in entries {
        if !is_init_var_comment(&e.comment) || e.content.trim().is_empty() {
            continue;
        }
        if let Some(p) = parse_init_var_content(&e.content) {
            merge_deep(&mut tree, &p);
        }
    }
    clean_mvu_metadata(&mut tree);
    AssistantVars { tree }
}

/// 按世界书名收集 `[InitVar]` 并追踪 `initialized_lorebooks`(对齐 MagVarUpdate `loadInitVarData`):
/// - 已出现在 `initialized_lorebooks` 中的世界书名会被跳过,避免重跑初始化重复覆写;
/// - 未初始化的世界书按顺序收集其 `[InitVar]` 条目深度合并后,以「已有顶层键胜出」合并进 `stat_data`,
///   并在 `initialized_lorebooks` 记录该书名(`[]`);
/// - 最终清理 `stat_data` 中的 `$meta` / `$arrayMeta` / `$__META_EXTENSIBLE__$` 声明期标记。
///
/// 返回本次是否至少初始化了一本新世界书。
pub fn collect_init_vars_for_lorebooks(
    stat_data: &mut Value,
    initialized_lorebooks: &mut Map<String, Value>,
    lorebooks: &[(&str, &[WorldEntry])],
) -> bool {
    if !stat_data.is_object() {
        *stat_data = json!({});
    }
    let mut updated = false;
    for (book_name, entries) in lorebooks {
        if initialized_lorebooks.contains_key(*book_name) {
            continue;
        }
        initialized_lorebooks.insert((*book_name).to_string(), Value::Array(Vec::new()));
        let mut merged = json!({});
        for e in *entries {
            if !is_init_var_comment(&e.comment) || e.content.trim().is_empty() {
                continue;
            }
            if let Some(parsed) = parse_init_var_content(&e.content) {
                merge_deep(&mut merged, &parsed);
            }
        }
        clean_mvu_metadata(&mut merged);
        *stat_data = merge_init_vars_existing_wins(stat_data, &merged);
        updated = true;
    }
    if updated {
        clean_mvu_metadata(stat_data);
    }
    updated
}

/// ST/MVU 顶层浅展开「已有值赢」合并:
/// 最终变量 = init 顶层键 + existing 顶层键(existing 已有键整块胜出,不回填旧键下的新子键)。
pub fn merge_init_vars_existing_wins(existing: &Value, init: &Value) -> Value {
    let mut out = Map::new();
    if let Some(init_map) = init.as_object() {
        for (k, v) in init_map {
            out.insert(k.clone(), v.clone());
        }
    }
    if let Some(existing_map) = existing.as_object() {
        for (k, v) in existing_map {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

/// 清理 MVU 声明期元数据(`$meta` / `$arrayMeta` / `$__META_EXTENSIBLE__$` 键与数组哨兵元素)。
pub fn clean_mvu_metadata(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.remove("$meta");
            map.remove("$arrayMeta");
            map.remove(MVU_EXTENSIBLE_SENTINEL);
            for val in map.values_mut() {
                clean_mvu_metadata(val);
            }
        }
        Value::Array(arr) => {
            arr.retain(|item| {
                if item.as_str() == Some(MVU_EXTENSIBLE_SENTINEL) {
                    return false;
                }
                if item
                    .as_object()
                    .map(|o| o.contains_key("$arrayMeta"))
                    .unwrap_or(false)
                {
                    return false;
                }
                true
            });
            for item in arr.iter_mut() {
                clean_mvu_metadata(item);
            }
        }
        _ => {}
    }
}

/// 剥离世界书 `[InitVar]` 条目外层可选的 Markdown 代码围栏与 `<initvar>...</initvar>` 标签。
fn preprocess_init_var_content(raw: &str) -> String {
    let mut text = strip_code_fence(raw.trim()).to_string();
    if let Some(cap) = initvar_tag_re().captures(&text) {
        if let Some(inner) = cap.get(1) {
            text = strip_code_fence(inner.as_str()).to_string();
        }
    }
    text.trim().to_string()
}

/// 解析单段 `[InitVar]` / `<initvar>` 文本为 JSON 对象:
///   1. 优先识别 `_.set` / `_.assign` / `_.insert` 命令序列;
///   2. 像 JSON / JSON5(`{`/`[`/`//`/`/*` 开头):优先 `parse_json_tolerant`,失败回退真实 YAML;
///   3. 其他文本:优先真实 YAML(`serde_yml`,支持序列/行内数组/VWD 元组/merge key `<<:`/块标量),
///      失败回退 `parse_json_tolerant`。
pub fn parse_init_var_content(raw: &str) -> Option<Value> {
    let content = preprocess_init_var_content(raw);
    if content.is_empty() {
        return None;
    }
    // 1. _.set / _.assign / _.insert 语句序列
    let ops = parse_set_statements(&content);
    if !ops.is_empty() {
        let mut vars = super::vars::AssistantVars::new();
        let _ = vars.apply_patches_lenient(&ops);
        return Some(vars.tree().clone());
    }
    let looks_json = content.starts_with('{')
        || content.starts_with('[')
        || content.starts_with("//")
        || content.starts_with("/*");
    if looks_json {
        if let Ok(v) = parse_json_tolerant(&content) {
            if v.is_object() {
                return Some(v);
            }
        }
        return parse_yaml_object(&content);
    }
    if let Some(y) = parse_yaml_object(&content) {
        return Some(y);
    }
    if let Ok(v) = parse_json_tolerant(&content) {
        if v.is_object() {
            return Some(v);
        }
    }
    None
}

/// 用 `serde_yml` 解析 YAML 映射为 `serde_json::Value::Object`:
/// - 先解析为 `serde_yml::Value` 并调用 `apply_merge()` 展开 `<<:` 合并键;
/// - 若原文含前导制表符缩进导致严格 YAML 解析失败,将行首 `\t` 转为两空格后重试一次;
/// - 仅接受顶层非空对象(避免把 JSON5 注释块或纯文本误判为合法 YAML)。
fn parse_yaml_object(content: &str) -> Option<Value> {
    let parsed = parse_yaml_value(content).or_else(|| {
        if content.contains('\t') {
            let detabbed = replace_leading_tabs(content);
            parse_yaml_value(&detabbed)
        } else {
            None
        }
    })?;
    let json = yaml_value_to_json(parsed);
    json.as_object()
        .map(|m| !m.is_empty())
        .unwrap_or(false)
        .then_some(json)
}

fn parse_yaml_value(input: &str) -> Option<serde_yml::Value> {
    let mut val = serde_yml::from_str::<serde_yml::Value>(input).ok()?;
    let _ = val.apply_merge();
    Some(val)
}

/// 仅替换每行前导 `\t` 为两空格(保留行内字符串内容中的 `\t`)。
fn replace_leading_tabs(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let mut chars = line.chars().peekable();
        while let Some(&c) = chars.peek() {
            if c == '\t' {
                out.push_str("  ");
                chars.next();
            } else if c == ' ' {
                out.push(' ');
                chars.next();
            } else {
                break;
            }
        }
        out.extend(chars);
    }
    out
}

/// 递归将 `serde_yml::Value` 转为 `serde_json::Value`(支持数字/布尔等非字符串映射键与 Tagged 值)。
fn yaml_value_to_json(v: serde_yml::Value) -> Value {
    match v {
        serde_yml::Value::Null => Value::Null,
        serde_yml::Value::Bool(b) => Value::Bool(b),
        serde_yml::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Number(i.into())
            } else if let Some(u) = n.as_u64() {
                Value::Number(u.into())
            } else if let Some(f) = n.as_f64() {
                serde_json::Number::from_f64(f)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            } else {
                Value::Null
            }
        }
        serde_yml::Value::String(s) => Value::String(s),
        serde_yml::Value::Sequence(seq) => {
            Value::Array(seq.into_iter().map(yaml_value_to_json).collect())
        }
        serde_yml::Value::Mapping(map) => {
            let mut obj = Map::new();
            let mut deferred_merges: Vec<Map<String, Value>> = Vec::new();
            for (k, val) in map {
                let key = yaml_key_to_string(k);
                let jv = yaml_value_to_json(val);
                if key == "<<" {
                    match jv {
                        Value::Object(m) => deferred_merges.push(m),
                        Value::Array(arr) => {
                            for item in arr {
                                if let Value::Object(m) = item {
                                    deferred_merges.push(m);
                                }
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                obj.insert(key, jv);
            }
            // 兜底:若 apply_merge 未展开某些 `<<:` 映射,按显式键优先补齐缺省键
            for merge_map in deferred_merges {
                for (mk, mv) in merge_map {
                    obj.entry(mk).or_insert(mv);
                }
            }
            Value::Object(obj)
        }
        serde_yml::Value::Tagged(tagged) => yaml_value_to_json(tagged.value),
    }
}

fn yaml_key_to_string(k: serde_yml::Value) -> String {
    match k {
        serde_yml::Value::String(s) => s,
        serde_yml::Value::Bool(b) => b.to_string(),
        serde_yml::Value::Number(n) => n.to_string(),
        serde_yml::Value::Null => "null".to_string(),
        serde_yml::Value::Tagged(t) => yaml_key_to_string(t.value),
        other => yaml_value_to_json(other).to_string(),
    }
}

/// 深度合并(对象递归,标量/数组覆盖)
pub fn merge_deep(target: &mut Value, patch: &Value) {
    if let (Value::Object(t), Value::Object(p)) = (target, patch) {
        for (k, v) in p {
            match t.get_mut(k) {
                Some(tv) if tv.is_object() && v.is_object() => merge_deep(tv, v),
                _ => {
                    t.insert(k.clone(), v.clone());
                }
            }
        }
    }
}
