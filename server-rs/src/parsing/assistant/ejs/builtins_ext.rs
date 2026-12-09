// builtins_ext.rs — EJS 扩展内建(Date/RegExp/Set/Map、Lodash 全集、injectPrompt、RFC 6902 jsonPatch、解构绑定)。
// 独立成兄弟模块,保持 env.rs 与 exec.rs 体积可控。
use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use serde_json::Value;

use super::super::{parse_patch_array, AssistantVars, InjectedPrompt};
use super::ast::VarPattern;
use super::env::{get_prop, Env};
use super::eval::eval_expr;
use super::exec::call;
use super::exec_ext::lodash_get;
use super::value::*;

/// 扩展全局构造器查找(Date / RegExp / Set / Map)
pub(super) fn lookup_ext_global(name: &str) -> Option<JsValue> {
    match name {
        "Date" => Some(JsValue::Builtin(Builtin::DateCtor)),
        "RegExp" => Some(JsValue::Builtin(Builtin::RegExpCtor)),
        "Set" => Some(JsValue::Builtin(Builtin::SetCtor)),
        "Map" => Some(JsValue::Builtin(Builtin::MapCtor)),
        _ => None,
    }
}

/// 完整 Lodash `_` / `lodash` 对象(原 10 项 + Phase 5 新增 13 项)
pub(super) fn lodash_object() -> JsValue {
    JsValue::Obj(vec![
        ("get".into(), JsValue::Builtin(Builtin::LodashGet)),
        ("set".into(), JsValue::Builtin(Builtin::LodashSet)),
        ("unset".into(), JsValue::Builtin(Builtin::LodashUnset)),
        ("has".into(), JsValue::Builtin(Builtin::LodashHas)),
        ("merge".into(), JsValue::Builtin(Builtin::LodashMerge)),
        ("assign".into(), JsValue::Builtin(Builtin::LodashAssign)),
        ("pick".into(), JsValue::Builtin(Builtin::LodashPick)),
        ("omit".into(), JsValue::Builtin(Builtin::LodashOmit)),
        ("map".into(), JsValue::Builtin(Builtin::LodashMap)),
        ("filter".into(), JsValue::Builtin(Builtin::LodashFilter)),
        ("find".into(), JsValue::Builtin(Builtin::LodashFind)),
        ("some".into(), JsValue::Builtin(Builtin::LodashSome)),
        ("every".into(), JsValue::Builtin(Builtin::LodashEvery)),
        ("sumBy".into(), JsValue::Builtin(Builtin::LodashSumBy)),
        ("isNil".into(), JsValue::Builtin(Builtin::LodashIsNil)),
        ("isEmpty".into(), JsValue::Builtin(Builtin::LodashIsEmpty)),
        ("isArray".into(), JsValue::Builtin(Builtin::ArrayIsArray)),
        ("isObject".into(), JsValue::Builtin(Builtin::LodashIsObject)),
        (
            "isPlainObject".into(),
            JsValue::Builtin(Builtin::LodashIsPlainObject),
        ),
        ("cloneDeep".into(), JsValue::Builtin(Builtin::LodashCloneDeep)),
        ("uniq".into(), JsValue::Builtin(Builtin::LodashUniq)),
        ("clamp".into(), JsValue::Builtin(Builtin::LodashClamp)),
        ("includes".into(), JsValue::Builtin(Builtin::LodashIncludes)),
    ])
}

/// 扩展实例属性/方法查找(Date / Set / Map / Date.now)
pub(super) fn get_ext_prop(recv: &JsValue, prop: &str) -> JsValue {
    match recv {
        JsValue::Builtin(Builtin::DateCtor) if prop == "now" => JsValue::Builtin(Builtin::DateNow),
        JsValue::Date(_) => match prop {
            "getTime" | "valueOf" => JsValue::Method(Builtin::DateGetTime, Box::new(recv.clone())),
            "toISOString" | "toString" => {
                JsValue::Method(Builtin::DateToIsoString, Box::new(recv.clone()))
            }
            "getFullYear" => JsValue::Method(Builtin::DateGetFullYear, Box::new(recv.clone())),
            "getMonth" => JsValue::Method(Builtin::DateGetMonth, Box::new(recv.clone())),
            "getDate" => JsValue::Method(Builtin::DateGetDate, Box::new(recv.clone())),
            "getDay" => JsValue::Method(Builtin::DateGetDay, Box::new(recv.clone())),
            "getHours" => JsValue::Method(Builtin::DateGetHours, Box::new(recv.clone())),
            "getMinutes" => JsValue::Method(Builtin::DateGetMinutes, Box::new(recv.clone())),
            "getSeconds" => JsValue::Method(Builtin::DateGetSeconds, Box::new(recv.clone())),
            "getMilliseconds" => {
                JsValue::Method(Builtin::DateGetMilliseconds, Box::new(recv.clone()))
            }
            _ => JsValue::Undefined,
        },
        JsValue::Set(s) => match prop {
            "size" => JsValue::Num(s.borrow().len() as f64),
            "add" => JsValue::Method(Builtin::SetAdd, Box::new(recv.clone())),
            "has" => JsValue::Method(Builtin::SetHas, Box::new(recv.clone())),
            "delete" => JsValue::Method(Builtin::SetDelete, Box::new(recv.clone())),
            "clear" => JsValue::Method(Builtin::SetClear, Box::new(recv.clone())),
            "values" | "keys" => JsValue::Method(Builtin::SetValues, Box::new(recv.clone())),
            "forEach" => JsValue::Method(Builtin::SetForEach, Box::new(recv.clone())),
            _ => JsValue::Undefined,
        },
        JsValue::Map(m) => match prop {
            "size" => JsValue::Num(m.borrow().len() as f64),
            "set" => JsValue::Method(Builtin::MapSet, Box::new(recv.clone())),
            "get" => JsValue::Method(Builtin::MapGet, Box::new(recv.clone())),
            "has" => JsValue::Method(Builtin::MapHas, Box::new(recv.clone())),
            "delete" => JsValue::Method(Builtin::MapDelete, Box::new(recv.clone())),
            "clear" => JsValue::Method(Builtin::MapClear, Box::new(recv.clone())),
            "keys" => JsValue::Method(Builtin::MapKeys, Box::new(recv.clone())),
            "values" => JsValue::Method(Builtin::MapValues, Box::new(recv.clone())),
            "entries" => JsValue::Method(Builtin::MapEntries, Box::new(recv.clone())),
            "forEach" => JsValue::Method(Builtin::MapForEach, Box::new(recv.clone())),
            _ => JsValue::Undefined,
        },
        _ => JsValue::Undefined,
    }
}

/// 绑定变量声明模式(标识符 / 对象解构 / 数组解构)
pub(super) fn bind_var_pattern(
    env: &mut Env,
    pat: &VarPattern,
    val: JsValue,
) -> Result<(), String> {
    match pat {
        VarPattern::Ident(name) => {
            env.declare(name, val);
            Ok(())
        }
        VarPattern::Object(fields) => {
            for (key, alias, default) in fields {
                let mut v = get_prop(&val, key);
                if matches!(v, JsValue::Undefined) {
                    if let Some(def_expr) = default {
                        v = eval_expr(env, def_expr)?;
                    }
                }
                env.declare(alias, v);
            }
            Ok(())
        }
        VarPattern::Array(items) => {
            let elems: Vec<JsValue> = match val {
                JsValue::Arr(a) => a,
                JsValue::Set(s) => s.borrow().clone(),
                JsValue::Str(s) => s.chars().map(|c| JsValue::Str(c.to_string())).collect(),
                _ => Vec::new(),
            };
            for (i, (name_opt, default)) in items.iter().enumerate() {
                let Some(name) = name_opt else { continue };
                let mut v = elems.get(i).cloned().unwrap_or(JsValue::Undefined);
                if matches!(v, JsValue::Undefined) {
                    if let Some(def_expr) = default {
                        v = eval_expr(env, def_expr)?;
                    }
                }
                env.declare(name, v);
            }
            Ok(())
        }
    }
}

fn same_value_zero(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Num(x), JsValue::Num(y)) => (x.is_nan() && y.is_nan()) || x == y,
        (JsValue::Str(x), JsValue::Str(y)) => x == y,
        (JsValue::Bool(x), JsValue::Bool(y)) => x == y,
        (JsValue::Null, JsValue::Null) | (JsValue::Undefined, JsValue::Undefined) => true,
        (JsValue::Date(x), JsValue::Date(y)) => x == y,
        _ => super::eval::strict_eq(a, b),
    }
}

/// 解析位置值，对齐 ST `extension_prompt_types`:
/// NONE = -1, IN_PROMPT(after) = 0, IN_CHAT(at_depth) = 1, BEFORE_PROMPT(before) = 2
fn parse_position_val(v: &JsValue) -> Option<i64> {
    match v {
        JsValue::Num(n) if n.is_finite() => Some(*n as i64),
        JsValue::Str(s) => {
            let t = s.trim().to_ascii_lowercase();
            if let Ok(n) = t.parse::<i64>() {
                return Some(n);
            }
            match t.as_str() {
                "none" => Some(-1),
                "in_prompt" | "after" | "after_chat" | "after_prompt" => Some(0),
                "in_chat" | "chat" | "at_depth" => Some(1),
                "before" | "before_chat" | "before_prompt" => Some(2),
                _ => None,
            }
        }
        _ => None,
    }
}

fn parse_role_val(v: &JsValue) -> Option<String> {
    match v {
        JsValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
            "system" | "0" => Some("system".to_string()),
            "user" | "1" => Some("user".to_string()),
            "assistant" | "2" => Some("assistant".to_string()),
            _ => None,
        },
        JsValue::Num(n) if n.is_finite() => match *n as i64 {
            0 => Some("system".to_string()),
            1 => Some("user".to_string()),
            2 => Some("assistant".to_string()),
            _ => None,
        },
        _ => None,
    }
}

struct InjectDraft {
    key: String,
    prompt: String,
    order: i64,
    position: Option<i64>,
    sticky: bool,
    uid: String,
    depth: Option<i64>,
    role: Option<String>,
}

impl InjectDraft {
    fn apply_fields(&mut self, fields: &[(String, JsValue)]) {
        for (k, v) in fields {
            if matches!(v, JsValue::Undefined | JsValue::Null) {
                continue;
            }
            match k.as_str() {
                "key" | "id" if self.key.is_empty() => self.key = js_to_string(v),
                "prompt" | "content" if self.prompt.is_empty() => self.prompt = js_to_string(v),
                "order" => {
                    let n = js_to_num(v);
                    if n.is_finite() {
                        self.order = n as i64;
                    }
                }
                "position" => {
                    if let Some(p) = parse_position_val(v) {
                        self.position = Some(p);
                    }
                }
                "depth" => {
                    let n = js_to_num(v);
                    if n.is_finite() {
                        self.depth = Some(n as i64);
                    }
                }
                "role" => {
                    if let Some(r) = parse_role_val(v) {
                        self.role = Some(r);
                    }
                }
                "sticky" => self.sticky = truthy(v),
                "uid" => self.uid = js_to_string(v),
                _ => {}
            }
        }
    }
}

/// `injectPrompt` 完整实现:
/// 支持:
/// 1) `injectPrompt(key, prompt, { position, depth, role, order, sticky, uid })`
/// 2) `injectPrompt({ id/key, content/prompt, position, depth, role, order, sticky, uid })`
/// 3) 兼容旧位置参数 `injectPrompt(key, prompt, order?, sticky?, uid?, opts?)`
pub(super) fn handle_inject_prompt(env: &mut Env, args: &[JsValue]) -> Result<JsValue, String> {
    let opt_str = |i: usize| match args.get(i) {
        Some(v) if !matches!(v, JsValue::Undefined | JsValue::Null) => js_to_string(v),
        _ => String::new(),
    };
    let mut d = InjectDraft {
        key: String::new(),
        prompt: String::new(),
        order: 100,
        position: None,
        sticky: false,
        uid: String::new(),
        depth: None,
        role: None,
    };
    if let Some(JsValue::Obj(fields)) = args.first() {
        d.apply_fields(fields);
    } else {
        d.key = opt_str(0);
        d.prompt = opt_str(1);
        if let Some(JsValue::Obj(fields)) = args.get(2) {
            d.apply_fields(fields);
        } else {
            if let Some(JsValue::Num(n)) = args.get(2) {
                d.order = *n as i64;
            }
            if let Some(JsValue::Bool(b)) = args.get(3) {
                d.sticky = *b;
            }
            d.uid = opt_str(4);
            if let Some(JsValue::Obj(fields)) = args.get(5) {
                d.apply_fields(fields);
            }
        }
    }
    if d.key.trim().is_empty() && d.prompt.trim().is_empty() {
        return Ok(JsValue::Str(String::new()));
    }
    // 显式指定 depth 但未指定 position 时，默认走 IN_CHAT (1)
    let position = d.position.unwrap_or(if d.depth.is_some() { 1 } else { 0 });
    env.ctx.injected.push(InjectedPrompt {
        key: d.key,
        prompt: d.prompt,
        order: d.order,
        position,
        sticky: d.sticky,
        uid: d.uid,
        depth: d.depth,
        role: d.role,
    });
    Ok(JsValue::Str(String::new()))
}

/// `jsonPatch(target, patches)`:接入真实 RFC 6902 补丁引擎(`parse_patch_array` + `AssistantVars::apply_patches`),
/// 并原地回写 `args[0]` 与返回补丁后结果。
pub(super) fn handle_json_patch(args: &mut [JsValue]) -> Result<JsValue, String> {
    let Some(target_js) = args.first() else {
        return Ok(JsValue::Undefined);
    };
    let target_val = js_to_json(target_js);
    let Some(patch_js) = args.get(1) else {
        return Ok(target_js.clone());
    };
    let patch_val = match js_to_json(patch_js) {
        Value::Object(m) if m.contains_key("op") => Value::Array(vec![Value::Object(m)]),
        other => other,
    };
    let Some(ops) = parse_patch_array(&patch_val) else {
        return Ok(target_js.clone());
    };
    let mut av = AssistantVars::from_value(target_val);
    if av.apply_patches(&ops).is_ok() {
        let updated = value_to_js(av.tree());
        args[0] = updated.clone();
        Ok(updated)
    } else {
        Ok(target_js.clone())
    }
}

/// 将路径参数拆分为段列表(支持 `a.b[0].c` 与 `['a', 'b', '0']`)
fn split_lodash_path(path: &JsValue) -> Vec<String> {
    match path {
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
    }
}

fn lodash_set_path(cur: &mut JsValue, segs: &[String], val: JsValue) {
    if segs.is_empty() {
        *cur = val;
        return;
    }
    let key = &segs[0];
    if segs.len() == 1 {
        match cur {
            JsValue::Obj(fields) => {
                if let Some((_, existing)) = fields.iter_mut().find(|(k, _)| k == key) {
                    *existing = val;
                } else {
                    fields.push((key.clone(), val));
                }
            }
            JsValue::Arr(items) => {
                if let Ok(idx) = key.parse::<usize>() {
                    if items.len() <= idx {
                        items.resize(idx + 1, JsValue::Undefined);
                    }
                    items[idx] = val;
                }
            }
            _ => {
                if let Ok(idx) = key.parse::<usize>() {
                    let mut items = vec![JsValue::Undefined; idx + 1];
                    items[idx] = val;
                    *cur = JsValue::Arr(items);
                } else {
                    *cur = JsValue::Obj(vec![(key.clone(), val)]);
                }
            }
        }
        return;
    }
    let next_is_idx = segs[1].parse::<usize>().is_ok();
    match cur {
        JsValue::Obj(fields) => {
            if let Some(pos) = fields.iter().position(|(k, _)| k == key) {
                lodash_set_path(&mut fields[pos].1, &segs[1..], val);
            } else {
                let mut child = if next_is_idx {
                    JsValue::Arr(Vec::new())
                } else {
                    JsValue::Obj(Vec::new())
                };
                lodash_set_path(&mut child, &segs[1..], val);
                fields.push((key.clone(), child));
            }
        }
        JsValue::Arr(items) => {
            if let Ok(idx) = key.parse::<usize>() {
                if items.len() <= idx {
                    items.resize(idx + 1, JsValue::Undefined);
                }
                if !matches!(items[idx], JsValue::Obj(_) | JsValue::Arr(_)) {
                    items[idx] = if next_is_idx {
                        JsValue::Arr(Vec::new())
                    } else {
                        JsValue::Obj(Vec::new())
                    };
                }
                lodash_set_path(&mut items[idx], &segs[1..], val);
            }
        }
        _ => {
            let mut container = if key.parse::<usize>().is_ok() {
                JsValue::Arr(Vec::new())
            } else {
                JsValue::Obj(Vec::new())
            };
            lodash_set_path(&mut container, segs, val);
            *cur = container;
        }
    }
}

fn lodash_unset_path(cur: &mut JsValue, segs: &[String]) -> bool {
    if segs.is_empty() {
        return true;
    }
    let key = &segs[0];
    if segs.len() == 1 {
        match cur {
            JsValue::Obj(fields) => {
                fields.retain(|(k, _)| k != key);
                return true;
            }
            JsValue::Arr(items) => {
                if let Ok(idx) = key.parse::<usize>() {
                    if idx < items.len() {
                        items[idx] = JsValue::Undefined;
                    }
                    return true;
                }
                return false;
            }
            _ => return false,
        }
    }
    match cur {
        JsValue::Obj(fields) => {
            if let Some((_, child)) = fields.iter_mut().find(|(k, _)| k == key) {
                lodash_unset_path(child, &segs[1..])
            } else {
                true
            }
        }
        JsValue::Arr(items) => {
            if let Ok(idx) = key.parse::<usize>() {
                if let Some(child) = items.get_mut(idx) {
                    return lodash_unset_path(child, &segs[1..]);
                }
            }
            true
        }
        _ => true,
    }
}

fn deep_merge_js(dst: &mut JsValue, src: &JsValue) {
    if let (JsValue::Obj(df), JsValue::Obj(sf)) = (dst, src) {
        for (k, sv) in sf {
            if matches!(sv, JsValue::Undefined) {
                continue;
            }
            if let Some((_, dv)) = df.iter_mut().find(|(dk, _)| dk == k) {
                if matches!(dv, JsValue::Obj(_)) && matches!(sv, JsValue::Obj(_)) {
                    deep_merge_js(dv, sv);
                } else {
                    *dv = sv.clone();
                }
            } else {
                df.push((k.clone(), sv.clone()));
            }
        }
    }
}

fn collect_key_list(args: &[JsValue]) -> Vec<String> {
    let mut keys = Vec::new();
    for a in args {
        match a {
            JsValue::Arr(items) => {
                for it in items {
                    keys.push(js_to_string(it));
                }
            }
            JsValue::Undefined | JsValue::Null => {}
            other => keys.push(js_to_string(other)),
        }
    }
    keys
}

/// 评估 Lodash 迭代子/谓词:支持函数、属性路径字符串、部分对象匹配
fn eval_lodash_iteratee(
    env: &mut Env,
    iteratee: &JsValue,
    item: &JsValue,
    key_or_idx: JsValue,
    col: &JsValue,
) -> Result<JsValue, String> {
    match iteratee {
        JsValue::Fn(_) | JsValue::Builtin(_) | JsValue::Method(..) => {
            call(env, iteratee, None, &[item.clone(), key_or_idx, col.clone()])
        }
        JsValue::Str(_) | JsValue::Arr(_) => Ok(lodash_get(item, iteratee, None)),
        JsValue::Obj(pattern) => {
            let matched = pattern
                .iter()
                .all(|(k, v)| loose_eq(&get_prop(item, k), v));
            Ok(JsValue::Bool(matched))
        }
        JsValue::Undefined => Ok(item.clone()),
        _ => Ok(JsValue::Undefined),
    }
}

fn collection_entries(col: &JsValue) -> Vec<(JsValue, JsValue)> {
    match col {
        JsValue::Arr(items) => items
            .iter()
            .enumerate()
            .map(|(i, v)| (JsValue::Num(i as f64), v.clone()))
            .collect(),
        JsValue::Obj(fields) => fields
            .iter()
            .map(|(k, v)| (JsValue::Str(k.clone()), v.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn construct_date_ms(args: &[JsValue]) -> i64 {
    if args.is_empty() {
        return Utc::now().timestamp_millis();
    }
    if args.len() == 1 {
        return match &args[0] {
            JsValue::Date(ms) => *ms,
            JsValue::Num(n) if n.is_finite() => *n as i64,
            JsValue::Str(s) => {
                let t = s.trim();
                if let Ok(dt) = DateTime::parse_from_rfc3339(t) {
                    dt.timestamp_millis()
                } else if let Ok(ndt) = NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S") {
                    ndt.and_utc().timestamp_millis()
                } else if let Ok(ndt) = NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S") {
                    ndt.and_utc().timestamp_millis()
                } else if let Ok(nd) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
                    nd.and_hms_opt(0, 0, 0)
                        .map(|d| d.and_utc().timestamp_millis())
                        .unwrap_or(0)
                } else {
                    t.parse::<i64>().unwrap_or(0)
                }
            }
            _ => Utc::now().timestamp_millis(),
        };
    }
    let year = js_to_num(&args[0]) as i32;
    let month = (js_to_num(&args[1]) as u32).saturating_add(1).clamp(1, 12);
    let day = args.get(2).map(|v| js_to_num(v) as u32).unwrap_or(1).clamp(1, 31);
    let hour = args.get(3).map(|v| js_to_num(v) as u32).unwrap_or(0).min(23);
    let min = args.get(4).map(|v| js_to_num(v) as u32).unwrap_or(0).min(59);
    let sec = args.get(5).map(|v| js_to_num(v) as u32).unwrap_or(0).min(59);
    let ms = args.get(6).map(|v| js_to_num(v) as u32).unwrap_or(0).min(999);
    NaiveDate::from_ymd_opt(year, month, day)
        .and_then(|d| d.and_hms_milli_opt(hour, min, sec, ms))
        .and_then(|ndt| Local.from_local_datetime(&ndt).single())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

fn date_local(recv: Option<&JsValue>) -> DateTime<Local> {
    let ms = match recv {
        Some(JsValue::Date(m)) => *m,
        _ => Utc::now().timestamp_millis(),
    };
    DateTime::from_timestamp_millis(ms)
        .map(|u| u.with_timezone(&Local))
        .unwrap_or_else(Local::now)
}

/// 扩展内建分派(Date/RegExp/Set/Map + Phase 5 Lodash 扩展)
pub(super) fn call_builtins_ext(
    env: &mut Env,
    b: Builtin,
    recv: Option<&JsValue>,
    args: &mut [JsValue],
) -> Result<JsValue, String> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(JsValue::Undefined);
    match b {
        // ===== Date =====
        Builtin::DateCtor => Ok(JsValue::Date(construct_date_ms(args))),
        Builtin::DateNow => Ok(JsValue::Num(Utc::now().timestamp_millis() as f64)),
        Builtin::DateGetTime => {
            let ms = match recv {
                Some(JsValue::Date(m)) => *m as f64,
                _ => f64::NAN,
            };
            Ok(JsValue::Num(ms))
        }
        Builtin::DateToIsoString => Ok(JsValue::Str(recv.map(js_to_string).unwrap_or_default())),
        Builtin::DateGetFullYear => Ok(JsValue::Num(date_local(recv).year() as f64)),
        Builtin::DateGetMonth => Ok(JsValue::Num(date_local(recv).month0() as f64)),
        Builtin::DateGetDate => Ok(JsValue::Num(date_local(recv).day() as f64)),
        Builtin::DateGetDay => Ok(JsValue::Num(
            date_local(recv).weekday().num_days_from_sunday() as f64,
        )),
        Builtin::DateGetHours => Ok(JsValue::Num(date_local(recv).hour() as f64)),
        Builtin::DateGetMinutes => Ok(JsValue::Num(date_local(recv).minute() as f64)),
        Builtin::DateGetSeconds => Ok(JsValue::Num(date_local(recv).second() as f64)),
        Builtin::DateGetMilliseconds => Ok(JsValue::Num(
            (date_local(recv).timestamp_subsec_millis() % 1000) as f64,
        )),
        // ===== RegExp =====
        Builtin::RegExpCtor => {
            let (pat, default_flags) = match args.first() {
                Some(JsValue::Regex(p, f)) => (p.clone(), f.clone()),
                Some(JsValue::Undefined) | None => (String::new(), String::new()),
                Some(other) => (js_to_string(other), String::new()),
            };
            let flags = match args.get(1) {
                Some(JsValue::Undefined) | None => default_flags,
                Some(other) => js_to_string(other),
            };
            Ok(JsValue::Regex(pat, flags))
        }
        // ===== Set =====
        Builtin::SetCtor => {
            let mut items: Vec<JsValue> = Vec::new();
            let push_uniq = |vec: &mut Vec<JsValue>, v: JsValue| {
                if !vec.iter().any(|x| same_value_zero(x, &v)) {
                    vec.push(v);
                }
            };
            match args.first() {
                Some(JsValue::Arr(a)) => {
                    for x in a {
                        push_uniq(&mut items, x.clone());
                    }
                }
                Some(JsValue::Set(s)) => {
                    for x in s.borrow().iter() {
                        push_uniq(&mut items, x.clone());
                    }
                }
                Some(JsValue::Str(s)) => {
                    for ch in s.chars() {
                        push_uniq(&mut items, JsValue::Str(ch.to_string()));
                    }
                }
                _ => {}
            }
            Ok(JsValue::Set(Rc::new(RefCell::new(items))))
        }
        Builtin::SetAdd => {
            if let Some(JsValue::Set(s)) = recv {
                let v = arg(0);
                let mut vec = s.borrow_mut();
                if !vec.iter().any(|x| same_value_zero(x, &v)) {
                    vec.push(v);
                }
                return Ok(JsValue::Set(Rc::clone(s)));
            }
            Ok(JsValue::Undefined)
        }
        Builtin::SetHas => {
            if let Some(JsValue::Set(s)) = recv {
                let v = arg(0);
                return Ok(JsValue::Bool(
                    s.borrow().iter().any(|x| same_value_zero(x, &v)),
                ));
            }
            Ok(JsValue::Bool(false))
        }
        Builtin::SetDelete => {
            if let Some(JsValue::Set(s)) = recv {
                let v = arg(0);
                let mut vec = s.borrow_mut();
                let before = vec.len();
                vec.retain(|x| !same_value_zero(x, &v));
                return Ok(JsValue::Bool(vec.len() < before));
            }
            Ok(JsValue::Bool(false))
        }
        Builtin::SetClear => {
            if let Some(JsValue::Set(s)) = recv {
                s.borrow_mut().clear();
            }
            Ok(JsValue::Undefined)
        }
        Builtin::SetValues => Ok(JsValue::Arr(match recv {
            Some(JsValue::Set(s)) => s.borrow().clone(),
            _ => Vec::new(),
        })),
        Builtin::SetForEach => {
            let cb = arg(0);
            if let Some(JsValue::Set(s)) = recv {
                for item in s.borrow().clone() {
                    call(env, &cb, None, &[item.clone(), item])?;
                }
            }
            Ok(JsValue::Undefined)
        }
        // ===== Map =====
        Builtin::MapCtor => {
            let mut entries: Vec<(JsValue, JsValue)> = Vec::new();
            let upsert = |vec: &mut Vec<(JsValue, JsValue)>, k: JsValue, v: JsValue| {
                if let Some((_, existing)) =
                    vec.iter_mut().find(|(ek, _)| same_value_zero(ek, &k))
                {
                    *existing = v;
                } else {
                    vec.push((k, v));
                }
            };
            match args.first() {
                Some(JsValue::Arr(a)) => {
                    for pair in a {
                        if let JsValue::Arr(kv) = pair {
                            let k = kv.first().cloned().unwrap_or(JsValue::Undefined);
                            let v = kv.get(1).cloned().unwrap_or(JsValue::Undefined);
                            upsert(&mut entries, k, v);
                        }
                    }
                }
                Some(JsValue::Map(m)) => {
                    for (k, v) in m.borrow().iter() {
                        upsert(&mut entries, k.clone(), v.clone());
                    }
                }
                _ => {}
            }
            Ok(JsValue::Map(Rc::new(RefCell::new(entries))))
        }
        Builtin::MapSet => {
            if let Some(JsValue::Map(m)) = recv {
                let k = arg(0);
                let v = arg(1);
                let mut vec = m.borrow_mut();
                if let Some((_, existing)) =
                    vec.iter_mut().find(|(ek, _)| same_value_zero(ek, &k))
                {
                    *existing = v;
                } else {
                    vec.push((k, v));
                }
                return Ok(JsValue::Map(Rc::clone(m)));
            }
            Ok(JsValue::Undefined)
        }
        Builtin::MapGet => {
            if let Some(JsValue::Map(m)) = recv {
                let k = arg(0);
                return Ok(m
                    .borrow()
                    .iter()
                    .find(|(ek, _)| same_value_zero(ek, &k))
                    .map(|(_, v)| v.clone())
                    .unwrap_or(JsValue::Undefined));
            }
            Ok(JsValue::Undefined)
        }
        Builtin::MapHas => {
            if let Some(JsValue::Map(m)) = recv {
                let k = arg(0);
                return Ok(JsValue::Bool(
                    m.borrow().iter().any(|(ek, _)| same_value_zero(ek, &k)),
                ));
            }
            Ok(JsValue::Bool(false))
        }
        Builtin::MapDelete => {
            if let Some(JsValue::Map(m)) = recv {
                let k = arg(0);
                let mut vec = m.borrow_mut();
                let before = vec.len();
                vec.retain(|(ek, _)| !same_value_zero(ek, &k));
                return Ok(JsValue::Bool(vec.len() < before));
            }
            Ok(JsValue::Bool(false))
        }
        Builtin::MapClear => {
            if let Some(JsValue::Map(m)) = recv {
                m.borrow_mut().clear();
            }
            Ok(JsValue::Undefined)
        }
        Builtin::MapKeys => Ok(JsValue::Arr(match recv {
            Some(JsValue::Map(m)) => m.borrow().iter().map(|(k, _)| k.clone()).collect(),
            _ => Vec::new(),
        })),
        Builtin::MapValues => Ok(JsValue::Arr(match recv {
            Some(JsValue::Map(m)) => m.borrow().iter().map(|(_, v)| v.clone()).collect(),
            _ => Vec::new(),
        })),
        Builtin::MapEntries => Ok(JsValue::Arr(match recv {
            Some(JsValue::Map(m)) => m
                .borrow()
                .iter()
                .map(|(k, v)| JsValue::Arr(vec![k.clone(), v.clone()]))
                .collect(),
            _ => Vec::new(),
        })),
        Builtin::MapForEach => {
            let cb = arg(0);
            if let Some(JsValue::Map(m)) = recv {
                for (k, v) in m.borrow().clone() {
                    call(env, &cb, None, &[v, k])?;
                }
            }
            Ok(JsValue::Undefined)
        }
        // ===== Lodash Phase 5 helpers =====
        Builtin::LodashSet => {
            if args.is_empty() {
                return Ok(JsValue::Undefined);
            }
            let segs = split_lodash_path(&arg(1));
            let val = arg(2);
            lodash_set_path(&mut args[0], &segs, val);
            Ok(args[0].clone())
        }
        Builtin::LodashUnset => {
            if args.is_empty() {
                return Ok(JsValue::Bool(false));
            }
            let segs = split_lodash_path(&arg(1));
            let ok = lodash_unset_path(&mut args[0], &segs);
            Ok(JsValue::Bool(ok))
        }
        Builtin::LodashMerge => {
            if args.is_empty() {
                return Ok(JsValue::Undefined);
            }
            let sources: Vec<JsValue> = args[1..].to_vec();
            for s in &sources {
                deep_merge_js(&mut args[0], s);
            }
            Ok(args[0].clone())
        }
        Builtin::LodashAssign => {
            if args.is_empty() {
                return Ok(JsValue::Undefined);
            }
            let sources: Vec<JsValue> = args[1..].to_vec();
            if let JsValue::Obj(ref mut dst) = args[0] {
                for s in sources {
                    if let JsValue::Obj(sf) = s {
                        for (k, v) in sf {
                            if let Some((_, existing)) = dst.iter_mut().find(|(dk, _)| dk == &k) {
                                *existing = v;
                            } else {
                                dst.push((k, v));
                            }
                        }
                    }
                }
            }
            Ok(args[0].clone())
        }
        Builtin::LodashPick => {
            let obj = arg(0);
            let keys = collect_key_list(args.get(1..).unwrap_or(&[]));
            let mut out = Vec::new();
            if let JsValue::Obj(fields) = obj {
                for k in keys {
                    if let Some((_, v)) = fields.iter().find(|(fk, _)| fk == &k) {
                        out.push((k, v.clone()));
                    }
                }
            }
            Ok(JsValue::Obj(out))
        }
        Builtin::LodashOmit => {
            let obj = arg(0);
            let keys = collect_key_list(args.get(1..).unwrap_or(&[]));
            let mut out = Vec::new();
            if let JsValue::Obj(fields) = obj {
                for (k, v) in fields {
                    if !keys.contains(&k) {
                        out.push((k, v));
                    }
                }
            }
            Ok(JsValue::Obj(out))
        }
        Builtin::LodashMap => {
            let col = arg(0);
            let iteratee = arg(1);
            let mut out = Vec::new();
            for (k, v) in collection_entries(&col) {
                out.push(eval_lodash_iteratee(env, &iteratee, &v, k, &col)?);
            }
            Ok(JsValue::Arr(out))
        }
        Builtin::LodashFilter => {
            let col = arg(0);
            let pred = arg(1);
            let mut out = Vec::new();
            for (k, v) in collection_entries(&col) {
                let r = eval_lodash_iteratee(env, &pred, &v, k, &col)?;
                if truthy(&r) {
                    out.push(v);
                }
            }
            Ok(JsValue::Arr(out))
        }
        Builtin::LodashFind => {
            let col = arg(0);
            let pred = arg(1);
            for (k, v) in collection_entries(&col) {
                let r = eval_lodash_iteratee(env, &pred, &v, k, &col)?;
                if truthy(&r) {
                    return Ok(v);
                }
            }
            Ok(JsValue::Undefined)
        }
        Builtin::LodashSome => {
            let col = arg(0);
            let pred = arg(1);
            for (k, v) in collection_entries(&col) {
                let r = eval_lodash_iteratee(env, &pred, &v, k, &col)?;
                if truthy(&r) {
                    return Ok(JsValue::Bool(true));
                }
            }
            Ok(JsValue::Bool(false))
        }
        Builtin::LodashEvery => {
            let col = arg(0);
            let pred = arg(1);
            for (k, v) in collection_entries(&col) {
                let r = eval_lodash_iteratee(env, &pred, &v, k, &col)?;
                if !truthy(&r) {
                    return Ok(JsValue::Bool(false));
                }
            }
            Ok(JsValue::Bool(true))
        }
        Builtin::LodashSumBy => {
            let col = arg(0);
            let iteratee = arg(1);
            let mut sum = 0.0f64;
            for (k, v) in collection_entries(&col) {
                let mapped = eval_lodash_iteratee(env, &iteratee, &v, k, &col)?;
                let n = js_to_num(&mapped);
                if n.is_finite() {
                    sum += n;
                }
            }
            Ok(JsValue::Num(sum))
        }
        Builtin::LodashIsNil => Ok(JsValue::Bool(matches!(
            arg(0),
            JsValue::Null | JsValue::Undefined
        ))),
        _ => Ok(JsValue::Undefined),
    }
}
