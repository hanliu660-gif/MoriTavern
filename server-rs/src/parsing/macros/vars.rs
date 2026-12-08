// ST 变量宏族(18 个 local/global 宏 + 简写运算符 + add 三级降级)。
use std::collections::HashMap;

use serde_json::{json, Value};

use crate::parsing::scopes::Scope;

use super::MacroCtx;

/// 单次展开内临时状态(无 scopes 时的 global 变量兜底 + {{original}} 一次性消费标记 + 卡字段防自递归掩码)
#[derive(Default)]
pub(super) struct EvalState {
    pub fallback_globals: HashMap<String, String>,
    pub original_consumed: bool,
    pub active_fields: u16,
}

/// ST 共用 falsy 判定:空串、"false"、"0"、"off"、"no"(ASCII 大小写不敏感)均视为假。
pub(super) fn is_falsy(s: &str) -> bool {
    let t = s.trim();
    t.is_empty()
        || t.eq_ignore_ascii_case("false")
        || t == "0"
        || t.eq_ignore_ascii_case("off")
        || t.eq_ignore_ascii_case("no")
}

/// ST 数值解析:接受有限十进制数(trim 后),拒绝 NaN/Infinity/空串。
pub(super) fn parse_st_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let v = t.parse::<f64>().ok()?;
    if v.is_finite() {
        Some(v)
    } else {
        None
    }
}

/// ST 数字转字符串:整数值不带小数点(如 4.0 -> "4"),小数保持自然格式。
pub(super) fn format_st_number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v}");
        s
    }
}

/// 将 JSON Value 转为 ST 变量的字符串表示(不加引号,与 getvar/getglobalvar 一致)。
fn json_val_to_var_str(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                format_st_number(f)
            } else {
                n.to_string()
            }
        }
        Value::String(s) => s.clone(),
        Value::Array(_) | Value::Object(_) => v.to_string(),
    }
}

/// 是否为 JSON 字符串包装(兼容既有 scopes.getvar_display 行为,同时为 ST 变量宏提供原生值)
pub(super) fn get_local_raw(key: &str, ctx: &MacroCtx<'_>) -> Option<String> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    if let Some(sv) = ctx.scopes.as_deref() {
        // 优先查作用域树(message/chat_tree/character/preset/global),但保留 chat_flat 实时读
        if let Some(v) = sv.read_scope(Scope::Message, k) {
            // 若命中且非 chat_flat(实时 vars 可能刚更新),或 chat_tree 中有该路径
            if sv.chat_tree.get_value(k).is_some()
                || sv
                    .message_scope_id()
                    .and_then(|id| sv.scope_data(Scope::Message, id))
                    .and_then(|d| {
                        crate::parsing::assistant::path_get(
                            d,
                            &crate::parsing::assistant::split_path(k),
                        )
                    })
                    .is_some()
            {
                return Some(json_val_to_var_str(&v));
            }
        }
    }
    if let Some(av) = ctx.assistant_vars.as_deref() {
        if let Some(v) = av.get_value(k) {
            return Some(json_val_to_var_str(v));
        }
    }
    if let Some(v) = ctx.vars.get(k) {
        return Some(v.clone());
    }
    if let Some(sv) = ctx.scopes.as_deref() {
        for scope in [Scope::Character, Scope::Preset, Scope::Global] {
            if let Some(v) = sv.read_scope(scope, k) {
                return Some(json_val_to_var_str(&v));
            }
        }
    }
    None
}

/// 兼容既有的 getvar 显示(保留 scopes 合并视图优先级:
/// message → chat树 → chat扁平实时 vars(原样返回) → assistant_vars → character/preset/global)
pub(super) fn get_local_display(key: &str, ctx: &MacroCtx<'_>) -> String {
    let k = key.trim();
    if k.is_empty() {
        return String::new();
    }
    if let Some(sv) = ctx.scopes.as_deref() {
        if let Some(v) = sv.getvar_display_message_or_chat_tree(k) {
            return v;
        }
    }
    if let Some(v) = ctx.vars.get(k) {
        return v.clone();
    }
    if let Some(av) = ctx.assistant_vars.as_deref() {
        if let Some(v) = av.get_value(k) {
            return crate::parsing::assistant::value_to_display(v);
        }
    }
    if let Some(sv) = ctx.scopes.as_deref() {
        if let Some(v) = sv.getvar_display_lower_scopes(k) {
            return v;
        }
    }
    String::new()
}

pub(super) fn has_local(key: &str, ctx: &MacroCtx<'_>) -> bool {
    let k = key.trim();
    if k.is_empty() {
        return false;
    }
    if ctx.vars.contains_key(k) {
        return true;
    }
    if let Some(av) = ctx.assistant_vars.as_deref() {
        if av.get_value(k).is_some() {
            return true;
        }
    }
    if let Some(sv) = ctx.scopes.as_deref() {
        if sv.read_scope(Scope::Message, k).is_some() {
            return true;
        }
    }
    false
}

pub(super) fn set_local(key: &str, val: &str, ctx: &mut MacroCtx<'_>) {
    let k = key.trim();
    if k.is_empty() {
        return;
    }
    if let Some(av) = ctx.assistant_vars.as_deref_mut() {
        let in_tree = k == "stat_data" || k.starts_with("stat_data.") || av.get_value(k).is_some();
        if in_tree {
            av.set(k, crate::parsing::assistant::infer_value(val));
            if let Some(sv) = ctx.scopes.as_deref_mut() {
                sv.sync_chat_tree(av);
            }
            return;
        }
    }
    ctx.vars.insert(k.to_string(), val.to_string());
    if let Some(sv) = ctx.scopes.as_deref_mut() {
        sv.chat_flat.insert(k.to_string(), val.to_string());
    }
}

pub(super) fn delete_local(key: &str, ctx: &mut MacroCtx<'_>) {
    let k = key.trim();
    if k.is_empty() {
        return;
    }
    ctx.vars.remove(k);
    if let Some(av) = ctx.assistant_vars.as_deref_mut() {
        if av.remove(k) {
            if let Some(sv) = ctx.scopes.as_deref_mut() {
                sv.sync_chat_tree(av);
            }
        }
    }
    if let Some(sv) = ctx.scopes.as_deref_mut() {
        sv.chat_flat.remove(k);
    }
}

/// ST 三级降级 add(数组 push > 字符串拼接 > 数值相加),返回新值字符串。
pub(super) fn compute_st_add(cur: Option<&str>, delta: &str) -> String {
    // 级 1:当前值当 JSON 解析为数组 → push 加数(不做类型转换)
    if let Some(raw) = cur {
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            if let Ok(Value::Array(mut arr)) = serde_json::from_str::<Value>(trimmed) {
                arr.push(Value::String(delta.to_string()));
                return Value::Array(arr).to_string();
            }
        }
    }
    // 级 2 & 3:两边皆可转有限数(未定义/空串按 0 处理)→ 数字加;任一非数 → 字符串拼接
    let cur_num = match cur {
        None => Some(0.0),
        Some(s) if s.trim().is_empty() => Some(0.0),
        Some(s) => parse_st_number(s),
    };
    let delta_num = parse_st_number(delta);
    match (cur_num, delta_num) {
        (Some(a), Some(b)) => format_st_number(a + b),
        _ => format!("{}{}", cur.unwrap_or(""), delta),
    }
}

pub(super) fn add_local(key: &str, delta: &str, ctx: &mut MacroCtx<'_>) -> String {
    let k = key.trim();
    if k.is_empty() {
        return String::new();
    }
    // 树路径:数组 push > 数值加 > 字符串拼接(保留 assistant_vars JSON 类型)
    if let Some(av) = ctx.assistant_vars.as_deref_mut() {
        let in_tree = k == "stat_data" || k.starts_with("stat_data.") || av.get_value(k).is_some();
        if in_tree {
            let new_val = match av.get_value(k).cloned() {
                Some(Value::Array(mut arr)) => {
                    arr.push(Value::String(delta.to_string()));
                    Value::Array(arr)
                }
                cur_opt => {
                    let cur_num = match &cur_opt {
                        None | Some(Value::Null) => Some(0.0),
                        Some(v) => v.as_f64().or_else(|| v.as_str().and_then(parse_st_number)),
                    };
                    if let (Some(a), Some(b)) = (cur_num, parse_st_number(delta)) {
                        json!(a + b)
                    } else {
                        let base = cur_opt
                            .as_ref()
                            .map(json_val_to_var_str)
                            .unwrap_or_default();
                        json!(format!("{base}{delta}"))
                    }
                }
            };
            let ret = json_val_to_var_str(&new_val);
            av.set(k, new_val);
            if let Some(sv) = ctx.scopes.as_deref_mut() {
                sv.sync_chat_tree(av);
            }
            return ret;
        }
    }
    let cur = ctx.vars.get(k).cloned();
    let next = compute_st_add(cur.as_deref(), delta);
    ctx.vars.insert(k.to_string(), next.clone());
    if let Some(sv) = ctx.scopes.as_deref_mut() {
        sv.chat_flat.insert(k.to_string(), next.clone());
    }
    next
}

// ===================== Global 变量读写 =====================

pub(super) fn get_global_raw(key: &str, ctx: &MacroCtx<'_>, state: &EvalState) -> Option<String> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    if let Some(sv) = ctx.scopes.as_deref() {
        return sv
            .read_scope(Scope::Global, k)
            .map(|v| json_val_to_var_str(&v));
    }
    state.fallback_globals.get(k).cloned()
}

pub(super) fn has_global(key: &str, ctx: &MacroCtx<'_>, state: &EvalState) -> bool {
    get_global_raw(key, ctx, state).is_some()
}

pub(super) fn set_global(key: &str, val: &str, ctx: &mut MacroCtx<'_>, state: &mut EvalState) {
    let k = key.trim();
    if k.is_empty() {
        return;
    }
    if let Some(sv) = ctx.scopes.as_deref_mut() {
        // 纯数字或 JSON 保持干净存储;字符串存 Value::String
        let v = if let Some(n) = parse_st_number(val) {
            if n.fract() == 0.0 && n.abs() < 1e15 && !val.trim().contains('.') {
                json!(n as i64)
            } else {
                json!(n)
            }
        } else {
            Value::String(val.to_string())
        };
        sv.write(Scope::Global, k, v);
    } else {
        state
            .fallback_globals
            .insert(k.to_string(), val.to_string());
    }
}

pub(super) fn delete_global(key: &str, ctx: &mut MacroCtx<'_>, state: &mut EvalState) {
    let k = key.trim();
    if k.is_empty() {
        return;
    }
    if let Some(sv) = ctx.scopes.as_deref_mut() {
        sv.delete(Scope::Global, k);
    } else {
        state.fallback_globals.remove(k);
    }
}

pub(super) fn add_global(
    key: &str,
    delta: &str,
    ctx: &mut MacroCtx<'_>,
    state: &mut EvalState,
) -> String {
    let cur = get_global_raw(key, ctx, state);
    let next = compute_st_add(cur.as_deref(), delta);
    set_global(key, &next, ctx, state);
    next
}

// ===================== 索引读写(setvarkey / getvarkey) =====================

pub(super) fn get_var_key(raw: Option<String>, index: &str) -> String {
    let Some(s) = raw else {
        return String::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(s.trim()) else {
        return String::new();
    };
    let key = index.trim();
    let hit = match &val {
        Value::Object(map) => map.get(key),
        Value::Array(arr) => key.parse::<usize>().ok().and_then(|idx| arr.get(idx)),
        _ => None,
    };
    hit.map(json_val_to_var_str).unwrap_or_default()
}

pub(super) fn set_var_key(raw: Option<String>, index: &str, new_val: &str) -> String {
    let mut container = raw
        .and_then(|s| serde_json::from_str::<Value>(s.trim()).ok())
        .filter(|v| v.is_object() || v.is_array())
        .unwrap_or_else(|| json!({}));
    let key = index.trim();
    let parsed_val = serde_json::from_str::<Value>(new_val.trim())
        .unwrap_or_else(|_| Value::String(new_val.to_string()));
    match &mut container {
        Value::Object(map) => {
            map.insert(key.to_string(), parsed_val);
        }
        Value::Array(arr) => {
            if let Ok(idx) = key.parse::<usize>() {
                if idx < arr.len() {
                    arr[idx] = parsed_val;
                } else if idx == arr.len() {
                    arr.push(parsed_val);
                }
            }
        }
        _ => {}
    }
    container.to_string()
}

/// 解析变量简写表达式(`.name...` 或 `$name...`)
/// 返回 `Some((result, evaluated))` 表示被合法识别;`evaluated = false` 表示 readonly 下原样保留的写表达式;
/// `None` 表示非简写语法。
pub(super) fn eval_shorthand(
    inner: &str,
    base_offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &super::MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
) -> Option<(String, bool)> {
    let trimmed = inner.trim();
    let (is_global, after_sigil) = if let Some(r) = trimmed.strip_prefix('.') {
        (false, r)
    } else {
        (true, trimmed.strip_prefix('$')?)
    };

    // 提取变量名:字母/下划线/非 ASCII(支持中文变量名)开头,后续允许词字符/点,
    // 单个 '-' 仅当非 '--'/'-=' 运算符时允许(避免吞掉 .score-- / .score-=)
    let mut name_end = 0usize;
    for (idx, ch) in after_sigil.char_indices() {
        if idx > 0 && ch == '-' {
            let tail = &after_sigil[idx..];
            if tail.starts_with("--") || tail.starts_with("-=") {
                break;
            }
        }
        let valid = if idx == 0 {
            ch.is_alphabetic() || ch == '_'
        } else {
            ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.'
        };
        if valid {
            name_end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if name_end == 0 {
        return None;
    }
    let var_name = &after_sigil[..name_end];
    let rest = after_sigil[name_end..].trim();

    let read_opt = |c: &MacroCtx<'_>, st: &EvalState| -> Option<String> {
        if is_global {
            get_global_raw(var_name, c, st)
        } else {
            get_local_raw(var_name, c)
        }
    };

    // 纯读取:{{.name}} / {{$name}}
    if rest.is_empty() {
        return Some((read_opt(ctx, state).unwrap_or_default(), true));
    }

    // 后缀自增/自减:{{.name++}} / {{.name--}}
    if rest == "++" || rest == "--" {
        if readonly {
            return Some((format!("{{{{{trimmed}}}}}"), false));
        }
        let delta = if rest == "++" { "1" } else { "-1" };
        let next = if is_global {
            add_global(var_name, delta, ctx, state)
        } else {
            add_local(var_name, delta, ctx)
        };
        return Some((next, true));
    }

    // 匹配二元运算符(长前缀优先)
    let ops = [
        "||=", "??=", "+=", "-=", "==", "!=", ">=", "<=", "||", "??", ">", "<", "=",
    ];
    let mut matched_op: Option<(&str, &str)> = None;
    for op in ops {
        if let Some(rhs) = rest.strip_prefix(op) {
            matched_op = Some((op, rhs.trim()));
            break;
        }
    }
    let (op, rhs_raw) = matched_op?;

    let is_write_op = matches!(op, "=" | "+=" | "-=" | "||=" | "??=");
    if readonly && is_write_op {
        return Some((format!("{{{{{trimmed}}}}}"), false));
    }

    let eval_rhs = |c: &mut MacroCtx<'_>, st: &mut EvalState| -> String {
        super::eval::eval_slice(rhs_raw, base_offset, source_full, c, ext, st, readonly)
    };

    match op {
        "=" => {
            let val = eval_rhs(ctx, state);
            if is_global {
                set_global(var_name, &val, ctx, state);
            } else {
                set_local(var_name, &val, ctx);
            }
            Some((String::new(), true))
        }
        "+=" => {
            let val = eval_rhs(ctx, state);
            if is_global {
                add_global(var_name, &val, ctx, state);
            } else {
                add_local(var_name, &val, ctx);
            }
            Some((String::new(), true))
        }
        "-=" => {
            let val = eval_rhs(ctx, state);
            if let Some(n) = parse_st_number(&val) {
                let neg = format_st_number(-n);
                if is_global {
                    add_global(var_name, &neg, ctx, state);
                } else {
                    add_local(var_name, &neg, ctx);
                }
            }
            Some((String::new(), true))
        }
        "||" => {
            let cur = read_opt(ctx, state).unwrap_or_default();
            if is_falsy(&cur) {
                Some((eval_rhs(ctx, state), true))
            } else {
                Some((cur, true))
            }
        }
        "??" => {
            if let Some(cur) = read_opt(ctx, state) {
                Some((cur, true))
            } else {
                Some((eval_rhs(ctx, state), true))
            }
        }
        "||=" => {
            let cur = read_opt(ctx, state).unwrap_or_default();
            if is_falsy(&cur) {
                let val = eval_rhs(ctx, state);
                if is_global {
                    set_global(var_name, &val, ctx, state);
                } else {
                    set_local(var_name, &val, ctx);
                }
                Some((val, true))
            } else {
                Some((cur, true))
            }
        }
        "??=" => {
            if let Some(cur) = read_opt(ctx, state) {
                Some((cur, true))
            } else {
                let val = eval_rhs(ctx, state);
                if is_global {
                    set_global(var_name, &val, ctx, state);
                } else {
                    set_local(var_name, &val, ctx);
                }
                Some((val, true))
            }
        }
        "==" | "!=" => {
            let lhs = read_opt(ctx, state).unwrap_or_default();
            let rhs = strip_matching_quotes(&eval_rhs(ctx, state));
            let eq = lhs.trim() == rhs.trim();
            let res = if op == "==" { eq } else { !eq };
            Some((if res { "true" } else { "false" }.to_string(), true))
        }
        ">" | ">=" | "<" | "<=" => {
            let lhs = read_opt(ctx, state).unwrap_or_default();
            let rhs = strip_matching_quotes(&eval_rhs(ctx, state));
            let res = match (parse_st_number(&lhs), parse_st_number(&rhs)) {
                (Some(a), Some(b)) => match op {
                    ">" => a > b,
                    ">=" => a >= b,
                    "<" => a < b,
                    "<=" => a <= b,
                    _ => false,
                },
                _ => false,
            };
            Some((if res { "true" } else { "false" }.to_string(), true))
        }
        _ => None,
    }
}

pub(super) fn strip_matching_quotes(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}
