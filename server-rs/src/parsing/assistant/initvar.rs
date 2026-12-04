// [InitVar] 初始变量收集(L1 老层 · parsing/assistant):
// 世界书条目 comment 含 [InitVar]/[InitialVariables] 的初始变量收集与深度合并;
// 内容支持 _.set(...) 语句 / 整体 JSON / YAML 风格缩进(兼容 ST-Prompt-Template)。
use serde_json::{json, Map, Value};

use crate::parsing::world_book::WorldEntry;

use super::json5_repair::{parse_json_tolerant, strip_code_fence};
use super::patch::{parse_set_statements, PatchOp};
use super::vars::{path_set, split_path, AssistantVars};

// ===================== [InitVar] 初始变量 =====================

/// MVU 数组可扩展魔法标记(初始化清理阶段移除,不占 token)。
pub const MVU_EXTENSIBLE_SENTINEL: &str = "$__META_EXTENSIBLE__$";

/// [InitVar] 条目判定(大小写不敏感,兼容 [InitialVariables] 别名)。
/// 社区卡标签大小写随意(如碧蓝卡 `[initvar]变量初始化` 全小写),
/// init-vars 端点与引擎收集必须走同一谓词,否则前端与提示词两侧变量源分叉。
pub fn is_init_var_comment(comment: &str) -> bool {
    let upper = comment.to_uppercase();
    upper.contains("[INITVAR]") || upper.contains("[INITIALVARIABLES]")
}

/// 从世界书条目(角色卡内嵌 + 独立世界书)收集 [InitVar] 初始变量。
/// 与前端 initvar.ts 约定一致:只看 comment 含 [InitVar] 的条目(不要求 enabled),
/// 条目内容支持 _.set(...) 语句 / 整体 JSON & JSON5 / YAML 风格缩进;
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

/// 清理 MVU 声明期元数据(`$meta` 对象键、`$arrayMeta` 数组元素与可扩展哨兵元素)。
pub fn clean_mvu_metadata(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.remove("$meta");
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

/// 剥离世界书 [InitVar] 条目外层可选的 `<initvar>\n...\n</initvar>` 与 Markdown 代码围栏。
fn preprocess_init_var_content(raw: &str) -> String {
    let mut text = raw.trim().to_string();
    if let Ok(re) =
        regex::Regex::new(r"(?is)^\s*<\s*initvar\b[^>]*>\r?\n([\s\S]*?)\r?\n</\s*initvar\s*>\s*$")
    {
        if let Some(cap) = re.captures(&text) {
            if let Some(inner) = cap.get(1) {
                text = inner.as_str().trim().to_string();
            }
        }
    }
    strip_code_fence(&text).to_string()
}

/// 链一(通用文本四段回退):
///   - 像 JSON(`{`/`[` 开头):先试 JSON / JSON5 修复,失败再试缩进 YAML
///   - 不像 JSON:先试 _.set 与缩进 YAML,失败再试 JSON / JSON5 修复
fn parse_init_var_content(raw: &str) -> Option<Value> {
    let content = preprocess_init_var_content(raw);
    if content.is_empty() {
        return None;
    }
    // 1. _.set(...) 语句序列
    let ops = parse_set_statements(&content);
    if !ops.is_empty() {
        let mut tree = json!({});
        for op in ops {
            if let PatchOp::Replace { path, value, .. } = op {
                path_set(&mut tree, &split_path(&path), value);
            }
        }
        return Some(tree);
    }
    let looks_json = content.starts_with('{') || content.starts_with('[');
    if looks_json {
        // 像 JSON:JSON / JSON5 修复优先,失败回落 YAML
        if let Ok(v) = parse_json_tolerant(&content) {
            if v.is_object() {
                return Some(v);
            }
        }
        let y = parse_indented_yaml(&content);
        return y
            .as_object()
            .map(|m| !m.is_empty())
            .unwrap_or(false)
            .then_some(y);
    }
    // 不像 JSON:YAML 优先,失败回落 JSON / JSON5 修复
    let y = parse_indented_yaml(&content);
    if y.as_object().map(|m| !m.is_empty()).unwrap_or(false) {
        return Some(y);
    }
    if let Ok(v) = parse_json_tolerant(&content) {
        if v.is_object() {
            return Some(v);
        }
    }
    None
}

/// 解析 YAML 风格缩进键值对(字符串/数字/布尔/null;忽略注释与列表)
fn parse_indented_yaml(content: &str) -> Value {
    let lines: Vec<(usize, String)> = content
        .split('\n')
        .map(|l| l.replace('\t', "  "))
        .map(|l| {
            let indent = l.chars().take_while(|c| *c == ' ').count();
            (indent, l.trim().to_string())
        })
        .filter(|(_, raw)| !raw.is_empty() && !raw.starts_with('#'))
        .collect();
    if lines.is_empty() {
        return json!({});
    }
    let mut idx = 0usize;
    let root_indent = lines[0].0;
    Value::Object(parse_yaml_block(&lines, &mut idx, root_indent))
}

/// 递归解析同一缩进层的键值对;更深缩进作为子对象递归
fn parse_yaml_block(
    lines: &[(usize, String)],
    idx: &mut usize,
    indent: usize,
) -> Map<String, Value> {
    let mut obj = Map::new();
    while *idx < lines.len() {
        let (ind, raw) = &lines[*idx];
        if *ind < indent {
            break; // 缩进变浅,返回上层
        }
        if *ind > indent {
            // 防御:深层行应由递归消费,跳过避免死循环
            *idx += 1;
            continue;
        }
        let Some(colon) = raw.find(':') else {
            *idx += 1;
            continue;
        };
        if colon == 0 {
            *idx += 1;
            continue;
        }
        let key = raw[..colon]
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        let value_raw = raw[colon + 1..].trim().to_string();
        *idx += 1;
        // YAML 块标量(`key: >-` / `key: |`):后续缩进更深的行都属于这个值。
        // 社区整页卡(露出日记-0615 等)的衣物/物品描述全是折叠标量;不认它会把
        // 描述行当新的键值对,key 变成 `>-`、描述被拆成半截键,变量树整层错乱。
        // 前端镜像实现:web/src/mvu/variables.ts(blockScalarKind/foldBlockScalar)。
        if let Some(folded) = block_scalar_marker(&value_raw) {
            let base_indent = *ind;
            let mut body: Vec<String> = Vec::new();
            while *idx < lines.len() && lines[*idx].0 > base_indent {
                body.push(lines[*idx].1.clone());
                *idx += 1;
            }
            obj.insert(key, Value::String(fold_block_scalar(&body, folded)));
            continue;
        }
        if value_raw.is_empty() {
            // 子节点:下一行缩进更深则递归
            if *idx < lines.len() && lines[*idx].0 > indent {
                let child_indent = lines[*idx].0;
                let child = parse_yaml_block(lines, idx, child_indent);
                obj.insert(key, Value::Object(child));
            } else {
                obj.insert(key, Value::Object(Map::new()));
            }
        } else {
            obj.insert(key, parse_yaml_scalar(&value_raw));
        }
    }
    obj
}

/// YAML 块标量标记(`>` 折叠 / `|` 字面,允许 `-`/`+` chomp 与缩进指示数字)。
/// 返回 `Some(true)` = 折叠型,`Some(false)` = 字面型,`None` = 普通标量。
fn block_scalar_marker(raw: &str) -> Option<bool> {
    let t = raw.trim();
    let mut chars = t.chars();
    let head = chars.next()?;
    if head != '>' && head != '|' {
        return None;
    }
    let rest = chars.as_str();
    if !rest
        .chars()
        .all(|c| c == '-' || c == '+' || c.is_ascii_digit())
    {
        return None;
    }
    Some(head == '>')
}

/// 组装块标量:`>` 折叠(相邻非空行以空格连接、空行变换行),`|` 字面保留换行;
/// 末尾 chomp 掉尾部空白(与 YAML clip chomping 一致,不保留末尾空行)。
fn fold_block_scalar(body: &[String], folded: bool) -> String {
    let joined = if folded {
        let mut out = String::new();
        for piece in body {
            if piece.is_empty() {
                out.push('\n');
            } else if out.is_empty() || out.ends_with('\n') {
                out.push_str(piece);
            } else {
                out.push(' ');
                out.push_str(piece);
            }
        }
        out
    } else {
        body.join("\n")
    };
    joined.trim_end().to_string()
}

fn parse_yaml_scalar(raw: &str) -> Value {
    let t = raw.trim();
    if (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')) {
        return Value::String(t[1..t.len() - 1].to_string());
    }
    // 空容器标量(与前端 variables.ts parseYamlScalar 对齐):
    // initvar 常见 `shipgirls: {}` 形态,解析成字符串会污染变量树
    if t == "{}" {
        return json!({});
    }
    if t == "[]" {
        return json!([]);
    }
    if t == "true" {
        return json!(true);
    }
    if t == "false" {
        return json!(false);
    }
    if t == "null" || t == "~" {
        return Value::Null;
    }
    if let Ok(n) = t.parse::<i64>() {
        return json!(n);
    }
    if let Ok(f) = t.parse::<f64>() {
        return json!(f);
    }
    Value::String(t.to_string())
}

/// 深度合并(对象递归,标量/数组覆盖)
fn merge_deep(target: &mut Value, patch: &Value) {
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
