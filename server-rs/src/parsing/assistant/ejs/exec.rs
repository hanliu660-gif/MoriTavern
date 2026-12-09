// 语句执行:exec 逐语句解释(含 for/while 作用域与控制流传播),以及函数调用
// call/call_builtin(用户函数闭包展开 + 全部内建函数实现)。
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::Value;

use super::ast::*;
use super::env::*;
use super::eval::*;
use super::value::*;
use crate::parsing::scopes::Scope;

pub(super) use super::budget::{charge_step, render_nested, RenderGuard};
#[cfg(test)]
#[allow(unused_imports)]
use super::budget::{MAX_RENDER_MILLIS, MAX_RENDER_STEPS};

pub(super) fn exec(env: &mut Env, stmt: &Stmt) -> Result<Flow, String> {
    match stmt {
        Stmt::Empty => Ok(Flow::Normal),
        Stmt::Expr(e) => {
            eval_expr(env, e)?;
            Ok(Flow::Normal)
        }
        Stmt::Var(decls) => {
            for (pat, value) in decls {
                let v = match value {
                    Some(e) => eval_expr(env, e)?,
                    None => JsValue::Undefined,
                };
                super::builtins_ext::bind_var_pattern(env, pat, v)?;
            }
            Ok(Flow::Normal)
        }
        Stmt::If { cond, then, els } => {
            if truthy(&eval_expr(env, cond)?) {
                exec(env, then)
            } else if let Some(e) = els {
                exec(env, e)
            } else {
                Ok(Flow::Normal)
            }
        }
        Stmt::Block(stmts) => {
            env.push_scope();
            let mut flow = Flow::Normal;
            for s in stmts {
                flow = exec(env, s)?;
                if !matches!(flow, Flow::Normal) {
                    break;
                }
            }
            env.pop_scope();
            Ok(flow)
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
        } => {
            if let Some(i) = init {
                let f = exec(env, i)?;
                if !matches!(f, Flow::Normal) {
                    return Ok(f);
                }
            }
            loop {
                if let Some(c) = cond {
                    if !truthy(&eval_expr(env, c)?) {
                        break;
                    }
                }
                // 资源预算:防 `for(;;)` 死循环挂死 worker
                charge_step()?;
                env.push_scope();
                let flow = exec(env, body)?;
                env.pop_scope();
                match flow {
                    Flow::Break => break,
                    Flow::Return(v) => return Ok(Flow::Return(v)),
                    Flow::Normal | Flow::Continue => {}
                }
                if let Some(u) = update {
                    eval_expr(env, u)?;
                }
            }
            Ok(Flow::Normal)
        }
        Stmt::ForOf { names, iter, body } => {
            let it = eval_expr(env, iter)?;
            let items: Vec<JsValue> = match &it {
                JsValue::Arr(a) => a.clone(),
                JsValue::Set(s) => s.borrow().clone(),
                JsValue::Map(m) => m
                    .borrow()
                    .iter()
                    .map(|(k, v)| JsValue::Arr(vec![k.clone(), v.clone()]))
                    .collect(),
                JsValue::Str(s) => s.chars().map(|c| JsValue::Str(c.to_string())).collect(),
                JsValue::Obj(fields) => fields
                    .iter()
                    .map(|(k, _)| JsValue::Str(k.clone()))
                    .collect(),
                _ => Vec::new(),
            };
            for item in items {
                // 资源预算:数组可被脚本放大,同样计入循环步数
                charge_step()?;
                env.push_scope();
                if names.len() == 1 {
                    env.declare(&names[0], item);
                } else {
                    match item {
                        JsValue::Arr(elems) => {
                            for (i, n) in names.iter().enumerate() {
                                env.declare(n, elems.get(i).cloned().unwrap_or(JsValue::Undefined));
                            }
                        }
                        other => {
                            for (i, n) in names.iter().enumerate() {
                                env.declare(
                                    n,
                                    if i == 0 {
                                        other.clone()
                                    } else {
                                        JsValue::Undefined
                                    },
                                );
                            }
                        }
                    }
                }
                let flow = exec(env, body)?;
                env.pop_scope();
                match flow {
                    Flow::Break => break,
                    Flow::Return(v) => return Ok(Flow::Return(v)),
                    Flow::Normal | Flow::Continue => {}
                }
            }
            Ok(Flow::Normal)
        }
        Stmt::ForIn { name, iter, body } => {
            let it = eval_expr(env, iter)?;
            let keys: Vec<String> = match &it {
                JsValue::Obj(fields) => fields.iter().map(|(k, _)| k.clone()).collect(),
                JsValue::Arr(a) => (0..a.len()).map(|i| i.to_string()).collect(),
                JsValue::Str(s) => (0..s.chars().count()).map(|i| i.to_string()).collect(),
                _ => Vec::new(),
            };
            for k in keys {
                charge_step()?;
                env.push_scope();
                env.declare(name, JsValue::Str(k));
                let flow = exec(env, body)?;
                env.pop_scope();
                match flow {
                    Flow::Break => break,
                    Flow::Return(v) => return Ok(Flow::Return(v)),
                    Flow::Normal | Flow::Continue => {}
                }
            }
            Ok(Flow::Normal)
        }
        Stmt::Switch {
            discriminant,
            cases,
        } => super::exec_ext::exec_switch(env, discriminant, cases),
        Stmt::While { cond, body } => {
            loop {
                if !truthy(&eval_expr(env, cond)?) {
                    break;
                }
                // 资源预算:防 `while(true)` 死循环挂死 worker
                charge_step()?;
                env.push_scope();
                let flow = exec(env, body)?;
                env.pop_scope();
                match flow {
                    Flow::Break => break,
                    Flow::Return(v) => return Ok(Flow::Return(v)),
                    Flow::Normal | Flow::Continue => {}
                }
            }
            Ok(Flow::Normal)
        }
        Stmt::Function { name, params, body } => {
            let f = JsValue::Fn(JsFn {
                name: Some(name.clone()),
                params: params.clone(),
                body: FnBody::Block(body.clone()),
                captured: env.capture(),
            });
            env.declare(name, f);
            Ok(Flow::Normal)
        }
        Stmt::Return(v) => {
            let val = match v {
                Some(e) => eval_expr(env, e)?,
                None => JsValue::Undefined,
            };
            Ok(Flow::Return(val))
        }
        Stmt::Break => Ok(Flow::Break),
        Stmt::Continue => Ok(Flow::Continue),
        Stmt::Try {
            body,
            catch_param,
            catch_body,
            finally_body,
        } => super::exec_ext::exec_try(
            env,
            body,
            catch_param.as_deref(),
            catch_body.as_deref(),
            finally_body.as_deref(),
        ),
        Stmt::Throw(e) => Err(js_to_string(&eval_expr(env, e)?)),
    }
}

pub(super) fn call(
    env: &mut Env,
    f: &JsValue,
    recv: Option<&JsValue>,
    args: &[JsValue],
) -> Result<JsValue, String> {
    let mut owned = args.to_vec();
    call_mut_args(env, f, recv, &mut owned)
}

/// 调用函数并回写被函数体原地修改的对象/数组参数（对齐 JS 引用语义，如递归 `strip(o)` 删 `$meta`）
pub(super) fn call_mut_args(
    env: &mut Env,
    f: &JsValue,
    recv: Option<&JsValue>,
    args: &mut [JsValue],
) -> Result<JsValue, String> {
    match f {
        JsValue::Fn(fun) => {
            if env.depth >= MAX_CALL_DEPTH {
                return Err("函数调用深度超限".into());
            }
            let mut scope = HashMap::new();
            // 具名函数表达式内部可递归调用自身（如 `(function strip(o) { strip(o[k]); })(sd)`）
            if let Some(ref fn_name) = fun.name {
                scope.insert(fn_name.clone(), JsValue::Fn(fun.clone()));
            }
            // 1) 先绑定显式传入的参数
            for (i, p) in fun.params.iter().enumerate() {
                if let Some(v) = args.get(i) {
                    scope.insert(p.name.clone(), v.clone());
                }
            }
            // 2) 缺参参数求默认值(默认值在函数作用域内求值,可引用前面已绑定的参数,
            //    如 (x, y = x * 2) => y;与 JS 默认参数语义一致)
            for (i, p) in fun.params.iter().enumerate() {
                if args.get(i).is_some() {
                    continue;
                }
                match &p.default {
                    Some(e) => {
                        let mut sub_scopes = fun.captured.clone();
                        sub_scopes.push(Rc::new(RefCell::new(scope.clone())));
                        let vars = &mut *env.vars;
                        let out = &mut *env.out;
                        let mut tmp = Env {
                            scopes: sub_scopes,
                            vars,
                            depth: env.depth + 1,
                            out,
                            ctx: &mut *env.ctx,
                        };
                        let val = eval_expr(&mut tmp, e)?;
                        scope.insert(p.name.clone(), val);
                    }
                    None => {
                        scope.insert(p.name.clone(), JsValue::Undefined);
                    }
                }
            }
            // 作用域链 = 定义处捕获的链 + 本次调用参数
            let arg_scope = Rc::new(RefCell::new(scope));
            let mut sub_scopes = fun.captured.clone();
            sub_scopes.push(Rc::clone(&arg_scope));
            let vars = &mut *env.vars;
            let out = &mut *env.out;
            let mut sub = Env {
                scopes: sub_scopes,
                vars,
                depth: env.depth + 1,
                out,
                ctx: &mut *env.ctx,
            };
            let result = match &fun.body {
                FnBody::Block(stmts) => {
                    let mut flow = Flow::Normal;
                    for s in stmts {
                        flow = exec(&mut sub, s)?;
                        if matches!(flow, Flow::Return(_)) {
                            break;
                        }
                    }
                    match flow {
                        Flow::Return(v) => Ok(v),
                        _ => Ok(JsValue::Undefined),
                    }
                }
                FnBody::Expr(e) => eval_expr(&mut sub, e),
            };
            if result.is_ok() {
                let borrowed = arg_scope.borrow();
                for (i, p) in fun.params.iter().enumerate() {
                    if let (Some(slot), Some(after)) = (args.get_mut(i), borrowed.get(&p.name)) {
                        let same_ref_kind = matches!(
                            (&*slot, after),
                            (JsValue::Obj(_), JsValue::Obj(_)) | (JsValue::Arr(_), JsValue::Arr(_))
                        );
                        if same_ref_kind {
                            *slot = after.clone();
                        }
                    }
                }
            }
            result
        }
        JsValue::Builtin(b) => call_builtin(env, *b, recv, args),
        JsValue::Method(b, bound_recv) => call_builtin(env, *b, Some(bound_recv.as_ref()), args),
        _ => Err(format!("值不是函数: {f:?}")),
    }
}

fn call_builtin(
    env: &mut Env,
    b: Builtin,
    recv: Option<&JsValue>,
    args: &mut [JsValue],
) -> Result<JsValue, String> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(JsValue::Undefined);
    let arg_str = |i: usize| js_to_string(&arg(i));
    let recv_str = || recv.map(js_to_string).unwrap_or_default();
    let recv_arr = || match recv {
        Some(JsValue::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    match b {
        Builtin::Out => {
            let s = js_to_string(&arg(0));
            env.out.push_str(&s);
            Ok(JsValue::Undefined)
        }
        Builtin::GetVar => {
            let path = arg_str(0);
            let raw = match env.ctx.scopes.as_deref() {
                Some(sv) => {
                    if let Some(v) = env.vars.get_value(&path) {
                        value_to_js(v)
                    } else {
                        sv.view(&path)
                            .map(|v| value_to_js(&v))
                            .unwrap_or(JsValue::Undefined)
                    }
                }
                None => env.vars.get_js(&path),
            };
            Ok(super::exec_ext::apply_getvar_default(raw, args.get(1)))
        }
        Builtin::SetVar => {
            let path = arg_str(0);
            let value = arg(1);
            // 计划二:scopes 上下文存在时,默认写 message 作用域(ST 语义);
            // 但 stat_data.* 或已存在于 chat 树中的路径仍写 chat 树(兼容规则 §2.2),
            // 与引擎既有行为一致。无 scopes 保持旧行为(写变量树)。
            match env.ctx.scopes.as_deref_mut() {
                Some(sv) => {
                    let p = path.trim();
                    let is_tree_path = p == "stat_data"
                        || p.starts_with("stat_data.")
                        || env.vars.get_value(&path).is_some();
                    if is_tree_path {
                        env.vars.set_js(&path, value);
                    } else {
                        sv.write(Scope::Message, &path, js_to_json(&value));
                    }
                    Ok(JsValue::Undefined)
                }
                None => {
                    env.vars.set_js(&path, value);
                    Ok(JsValue::Undefined)
                }
            }
        }
        Builtin::AddVar => {
            let path = arg_str(0);
            let delta = js_to_num(&arg(1));
            env.vars.add_js(&path, delta);
            Ok(JsValue::Undefined)
        }
        Builtin::ParseInt => {
            let s = arg_str(0);
            let digits: String = s
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            let n = if digits.is_empty() {
                f64::NAN
            } else {
                digits.parse::<f64>().unwrap_or(f64::NAN)
            };
            Ok(JsValue::Num(n))
        }
        Builtin::ParseFloat => {
            let s = arg_str(0).trim_start().to_string();
            let mut end = 0;
            let bytes = s.as_bytes();
            let mut seen_dot = false;
            while end < bytes.len() {
                // 循环条件保证 end 在界内,必有下一字符
                let c = s[end..].chars().next().expect("end 在界内,必有下一字符");
                if c.is_ascii_digit() {
                    end += 1;
                } else if c == '.' && !seen_dot {
                    seen_dot = true;
                    end += 1;
                } else {
                    break;
                }
            }
            let n = if end == 0 {
                f64::NAN
            } else {
                s[..end].parse::<f64>().unwrap_or(f64::NAN)
            };
            Ok(JsValue::Num(n))
        }
        Builtin::Number => Ok(JsValue::Num(js_to_num(&arg(0)))),
        Builtin::Str => Ok(JsValue::Str(js_to_string(&arg(0)))),
        Builtin::Bool => Ok(JsValue::Bool(truthy(&arg(0)))),
        Builtin::IsNaN => Ok(JsValue::Bool(js_to_num(&arg(0)).is_nan())),
        Builtin::MathAbs => Ok(JsValue::Num(js_to_num(&arg(0)).abs())),
        Builtin::MathCeil => Ok(JsValue::Num(js_to_num(&arg(0)).ceil())),
        Builtin::MathFloor => Ok(JsValue::Num(js_to_num(&arg(0)).floor())),
        Builtin::MathRound => Ok(JsValue::Num(js_to_num(&arg(0)).round())),
        Builtin::MathTrunc => Ok(JsValue::Num(js_to_num(&arg(0)).trunc())),
        Builtin::MathMax => Ok(JsValue::Num(
            args.iter().map(js_to_num).fold(f64::NEG_INFINITY, f64::max),
        )),
        Builtin::MathMin => Ok(JsValue::Num(
            args.iter().map(js_to_num).fold(f64::INFINITY, f64::min),
        )),
        Builtin::MathPow => Ok(JsValue::Num(js_to_num(&arg(0)).powf(js_to_num(&arg(1))))),
        Builtin::MathRandom => {
            use std::time::{SystemTime, UNIX_EPOCH};
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let mut seed = (nanos as u64) ^ 0x9E3779B97F4A7C15;
            seed = seed
                .wrapping_mul(0x2545F4914F6CDD1D)
                .wrapping_add(0x9E3779B9);
            seed ^= seed >> 30;
            let x = (seed >> 11) as f64 / (1u64 << 53) as f64;
            Ok(JsValue::Num(x))
        }
        Builtin::MathSqrt => Ok(JsValue::Num(js_to_num(&arg(0)).sqrt())),
        Builtin::StrToUpperCase => Ok(JsValue::Str(recv_str().to_uppercase())),
        Builtin::StrToLowerCase => Ok(JsValue::Str(recv_str().to_lowercase())),
        Builtin::StrIncludes => Ok(JsValue::Bool(recv_str().contains(&arg_str(0)))),
        Builtin::StrStartsWith => Ok(JsValue::Bool(recv_str().starts_with(&arg_str(0)))),
        Builtin::StrEndsWith => Ok(JsValue::Bool(recv_str().ends_with(&arg_str(0)))),
        Builtin::StrSplit => super::exec_ext::str_split(&recv_str(), &arg(0)),
        Builtin::StrTrim => Ok(JsValue::Str(recv_str().trim().to_string())),
        Builtin::StrTrimEnd => Ok(JsValue::Str(recv_str().trim_end().to_string())),
        Builtin::StrRepeat => {
            let n = js_to_num(&arg(0)) as usize;
            Ok(JsValue::Str(recv_str().repeat(n)))
        }
        Builtin::StrReplace => Ok(JsValue::Str(super::exec_ext::str_replace(
            &recv_str(),
            &arg(0),
            &arg_str(1),
        )?)),
        Builtin::StrCharAt => {
            let idx = js_to_num(&arg(0)) as usize;
            Ok(JsValue::Str(
                recv_str()
                    .chars()
                    .nth(idx)
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
            ))
        }
        Builtin::StrIndexOf => {
            let s = recv_str();
            let needle = arg_str(0);
            Ok(JsValue::Num(
                s.find(&needle)
                    .map(|b| s[..b].chars().count() as f64)
                    .unwrap_or(-1.0),
            ))
        }
        Builtin::StrSlice => {
            let s = recv_str();
            let chars: Vec<char> = s.chars().collect();
            let start = js_to_num(&arg(0)) as isize;
            let end = if args.len() > 1 {
                js_to_num(&arg(1)) as isize
            } else {
                chars.len() as isize
            };
            let norm = |i: isize| -> usize {
                let n = if i < 0 { chars.len() as isize + i } else { i };
                n.clamp(0, chars.len() as isize) as usize
            };
            let (a, b) = (norm(start), norm(end));
            if b <= a {
                Ok(JsValue::Str(String::new()))
            } else {
                Ok(JsValue::Str(chars[a..b].iter().collect()))
            }
        }
        Builtin::StrSubstring => {
            let s = recv_str();
            let chars: Vec<char> = s.chars().collect();
            let mut start = js_to_num(&arg(0)) as isize;
            let mut end = if args.len() > 1 {
                js_to_num(&arg(1)) as isize
            } else {
                chars.len() as isize
            };
            if start > end {
                std::mem::swap(&mut start, &mut end);
            }
            let norm = |i: isize| -> usize { i.clamp(0, chars.len() as isize) as usize };
            let (a, b) = (norm(start), norm(end));
            Ok(JsValue::Str(chars[a..b].iter().collect()))
        }
        Builtin::ArrPush => {
            // 支持多参数 push(...items)，由 eval.rs 原地回写并返回新长度
            let mut items = recv_arr();
            for a in args.iter() {
                items.push(a.clone());
            }
            Ok(JsValue::Arr(items))
        }
        Builtin::ArrPop => {
            let mut items = recv_arr();
            let last = items.pop().unwrap_or(JsValue::Undefined);
            Ok(last)
        }
        Builtin::ArrJoin => Ok(JsValue::Str(
            recv_arr()
                .iter()
                .map(js_to_string)
                .collect::<Vec<_>>()
                .join(&arg_str(0)),
        )),
        Builtin::ArrIncludes => {
            let items = recv_arr();
            let target = arg(0);
            Ok(JsValue::Bool(items.iter().any(|x| loose_eq(x, &target))))
        }
        Builtin::ArrIndexOf => {
            let items = recv_arr();
            let target = arg(0);
            let idx = items.iter().position(|x| loose_eq(x, &target));
            Ok(JsValue::Num(idx.map(|i| i as f64).unwrap_or(-1.0)))
        }
        Builtin::ArrForEach => {
            let items = recv_arr();
            let cb = arg(0);
            for (i, item) in items.iter().enumerate() {
                call(
                    env,
                    &cb,
                    None,
                    &[
                        item.clone(),
                        JsValue::Num(i as f64),
                        JsValue::Arr(items.clone()),
                    ],
                )?;
            }
            Ok(JsValue::Undefined)
        }
        Builtin::ArrMap => {
            let items = recv_arr();
            let cb = arg(0);
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                let r = call(
                    env,
                    &cb,
                    None,
                    &[
                        item.clone(),
                        JsValue::Num(i as f64),
                        JsValue::Arr(items.clone()),
                    ],
                )?;
                out.push(r);
            }
            Ok(JsValue::Arr(out))
        }
        Builtin::ArrFilter => {
            let items = recv_arr();
            let cb = arg(0);
            let mut out = Vec::new();
            for (i, item) in items.iter().enumerate() {
                let r = call(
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
                    out.push(item.clone());
                }
            }
            Ok(JsValue::Arr(out))
        }
        Builtin::ArrFind => {
            let items = recv_arr();
            let cb = arg(0);
            for (i, item) in items.iter().enumerate() {
                let r = call(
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
                    return Ok(item.clone());
                }
            }
            Ok(JsValue::Undefined)
        }
        Builtin::MatchChatMessages => super::exec_ext::match_chat_messages(
            env.ctx.history.unwrap_or(&[]),
            &arg(0),
            args.get(1),
        ),
        // ===== ST-Prompt-Template 兼容:读取类函数(经渲染上下文真实读取) =====
        // getwi/getWorldInfo(world?, uidOrName?, data?):按 id 或 comment(大小写不敏感)
        // 在世界书条目中查找,命中后对其 content 嵌套渲染(共享上下文;world_info 注入局部变量)
        Builtin::GetWorldInfo => {
            let entries = env.ctx.world_entries.unwrap_or(&[]);
            // 参数语义:getwi(uidOrName) 或 getwi(world, uidOrName[, data]);
            // 扁平条目集下取最后一个字符串/数字参数作为查找键,world 名忽略
            let needle: Option<String> = args
                .iter()
                .filter_map(|a| match a {
                    JsValue::Str(s) if !s.trim().is_empty() => Some(s.clone()),
                    JsValue::Num(n) => Some(fmt_num(*n)),
                    _ => None,
                })
                .next_back();
            let Some(needle) = needle else {
                return Ok(JsValue::Str(String::new()));
            };
            let found = entries.iter().find(|e| {
                e.id.to_string() == needle || e.comment.eq_ignore_ascii_case(needle.trim())
            });
            match found {
                Some(e) => {
                    let wi_json = serde_json::to_value(e).unwrap_or(Value::Null);
                    let locals = [("world_info", value_to_js(&wi_json))];
                    Ok(JsValue::Str(render_nested(env, &e.content, &locals)))
                }
                None => Ok(JsValue::Str(String::new())),
            }
        }
        // getchar/getChara(name?):按字段名返回角色信息(name/description/personality/scenario/
        // avatar/mes_example/first_mes);无角色上下文或无匹配字段 → ""
        Builtin::GetChara => {
            let Some(c) = env.ctx.character else {
                return Ok(JsValue::Str(String::new()));
            };
            let name = arg_str(0).to_lowercase();
            let key = name.trim();
            let value = match key {
                "" | "name" | "chara_name" => JsValue::Str(c.name.clone()),
                "description" | "desc" => JsValue::Str(c.description.clone()),
                "personality" => JsValue::Str(c.personality.clone()),
                "scenario" => JsValue::Str(c.scenario.clone()),
                "avatar" | "avatar_url" => JsValue::Str(c.avatar_url.clone().unwrap_or_default()),
                "mes_example" | "example" => JsValue::Str(c.mes_example.clone()),
                "first_mes" | "first_message" => JsValue::Str(c.first_mes.clone()),
                // 未知字段:返回空字符串(保持「查无 → 空值」容错语义,不输出 undefined)
                _ => JsValue::Str(String::new()),
            };
            Ok(value)
        }
        // getpreset/getPresetPrompt(name?):按名称(大小写不敏感)查提示词预设楼层,嵌套渲染
        Builtin::GetPreset => {
            let name = arg_str(0);
            let presets = env.ctx.preset_prompts.unwrap_or(&[]);
            match presets.iter().find(|p| p.name.eq_ignore_ascii_case(&name)) {
                Some(p) => Ok(JsValue::Str(render_nested(env, &p.content, &[]))),
                None => Ok(JsValue::Str(String::new())),
            }
        }
        // getqr/getQuickReply(name[, label]):按名称(+标签,均大小写不敏感)查快速回复,嵌套渲染
        Builtin::GetQuickReply => {
            let name = arg_str(0);
            let label = arg_str(1);
            let qrs = env.ctx.quick_replies.unwrap_or(&[]);
            let found = qrs.iter().find(|q| {
                q.name.eq_ignore_ascii_case(&name)
                    && (label.is_empty() || q.label.eq_ignore_ascii_case(&label))
            });
            match found {
                Some(q) => Ok(JsValue::Str(render_nested(env, &q.content, &[]))),
                None => Ok(JsValue::Str(String::new())),
            }
        }
        // getChatMessage(idx[, role]):按索引取消息内容(负数从尾数,-1 = 最新);
        // 可选 role(user/assistant/system)过滤;无匹配 → ""
        Builtin::GetChatMessage => {
            let history = env.ctx.history.unwrap_or(&[]);
            let idx = match &arg(0) {
                JsValue::Num(n) => *n as isize,
                _ => -1,
            };
            let role = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => js_to_string(v),
                _ => String::new(),
            };
            Ok(JsValue::Str(super::exec_ext::get_chat_message(
                history, idx, &role,
            )))
        }
        // getChatMessages(...):返回历史消息对象数组({role, content})
        Builtin::GetChatMessages => {
            let history = env.ctx.history.unwrap_or(&[]);
            let msgs: Vec<JsValue> = history
                .iter()
                .map(|m| {
                    JsValue::Obj(vec![
                        ("role".into(), JsValue::Str(m.role.clone())),
                        ("content".into(), JsValue::Str(m.content.clone())),
                    ])
                })
                .collect();
            Ok(JsValue::Arr(msgs))
        }
        // injectPrompt(key, prompt, opts_or_order?, sticky?, uid?):
        // 登记到渲染上下文注入清单(保留 position/depth/role/order)，返回空字符串
        Builtin::InjectPrompt => super::builtins_ext::handle_inject_prompt(env, args),
        // getPromptsInjected(key?):返回已登记注入的 JSON 数组字符串(key/prompt/order/position/depth/role);
        // 无登记返回空字符串
        Builtin::GetPromptsInjected => {
            let key = match args.first() {
                Some(v) if !matches!(v, JsValue::Undefined) => js_to_string(v),
                _ => String::new(),
            };
            let list: Vec<Value> = env
                .ctx
                .injected
                .iter()
                .filter(|p| key.is_empty() || p.key == key)
                .map(|p| {
                    serde_json::json!({
                        "key": p.key,
                        "prompt": p.prompt,
                        "order": p.order,
                        "position": p.position,
                        "depth": p.depth,
                        "role": p.role,
                    })
                })
                .collect();
            if list.is_empty() {
                Ok(JsValue::Str(String::new()))
            } else {
                Ok(JsValue::Str(
                    serde_json::to_string(&list).unwrap_or_default(),
                ))
            }
        }
        // hasPromptsInjected(key?):是否有已登记的注入(key 过滤可选)
        Builtin::HasPromptsInjected => {
            let key = arg_str(0);
            Ok(JsValue::Bool(
                env.ctx
                    .injected
                    .iter()
                    .any(|p| key.is_empty() || p.key == key),
            ))
        }
        // parseJSON(text):宽松解析,成功返回解析值,失败原样返回字符串
        Builtin::ParseJSON => {
            let s = arg_str(0);
            match serde_json::from_str::<serde_json::Value>(&s) {
                Ok(v) => Ok(value_to_js(&v)),
                // 宽松语义:解析失败不报错,返回原字符串
                Err(_) => Ok(JsValue::Str(s)),
            }
        }
        // jsonPatch(target, patches):接入真实 RFC 6902 补丁引擎
        Builtin::JsonPatch => super::builtins_ext::handle_json_patch(args),
        // evalTemplate(content):嵌套渲染(与 getwi/getqr/getpreset 同一深度受控通道,
        // 共享渲染上下文;嵌套登记的注入清单合并回父级)。深度超限或出错返回原文。
        Builtin::EvalTemplate => Ok(JsValue::Str(render_nested(env, &arg_str(0), &[]))),
        // print(...args):全部参数追加到输出缓冲(与 __kedai_out__ 语义一致)
        Builtin::Print => {
            for a in args {
                env.out.push_str(&js_to_string(a));
            }
            Ok(JsValue::Undefined)
        }
        // incvar(path)/decvar(path):变量自增/自减(路径不存在按 0 起步)
        Builtin::IncVar => {
            env.vars.add_js(&arg_str(0), 1.0);
            Ok(JsValue::Undefined)
        }
        Builtin::DecVar => {
            env.vars.add_js(&arg_str(0), -1.0);
            Ok(JsValue::Undefined)
        }
        // ===== 计划二 · 7 作用域变量 builtin =====
        // 读:scopes 上下文存在时按作用域取值(缺失回退链 + { defaults } 兜底)
        Builtin::GetGlobalVar => Ok(super::exec_ext::apply_getvar_default(
            scoped_get(env, Scope::Global, &arg_str(0))?,
            args.get(1),
        )),
        Builtin::GetMessageVar => Ok(super::exec_ext::apply_getvar_default(
            scoped_get(env, Scope::Message, &arg_str(0))?,
            args.get(1),
        )),
        Builtin::GetCharacterVar => Ok(super::exec_ext::apply_getvar_default(
            scoped_get(env, Scope::Character, &arg_str(0))?,
            args.get(1),
        )),
        Builtin::GetPresetVar => Ok(super::exec_ext::apply_getvar_default(
            scoped_get(env, Scope::Preset, &arg_str(0))?,
            args.get(1),
        )),
        // 写:setGlobalVar → global;setLocalVar → chat 树;setMessageVar → message 作用域
        Builtin::SetGlobalVar => scoped_set(env, Scope::Global, &arg_str(0), arg(1)),
        Builtin::SetLocalVar => scoped_set(env, Scope::Chat, &arg_str(0), arg(1)),
        Builtin::SetMessageVar => scoped_set(env, Scope::Message, &arg_str(0), arg(1)),
        Builtin::ObjKeys => {
            let v = arg(0);
            match v {
                JsValue::Obj(fields) => Ok(JsValue::Arr(
                    fields
                        .iter()
                        .map(|(k, _)| JsValue::Str(k.clone()))
                        .collect(),
                )),
                _ => Ok(JsValue::Arr(Vec::new())),
            }
        }
        Builtin::ObjValues => {
            let v = arg(0);
            match v {
                JsValue::Obj(fields) => Ok(JsValue::Arr(
                    fields.iter().map(|(_, val)| val.clone()).collect(),
                )),
                _ => Ok(JsValue::Arr(Vec::new())),
            }
        }
        Builtin::ObjEntries => {
            let v = arg(0);
            match v {
                JsValue::Obj(fields) => Ok(JsValue::Arr(
                    fields
                        .iter()
                        .map(|(k, val)| JsValue::Arr(vec![JsValue::Str(k.clone()), val.clone()]))
                        .collect(),
                )),
                _ => Ok(JsValue::Arr(Vec::new())),
            }
        }
        Builtin::JsonStringify => Ok(JsValue::Str(super::exec_ext::json_stringify(
            &arg(0),
            args.get(2),
        ))),
        Builtin::JsonParse => {
            let s = arg_str(0);
            match serde_json::from_str::<serde_json::Value>(&s) {
                Ok(v) => Ok(value_to_js(&v)),
                Err(_) => Ok(JsValue::Undefined),
            }
        }
        other => super::exec_ext::call_ext_builtin(env, other, recv, args),
    }
}

/// 作用域读取 builtin 公共实现(计划二):scopes 上下文存在时按作用域取值,
/// 缺失回退链(ScopeVars::read_scope);均未命中再以 env.vars(实时 chat 树)兜底——
/// 保证渲染回合内 @@var/EJS 写入的树值实时可读。None 回退旧行为(直接读变量树)。
fn scoped_get(env: &mut Env<'_, '_>, scope: Scope, path: &str) -> Result<JsValue, String> {
    match env.ctx.scopes.as_deref() {
        Some(sv) => match sv.read_scope(scope, path) {
            Some(v) => Ok(value_to_js(&v)),
            None => Ok(env.vars.get_js(path)),
        },
        None => Ok(env.vars.get_js(path)),
    }
}

/// 作用域写入 builtin 公共实现(计划二):scopes 上下文存在时写目标作用域;
/// None 回退旧行为(直接写变量树)。
fn scoped_set(
    env: &mut Env<'_, '_>,
    scope: Scope,
    path: &str,
    value: JsValue,
) -> Result<JsValue, String> {
    match env.ctx.scopes.as_mut() {
        Some(sv) => {
            sv.write(scope, path, js_to_json(&value));
            Ok(JsValue::Undefined)
        }
        None => {
            env.vars.set_js(path, value);
            Ok(JsValue::Undefined)
        }
    }
}

#[cfg(test)]
#[path = "exec_tests.rs"]
mod tests;
