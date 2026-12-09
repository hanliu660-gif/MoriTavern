// exec_ext.rs — EJS 执行扩展辅助(try/catch/finally、正则 String.replace、JSON.stringify 缩进)
// 独立成兄弟模块,保持 exec.rs 不超基线行数。
use std::rc::Rc;

use serde::Serialize;

use super::ast::{Expr, Stmt};
use super::env::{Env, Flow};
use super::eval::{eval_expr, strict_eq};
use super::exec::exec;
use super::value::{js_to_json, js_to_string, JsValue};

/// 资源预算耗尽错误不得被用户脚本的 try/catch 吞掉,防止死循环逃逸预算守卫
fn is_budget_error(msg: &str) -> bool {
    msg.contains("超出步数预算") || msg.contains("超出时间预算")
}

fn exec_scoped_stmts(env: &mut Env, stmts: &[Stmt]) -> Result<Flow, String> {
    let saved = env.scopes.len();
    env.push_scope();
    let mut res = Ok(Flow::Normal);
    for s in stmts {
        match exec(env, s) {
            Ok(Flow::Normal) => {}
            other => {
                res = other;
                break;
            }
        }
    }
    env.scopes.truncate(saved);
    res
}

/// 执行 try { ... } catch (e)? { ... } finally { ... }
pub(super) fn exec_try(
    env: &mut Env,
    body: &[Stmt],
    catch_param: Option<&str>,
    catch_body: Option<&[Stmt]>,
    finally_body: Option<&[Stmt]>,
) -> Result<Flow, String> {
    let mut outcome = exec_scoped_stmts(env, body);
    if let Err(ref msg) = outcome {
        if !is_budget_error(msg) {
            if let Some(cb) = catch_body {
                let err_msg = msg.clone();
                let saved = env.scopes.len();
                env.push_scope();
                if let Some(param) = catch_param {
                    env.declare(
                        param,
                        JsValue::Obj(vec![("message".into(), JsValue::Str(err_msg))]),
                    );
                }
                let mut catch_res = Ok(Flow::Normal);
                for s in cb {
                    match exec(env, s) {
                        Ok(Flow::Normal) => {}
                        other => {
                            catch_res = other;
                            break;
                        }
                    }
                }
                env.scopes.truncate(saved);
                outcome = catch_res;
            }
        }
    }
    if let Some(fb) = finally_body {
        match exec_scoped_stmts(env, fb) {
            Ok(Flow::Normal) => {}
            other => return other,
        }
    }
    outcome
}

/// 执行 switch (discriminant) { case expr: ... default: ... }（支持 JS fallthrough 与 break 消费）
pub(super) fn exec_switch(
    env: &mut Env,
    discriminant: &Expr,
    cases: &[(Option<Expr>, Vec<Stmt>)],
) -> Result<Flow, String> {
    let disc_val = eval_expr(env, discriminant)?;
    let mut matched_idx: Option<usize> = None;
    let mut default_idx: Option<usize> = None;
    for (i, (test, _)) in cases.iter().enumerate() {
        match test {
            Some(expr) => {
                let cv = eval_expr(env, expr)?;
                if strict_eq(&disc_val, &cv) {
                    matched_idx = Some(i);
                    break;
                }
            }
            None => {
                if default_idx.is_none() {
                    default_idx = Some(i);
                }
            }
        }
    }
    let Some(start) = matched_idx.or(default_idx) else {
        return Ok(Flow::Normal);
    };
    let saved = env.scopes.len();
    env.push_scope();
    let mut res = Ok(Flow::Normal);
    'outer: for (_, stmts) in &cases[start..] {
        for s in stmts {
            match exec(env, s) {
                Ok(Flow::Normal) => {}
                Ok(Flow::Break) => {
                    res = Ok(Flow::Normal);
                    break 'outer;
                }
                other => {
                    res = other;
                    break 'outer;
                }
            }
        }
    }
    env.scopes.truncate(saved);
    res
}

/// 展开 JS String.replace 替换串中的 `$$` / `$&` / `$1..$99`
fn expand_js_replacement_with<'a, F>(get_group: F, repl: &str) -> String
where
    F: Fn(usize) -> Option<&'a str>,
{
    let mut out = String::with_capacity(repl.len());
    let bytes = repl.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'$' => {
                    out.push('$');
                    i += 2;
                    continue;
                }
                b'&' => {
                    if let Some(m) = get_group(0) {
                        out.push_str(m);
                    }
                    i += 2;
                    continue;
                }
                b'0'..=b'9' => {
                    let mut j = i + 1;
                    while j < bytes.len() && bytes[j].is_ascii_digit() && j - (i + 1) < 2 {
                        j += 1;
                    }
                    if let Ok(idx) = repl[i + 1..j].parse::<usize>() {
                        if idx > 0 {
                            if let Some(m) = get_group(idx) {
                                out.push_str(m);
                            }
                            i = j;
                            continue;
                        }
                    }
                }
                _ => {}
            }
        }
        let ch = repl[i..].chars().next().expect("i 在界内");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// String.prototype.replace:首参为 Regex 时按 flags(g/i/m/s)编译替换(含 fancy-regex 环视回退),否则按字面量替换首次命中
pub(super) fn str_replace(
    recv: &str,
    needle: &JsValue,
    replacement: &str,
) -> Result<String, String> {
    if let JsValue::Regex(pattern, flags) = needle {
        let re = build_js_regex(pattern, flags)?;
        return Ok(re.replace_str(recv, replacement, flags.contains('g')));
    }
    let from = js_to_string(needle);
    Ok(recv.replacen(&from, replacement, 1))
}

/// JSON.stringify(val, replacer?, space?):支持第 3 参数缩进(数字或字符串,对齐 JS 语义)
pub(super) fn json_stringify(val: &JsValue, space: Option<&JsValue>) -> String {
    let json = js_to_json(val);
    let indent = match space {
        Some(JsValue::Num(n)) if n.is_finite() && *n >= 1.0 => {
            Some(" ".repeat((*n as usize).min(10)))
        }
        Some(JsValue::Str(s)) if !s.is_empty() => Some(s.chars().take(10).collect::<String>()),
        _ => None,
    };
    if let Some(ind) = indent {
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(ind.as_bytes());
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        if json.serialize(&mut ser).is_ok() {
            if let Ok(s) = String::from_utf8(buf) {
                return s;
            }
        }
    }
    serde_json::to_string(&json).unwrap_or_default()
}

/// getChatMessage(idx[, role]):按索引读取历史消息。
/// 先按全历史索引(负数从尾数)并校验可选 role;若指定 role 且该位角色不符
/// (如发送阶段末尾为当前 user 消息时调用 `getChatMessage(-1, 'assistant')`),
/// 回退为在匹配 role 的消息切片内按相同索引定位,兼容 ST-Prompt-Template 语义与既有负索引测试。
pub(super) fn get_chat_message(
    history: &[crate::models::types::MessageRecord],
    idx: isize,
    role: &str,
) -> String {
    if history.is_empty() {
        return String::new();
    }
    let resolve = |len: usize| -> Option<usize> {
        let index = if idx < 0 { len as isize + idx } else { idx };
        if index >= 0 && (index as usize) < len {
            Some(index as usize)
        } else {
            None
        }
    };
    if let Some(i) = resolve(history.len()) {
        let m = &history[i];
        if role.is_empty() || m.role.eq_ignore_ascii_case(role) {
            return m.content.clone();
        }
    }
    if !role.is_empty() {
        let filtered: Vec<&crate::models::types::MessageRecord> = history
            .iter()
            .filter(|m| m.role.eq_ignore_ascii_case(role))
            .collect();
        if let Some(i) = resolve(filtered.len()) {
            return filtered[i].content.clone();
        }
    }
    String::new()
}

/// 统一封装标准 `regex::Regex` 与环视/反向引用回退 `fancy_regex::Regex`
pub(super) enum CompiledJsRegex {
    Standard(regex::Regex),
    Fancy(fancy_regex::Regex),
}

impl CompiledJsRegex {
    pub(super) fn is_match(&self, input: &str) -> bool {
        match self {
            Self::Standard(re) => re.is_match(input),
            Self::Fancy(re) => re.is_match(input).unwrap_or(false),
        }
    }

    pub(super) fn captures_vec(&self, input: &str) -> Option<Vec<JsValue>> {
        match self {
            Self::Standard(re) => re.captures(input).map(|caps| {
                (0..caps.len())
                    .map(|i| {
                        caps.get(i)
                            .map(|m| JsValue::Str(m.as_str().to_string()))
                            .unwrap_or(JsValue::Undefined)
                    })
                    .collect()
            }),
            Self::Fancy(re) => re.captures(input).ok().flatten().map(|caps| {
                (0..caps.len())
                    .map(|i| {
                        caps.get(i)
                            .map(|m| JsValue::Str(m.as_str().to_string()))
                            .unwrap_or(JsValue::Undefined)
                    })
                    .collect()
            }),
        }
    }

    pub(super) fn find_all(&self, input: &str) -> Vec<JsValue> {
        match self {
            Self::Standard(re) => re
                .find_iter(input)
                .map(|m| JsValue::Str(m.as_str().to_string()))
                .collect(),
            Self::Fancy(re) => re
                .find_iter(input)
                .flatten()
                .map(|m| JsValue::Str(m.as_str().to_string()))
                .collect(),
        }
    }

    pub(super) fn split_vec(&self, input: &str) -> Vec<JsValue> {
        match self {
            Self::Standard(re) => re
                .split(input)
                .map(|s| JsValue::Str(s.to_string()))
                .collect(),
            Self::Fancy(re) => re
                .split(input)
                .flatten()
                .map(|s| JsValue::Str(s.to_string()))
                .collect(),
        }
    }

    pub(super) fn replace_str(&self, input: &str, replacement: &str, global: bool) -> String {
        let has_dollar = replacement.contains('$');
        match self {
            Self::Standard(re) => {
                if global {
                    if has_dollar {
                        re.replace_all(input, |caps: &regex::Captures<'_>| {
                            expand_js_replacement_with(
                                |i| caps.get(i).map(|m| m.as_str()),
                                replacement,
                            )
                        })
                        .into_owned()
                    } else {
                        re.replace_all(input, regex::NoExpand(replacement))
                            .into_owned()
                    }
                } else if has_dollar {
                    re.replace(input, |caps: &regex::Captures<'_>| {
                        expand_js_replacement_with(|i| caps.get(i).map(|m| m.as_str()), replacement)
                    })
                    .into_owned()
                } else {
                    re.replace(input, regex::NoExpand(replacement)).into_owned()
                }
            }
            Self::Fancy(re) => {
                if global {
                    if has_dollar {
                        re.replace_all(input, |caps: &fancy_regex::Captures<'_>| {
                            expand_js_replacement_with(
                                |i| caps.get(i).map(|m| m.as_str()),
                                replacement,
                            )
                        })
                        .into_owned()
                    } else {
                        re.replace_all(input, fancy_regex::NoExpand(replacement))
                            .into_owned()
                    }
                } else if has_dollar {
                    re.replace(input, |caps: &fancy_regex::Captures<'_>| {
                        expand_js_replacement_with(|i| caps.get(i).map(|m| m.as_str()), replacement)
                    })
                    .into_owned()
                } else {
                    re.replace(input, fancy_regex::NoExpand(replacement))
                        .into_owned()
                }
            }
        }
    }
}

/// 统一编译 JS Regex（支持 i/m/s 标志；自动处理 `\/`；`regex` 不支持环视/反向引用时自动回退 `fancy-regex`）
pub(super) fn build_js_regex(pattern: &str, flags: &str) -> Result<Rc<CompiledJsRegex>, String> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    const MAX_CACHE: usize = 256;
    thread_local! {
        static CACHE: RefCell<HashMap<(String, String), Rc<CompiledJsRegex>>> =
            RefCell::new(HashMap::new());
    }
    let key = (pattern.to_string(), flags.to_string());
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return Ok(hit);
    }
    let cleaned = pattern.replace("\\/", "/");
    let mut b = regex::RegexBuilder::new(&cleaned);
    let mut inline_flags = String::new();
    for ch in flags.chars() {
        match ch {
            'i' => {
                b.case_insensitive(true);
                inline_flags.push('i');
            }
            'm' => {
                b.multi_line(true);
                inline_flags.push('m');
            }
            's' => {
                b.dot_matches_new_line(true);
                inline_flags.push('s');
            }
            _ => {}
        }
    }
    let compiled = match b.build() {
        Ok(re) => Rc::new(CompiledJsRegex::Standard(re)),
        Err(std_err) => {
            let fancy_pat = if inline_flags.is_empty() {
                cleaned
            } else {
                format!("(?{inline_flags}){cleaned}")
            };
            let fre = fancy_regex::RegexBuilder::new(&fancy_pat)
                .backtrack_limit(100_000)
                .build()
                .map_err(|fe| format!("正则编译失败: {std_err}; fancy-regex: {fe}"))?;
            Rc::new(CompiledJsRegex::Fancy(fre))
        }
    };
    CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= MAX_CACHE {
            map.clear();
        }
        map.insert(key, Rc::clone(&compiled));
    });
    Ok(compiled)
}

pub(super) fn regex_test(recv: Option<&JsValue>, input: &str) -> Result<JsValue, String> {
    let Some(JsValue::Regex(pat, flags)) = recv else {
        return Ok(JsValue::Bool(false));
    };
    let re = build_js_regex(pat, flags)?;
    Ok(JsValue::Bool(re.is_match(input)))
}

pub(super) fn regex_exec(recv: Option<&JsValue>, input: &str) -> Result<JsValue, String> {
    let Some(JsValue::Regex(pat, flags)) = recv else {
        return Ok(JsValue::Null);
    };
    let re = build_js_regex(pat, flags)?;
    Ok(re
        .captures_vec(input)
        .map(JsValue::Arr)
        .unwrap_or(JsValue::Null))
}

pub(super) fn str_match(recv: &str, arg0: &JsValue) -> Result<JsValue, String> {
    let (pat, flags) = match arg0 {
        JsValue::Regex(p, f) => (p.as_str(), f.as_str()),
        JsValue::Str(s) => (s.as_str(), ""),
        _ => return Ok(JsValue::Null),
    };
    let re = build_js_regex(pat, flags)?;
    if flags.contains('g') {
        let hits = re.find_all(recv);
        if hits.is_empty() {
            Ok(JsValue::Null)
        } else {
            Ok(JsValue::Arr(hits))
        }
    } else {
        Ok(re
            .captures_vec(recv)
            .map(JsValue::Arr)
            .unwrap_or(JsValue::Null))
    }
}

pub(super) fn str_split(recv: &str, sep: &JsValue) -> Result<JsValue, String> {
    if let JsValue::Regex(pat, flags) = sep {
        let re = build_js_regex(pat, flags)?;
        return Ok(JsValue::Arr(re.split_vec(recv)));
    }
    let sep_s = js_to_string(sep);
    let parts: Vec<JsValue> = if sep_s.is_empty() {
        recv.chars().map(|c| JsValue::Str(c.to_string())).collect()
    } else {
        recv.split(&sep_s)
            .map(|s| JsValue::Str(s.to_string()))
            .collect()
    };
    Ok(JsValue::Arr(parts))
}

pub(super) fn str_replace_all(
    recv: &str,
    needle: &JsValue,
    replacement: &str,
) -> Result<String, String> {
    if let JsValue::Regex(pat, flags) = needle {
        let flags_g = if flags.contains('g') {
            flags.clone()
        } else {
            format!("{flags}g")
        };
        return str_replace(recv, &JsValue::Regex(pat.clone(), flags_g), replacement);
    }
    let from = js_to_string(needle);
    if from.is_empty() {
        return Ok(recv.to_string());
    }
    Ok(recv.replace(&from, replacement))
}

pub(super) fn str_from_char_code(args: &[JsValue]) -> JsValue {
    let mut out = String::new();
    for a in args {
        let n = super::value::js_to_num(a);
        if n.is_finite() {
            let code = (n as i64 as u32) & 0xFFFF;
            if let Some(ch) = char::from_u32(code) {
                out.push(ch);
            }
        }
    }
    JsValue::Str(out)
}

/// 从 `getvar(path, opts)` 第 2 参数提取 `{ defaults: ... }` 或裸默认值
pub(super) fn apply_getvar_default(val: JsValue, opt_arg: Option<&JsValue>) -> JsValue {
    if !matches!(val, JsValue::Undefined) {
        return val;
    }
    let Some(opt) = opt_arg else {
        return JsValue::Undefined;
    };
    match opt {
        JsValue::Obj(fields) => fields
            .iter()
            .find(|(k, _)| k == "defaults")
            .map(|(_, v)| v.clone())
            .unwrap_or(JsValue::Undefined),
        JsValue::Undefined => JsValue::Undefined,
        other => other.clone(),
    }
}

/// 兼容 ST-Prompt-Template `matchChatMessages(regexOrKeywords, roleOrOpts)`
pub(super) fn match_chat_messages(
    history: &[crate::models::types::MessageRecord],
    needle: &JsValue,
    opt_arg: Option<&JsValue>,
) -> Result<JsValue, String> {
    if history.is_empty() {
        return Ok(JsValue::Bool(false));
    }
    let mut role = String::new();
    let mut start_opt: Option<isize> = None;
    if let Some(opt) = opt_arg {
        match opt {
            JsValue::Obj(fields) => {
                for (k, v) in fields {
                    if k == "role" && !matches!(v, JsValue::Undefined | JsValue::Null) {
                        role = js_to_string(v);
                    } else if k == "start" {
                        let n = super::value::js_to_num(v);
                        if n.is_finite() {
                            start_opt = Some(n as isize);
                        }
                    }
                }
            }
            JsValue::Undefined | JsValue::Null => {}
            v => role = js_to_string(v),
        }
    }
    let filtered: Vec<&crate::models::types::MessageRecord> = history
        .iter()
        .filter(|m| role.is_empty() || m.role.eq_ignore_ascii_case(&role))
        .collect();
    let slice: &[&crate::models::types::MessageRecord] = if let Some(s) = start_opt {
        let len = filtered.len() as isize;
        let idx = if s < 0 { (len + s).max(0) } else { s.min(len) } as usize;
        &filtered[idx..]
    } else {
        &filtered[..]
    };
    let hit = match needle {
        JsValue::Regex(pat, flags) => {
            let re = build_js_regex(pat, flags)?;
            slice.iter().any(|m| re.is_match(&m.content))
        }
        JsValue::Arr(items) => {
            let kws: Vec<String> = items
                .iter()
                .map(|v| js_to_string(v).to_lowercase())
                .collect();
            slice.iter().any(|m| {
                let lower = m.content.to_lowercase();
                kws.iter().any(|k| !k.is_empty() && lower.contains(k))
            })
        }
        v => {
            let kw = js_to_string(v).to_lowercase();
            !kw.is_empty() && slice.iter().any(|m| m.content.to_lowercase().contains(&kw))
        }
    };
    Ok(JsValue::Bool(hit))
}

pub(super) fn arr_slice(items: &[JsValue], args: &[JsValue]) -> JsValue {
    let len = items.len() as isize;
    let norm = |i: isize| -> usize {
        let n = if i < 0 { len + i } else { i };
        n.clamp(0, len) as usize
    };
    let start = if args.is_empty() {
        0
    } else {
        norm(super::value::js_to_num(&args[0]) as isize)
    };
    let end = if args.len() > 1 && !matches!(args[1], JsValue::Undefined) {
        norm(super::value::js_to_num(&args[1]) as isize)
    } else {
        items.len()
    };
    if end <= start {
        JsValue::Arr(Vec::new())
    } else {
        JsValue::Arr(items[start..end].to_vec())
    }
}

fn merge_sort_with_cb(
    env: &mut Env,
    items: Vec<JsValue>,
    cb: &JsValue,
) -> Result<Vec<JsValue>, String> {
    let len = items.len();
    if len <= 1 {
        return Ok(items);
    }
    let mid = len / 2;
    let mut left_in = items;
    let right_in = left_in.split_off(mid);
    let left = merge_sort_with_cb(env, left_in, cb)?;
    let right = merge_sort_with_cb(env, right_in, cb)?;
    let mut out = Vec::with_capacity(len);
    let mut li = 0;
    let mut ri = 0;
    while li < left.len() && ri < right.len() {
        let ord = super::exec::call(env, cb, None, &[left[li].clone(), right[ri].clone()])?;
        if super::value::js_to_num(&ord) <= 0.0 {
            out.push(left[li].clone());
            li += 1;
        } else {
            out.push(right[ri].clone());
            ri += 1;
        }
    }
    out.extend_from_slice(&left[li..]);
    out.extend_from_slice(&right[ri..]);
    Ok(out)
}

pub(super) fn arr_sort(
    env: &mut Env,
    mut items: Vec<JsValue>,
    cmp: Option<&JsValue>,
) -> Result<JsValue, String> {
    if let Some(cb) = cmp.filter(|v| !matches!(v, JsValue::Undefined)) {
        // 稳定归并排序 O(N log N)，允许比较器调用用户 JsFn 闭包且传播错误
        items = merge_sort_with_cb(env, items, cb)?;
    } else {
        items.sort_by_key(js_to_string);
    }
    Ok(JsValue::Arr(items))
}

/// Lodash `_.get(obj, path, defaultValue?)`
pub(super) fn lodash_get(obj: &JsValue, path: &JsValue, default: Option<&JsValue>) -> JsValue {
    let segs: Vec<String> = match path {
        JsValue::Arr(arr) => arr.iter().map(js_to_string).collect(),
        _ => {
            let s = js_to_string(path);
            if s.is_empty() {
                Vec::new()
            } else {
                s.replace('[', ".")
                    .replace(']', "")
                    .split('.')
                    .map(|p| p.trim_matches(|c| c == '\'' || c == '"').to_string())
                    .filter(|p| !p.is_empty())
                    .collect()
            }
        }
    };
    let mut cur = obj;
    for seg in &segs {
        match cur {
            JsValue::Obj(fields) => {
                if let Some((_, v)) = fields.iter().find(|(k, _)| k == seg) {
                    cur = v;
                } else {
                    return default.cloned().unwrap_or(JsValue::Undefined);
                }
            }
            JsValue::Arr(items) => {
                if let Ok(idx) = seg.parse::<usize>() {
                    if let Some(v) = items.get(idx) {
                        cur = v;
                    } else {
                        return default.cloned().unwrap_or(JsValue::Undefined);
                    }
                } else {
                    return default.cloned().unwrap_or(JsValue::Undefined);
                }
            }
            _ => return default.cloned().unwrap_or(JsValue::Undefined),
        }
    }
    if matches!(cur, JsValue::Undefined) {
        default.cloned().unwrap_or(JsValue::Undefined)
    } else {
        cur.clone()
    }
}

pub(super) fn lodash_is_empty(v: &JsValue) -> bool {
    match v {
        JsValue::Undefined | JsValue::Null | JsValue::Bool(_) | JsValue::Num(_) => true,
        JsValue::Str(s) => s.is_empty(),
        JsValue::Arr(a) => a.is_empty(),
        JsValue::Obj(o) => o.is_empty(),
        _ => false,
    }
}

pub(super) fn call_ext_builtin(
    env: &mut Env,
    b: super::value::Builtin,
    recv: Option<&JsValue>,
    args: &mut [JsValue],
) -> Result<JsValue, String> {
    use super::value::{js_to_num, loose_eq, truthy, Builtin};
    let arg = |i: usize| args.get(i).cloned().unwrap_or(JsValue::Undefined);
    let arg_str = |i: usize| js_to_string(&arg(i));
    let recv_str = || recv.map(js_to_string).unwrap_or_default();
    let recv_arr = || match recv {
        Some(JsValue::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    match b {
        Builtin::RegexTest => regex_test(recv, &arg_str(0)),
        Builtin::RegexExec => regex_exec(recv, &arg_str(0)),
        Builtin::StrMatch => str_match(&recv_str(), &arg(0)),
        Builtin::StrTrimStart => Ok(JsValue::Str(recv_str().trim_start().to_string())),
        Builtin::StrReplaceAll => Ok(JsValue::Str(str_replace_all(
            &recv_str(),
            &arg(0),
            &arg_str(1),
        )?)),
        Builtin::StrFromCharCode => Ok(str_from_char_code(args)),
        Builtin::ArrSlice => Ok(arr_slice(&recv_arr(), args)),
        Builtin::ArrSort => arr_sort(env, recv_arr(), args.first()),
        Builtin::ArrSome => {
            let items = recv_arr();
            let cb = arg(0);
            for (i, item) in items.iter().enumerate() {
                let r = super::exec::call(
                    env,
                    &cb,
                    None,
                    &[
                        item.clone(),
                        JsValue::Num(i as f64),
                        JsValue::Arr(items.clone()),
                    ],
                )?;
                if truthy(&r) {
                    return Ok(JsValue::Bool(true));
                }
            }
            Ok(JsValue::Bool(false))
        }
        Builtin::ArrEvery => {
            let items = recv_arr();
            let cb = arg(0);
            for (i, item) in items.iter().enumerate() {
                let r = super::exec::call(
                    env,
                    &cb,
                    None,
                    &[
                        item.clone(),
                        JsValue::Num(i as f64),
                        JsValue::Arr(items.clone()),
                    ],
                )?;
                if !truthy(&r) {
                    return Ok(JsValue::Bool(false));
                }
            }
            Ok(JsValue::Bool(true))
        }
        Builtin::ArrConcat => {
            let mut out = recv_arr();
            for a in args {
                match a {
                    JsValue::Arr(xs) => out.extend(xs.clone()),
                    other => out.push(other.clone()),
                }
            }
            Ok(JsValue::Arr(out))
        }
        Builtin::ArrReduce => {
            let items = recv_arr();
            let cb = arg(0);
            let (mut acc, start_idx) = if args.len() > 1 {
                (arg(1), 0usize)
            } else if let Some(first) = items.first() {
                (first.clone(), 1usize)
            } else {
                return Ok(JsValue::Undefined);
            };
            for (i, item) in items.iter().enumerate().skip(start_idx) {
                acc = super::exec::call(
                    env,
                    &cb,
                    None,
                    &[acc, item.clone(), JsValue::Num(i as f64)],
                )?;
            }
            Ok(acc)
        }
        Builtin::ArrayIsArray => Ok(JsValue::Bool(matches!(arg(0), JsValue::Arr(_)))),
        Builtin::ArrayFrom => match arg(0) {
            JsValue::Arr(a) => Ok(JsValue::Arr(a)),
            JsValue::Set(s) => Ok(JsValue::Arr(s.borrow().clone())),
            JsValue::Map(m) => Ok(JsValue::Arr(
                m.borrow()
                    .iter()
                    .map(|(k, v)| JsValue::Arr(vec![k.clone(), v.clone()]))
                    .collect(),
            )),
            JsValue::Str(s) => Ok(JsValue::Arr(
                s.chars().map(|c| JsValue::Str(c.to_string())).collect(),
            )),
            _ => Ok(JsValue::Arr(Vec::new())),
        },
        Builtin::ErrorCtor => Ok(JsValue::Str(arg_str(0))),
        Builtin::LodashGet => Ok(lodash_get(&arg(0), &arg(1), args.get(2))),
        Builtin::LodashHas => Ok(JsValue::Bool(!matches!(
            lodash_get(&arg(0), &arg(1), None),
            JsValue::Undefined
        ))),
        Builtin::LodashIsEmpty => Ok(JsValue::Bool(lodash_is_empty(&arg(0)))),
        Builtin::LodashIsObject => Ok(JsValue::Bool(matches!(
            arg(0),
            JsValue::Obj(_) | JsValue::Arr(_) | JsValue::Fn(_)
        ))),
        Builtin::LodashIsPlainObject => Ok(JsValue::Bool(matches!(arg(0), JsValue::Obj(_)))),
        Builtin::LodashCloneDeep => Ok(arg(0)),
        Builtin::LodashUniq => match arg(0) {
            JsValue::Arr(items) => {
                let mut out: Vec<JsValue> = Vec::new();
                for x in items {
                    if !out.iter().any(|y| loose_eq(&x, y)) {
                        out.push(x);
                    }
                }
                Ok(JsValue::Arr(out))
            }
            _ => Ok(JsValue::Arr(Vec::new())),
        },
        Builtin::LodashClamp => {
            let n = js_to_num(&arg(0));
            let (lo, hi) = if args.len() >= 3 {
                (js_to_num(&arg(1)), js_to_num(&arg(2)))
            } else {
                (f64::NEG_INFINITY, js_to_num(&arg(1)))
            };
            Ok(JsValue::Num(n.clamp(lo, hi)))
        }
        Builtin::LodashIncludes => match arg(0) {
            JsValue::Arr(items) => {
                let target = arg(1);
                Ok(JsValue::Bool(items.iter().any(|x| loose_eq(x, &target))))
            }
            JsValue::Str(s) => Ok(JsValue::Bool(s.contains(&arg_str(1)))),
            JsValue::Obj(fields) => {
                let target = arg(1);
                Ok(JsValue::Bool(
                    fields.iter().any(|(_, v)| loose_eq(v, &target)),
                ))
            }
            _ => Ok(JsValue::Bool(false)),
        },
        other => super::builtins_ext::call_builtins_ext(env, other, recv, args),
    }
}
