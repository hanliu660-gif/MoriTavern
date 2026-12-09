// 表达式求值:eval_expr(含短路/赋值/自增自减/字面量/函数调用分发)与
// binary_eval/strict_eq/read_target/write_target。函数调用经 exec.rs 的 call 分发。
use super::ast::*;
use super::env::*;
use super::exec::call_mut_args;
use super::value::*;

pub(super) fn eval_expr(env: &mut Env, expr: &Expr) -> Result<JsValue, String> {
    match expr {
        Expr::Literal(v) => Ok(v.clone()),
        Expr::Ident(name) => Ok(env.lookup(name).unwrap_or(JsValue::Undefined)),
        Expr::Member {
            obj,
            prop,
            optional,
        } => {
            let recv = eval_expr(env, obj)?;
            if *optional && matches!(recv, JsValue::Null | JsValue::Undefined) {
                return Ok(JsValue::Undefined);
            }
            Ok(get_prop(&recv, prop))
        }
        Expr::Index { obj, idx, optional } => {
            let recv = eval_expr(env, obj)?;
            if *optional && matches!(recv, JsValue::Null | JsValue::Undefined) {
                return Ok(JsValue::Undefined);
            }
            let key = eval_expr(env, idx)?;
            match (recv, key) {
                (JsValue::Arr(items), JsValue::Num(n)) => {
                    let i = n as usize;
                    Ok(items.get(i).cloned().unwrap_or(JsValue::Undefined))
                }
                (JsValue::Arr(items), JsValue::Str(s)) => {
                    let i = s.parse::<usize>().unwrap_or(usize::MAX);
                    Ok(items.get(i).cloned().unwrap_or(JsValue::Undefined))
                }
                (JsValue::Obj(fields), k) => {
                    let key = js_to_string(&k);
                    Ok(fields
                        .iter()
                        .find(|(kk, _)| kk == &key)
                        .map(|(_, v)| v.clone())
                        .unwrap_or(JsValue::Undefined))
                }
                _ => Ok(JsValue::Undefined),
            }
        }
        Expr::Call { callee, args } => {
            let mut args_val = Vec::with_capacity(args.len());
            for a in args {
                args_val.push(eval_expr(env, a)?);
            }
            let ref_arg_mask: Vec<bool> = args_val
                .iter()
                .map(|v| matches!(v, JsValue::Obj(_) | JsValue::Arr(_)))
                .collect();
            let writeback_args = |env: &mut Env, f: &JsValue, vals: &[JsValue]| {
                if matches!(f, JsValue::Fn(_)) {
                    for ((expr, val), was_ref) in
                        args.iter().zip(vals.iter()).zip(ref_arg_mask.iter())
                    {
                        if *was_ref {
                            if let Ok(target) = expr_to_assign_target(expr) {
                                let _ = write_target(env, &target, val.clone());
                            }
                        }
                    }
                } else if matches!(
                    f,
                    JsValue::Builtin(
                        Builtin::JsonPatch
                            | Builtin::LodashSet
                            | Builtin::LodashUnset
                            | Builtin::LodashMerge
                            | Builtin::LodashAssign
                    )
                ) {
                    if let (Some(expr), Some(val)) = (args.first(), vals.first()) {
                        if let Ok(target) = expr_to_assign_target(expr) {
                            let _ = write_target(env, &target, val.clone());
                        }
                    }
                }
            };
            // 方法调用:保留接收者；数组 push/pop/sort 原地回写到变量绑定
            match callee.as_ref() {
                Expr::Member { obj, prop, .. } => {
                    let recv = eval_expr(env, obj)?;
                    if let JsValue::Arr(mut items) = recv.clone() {
                        if prop == "pop" {
                            let popped = items.pop().unwrap_or(JsValue::Undefined);
                            if let Ok(target) = expr_to_assign_target(obj) {
                                let _ = write_target(env, &target, JsValue::Arr(items));
                            }
                            return Ok(popped);
                        }
                    }
                    let f = get_prop(&recv, prop);
                    let res = call_mut_args(env, &f, Some(&recv), &mut args_val)?;
                    writeback_args(env, &f, &args_val);
                    if matches!(recv, JsValue::Arr(_)) && prop == "push" {
                        if let Ok(target) = expr_to_assign_target(obj) {
                            let _ = write_target(env, &target, res.clone());
                        }
                        if let JsValue::Arr(items) = &res {
                            return Ok(JsValue::Num(items.len() as f64));
                        }
                    } else if matches!(recv, JsValue::Arr(_)) && prop == "sort" {
                        if let Ok(target) = expr_to_assign_target(obj) {
                            let _ = write_target(env, &target, res.clone());
                        }
                    }
                    Ok(res)
                }
                Expr::Index { obj, idx, .. } => {
                    let recv = eval_expr(env, obj)?;
                    let key = eval_expr(env, idx)?;
                    let key_s = js_to_string(&key);
                    if let JsValue::Arr(mut items) = recv.clone() {
                        if key_s == "pop" {
                            let popped = items.pop().unwrap_or(JsValue::Undefined);
                            if let Ok(target) = expr_to_assign_target(obj) {
                                let _ = write_target(env, &target, JsValue::Arr(items));
                            }
                            return Ok(popped);
                        }
                    }
                    let f = get_prop(&recv, &key_s);
                    let res = call_mut_args(env, &f, Some(&recv), &mut args_val)?;
                    writeback_args(env, &f, &args_val);
                    if matches!(recv, JsValue::Arr(_)) && key_s == "push" {
                        if let Ok(target) = expr_to_assign_target(obj) {
                            let _ = write_target(env, &target, res.clone());
                        }
                        if let JsValue::Arr(items) = &res {
                            return Ok(JsValue::Num(items.len() as f64));
                        }
                    }
                    Ok(res)
                }
                _ => {
                    let f = eval_expr(env, callee)?;
                    let res = call_mut_args(env, &f, None, &mut args_val)?;
                    writeback_args(env, &f, &args_val);
                    Ok(res)
                }
            }
        }
        Expr::Unary { op, expr } => {
            if matches!(op, UnOp::Typeof) {
                let v = match expr.as_ref() {
                    Expr::Ident(name) => env.lookup(name).unwrap_or(JsValue::Undefined),
                    _ => eval_expr(env, expr)?,
                };
                let t = match v {
                    JsValue::Undefined => "undefined",
                    JsValue::Bool(_) => "boolean",
                    JsValue::Num(_) => "number",
                    JsValue::Str(_) => "string",
                    JsValue::Null
                    | JsValue::Arr(_)
                    | JsValue::Obj(_)
                    | JsValue::Regex(..)
                    | JsValue::Date(_)
                    | JsValue::Set(_)
                    | JsValue::Map(_) => "object",
                    JsValue::Fn(_) | JsValue::Builtin(_) | JsValue::Method(..) => "function",
                };
                return Ok(JsValue::Str(t.to_string()));
            }
            if matches!(op, UnOp::Delete) {
                return delete_expr(env, expr);
            }
            let v = eval_expr(env, expr)?;
            match op {
                UnOp::Not => Ok(JsValue::Bool(!truthy(&v))),
                UnOp::Neg => Ok(JsValue::Num(-js_to_num(&v))),
                UnOp::Pos => Ok(JsValue::Num(js_to_num(&v))),
                UnOp::Await => Ok(v),
                UnOp::Typeof | UnOp::Delete => unreachable!(),
            }
        }
        Expr::Binary { op, left, right } => {
            let l = eval_expr(env, left)?;
            // 短路
            match op {
                BinOp::And => {
                    if !truthy(&l) {
                        return Ok(l);
                    }
                    return eval_expr(env, right);
                }
                BinOp::Or => {
                    if truthy(&l) {
                        return Ok(l);
                    }
                    return eval_expr(env, right);
                }
                BinOp::Nullish => {
                    if !matches!(l, JsValue::Null | JsValue::Undefined) {
                        return Ok(l);
                    }
                    return eval_expr(env, right);
                }
                _ => {}
            }
            let r = eval_expr(env, right)?;
            Ok(binary_eval(*op, l, r))
        }
        Expr::Ternary { cond, then, els } => {
            if truthy(&eval_expr(env, cond)?) {
                eval_expr(env, then)
            } else {
                eval_expr(env, els)
            }
        }
        Expr::Assign { target, op, value } => {
            let v = eval_expr(env, value)?;
            let v = match op {
                AssignOp::Set => v,
                AssignOp::Add => {
                    let cur = read_target(env, target)?;
                    binary_eval(BinOp::Add, cur, v.clone())
                }
                AssignOp::Sub => {
                    let cur = read_target(env, target)?;
                    binary_eval(BinOp::Sub, cur, v.clone())
                }
                AssignOp::Mul => {
                    let cur = read_target(env, target)?;
                    binary_eval(BinOp::Mul, cur, v.clone())
                }
                AssignOp::Div => {
                    let cur = read_target(env, target)?;
                    binary_eval(BinOp::Div, cur, v.clone())
                }
            };
            write_target(env, target, v.clone())?;
            Ok(v)
        }
        Expr::Update { target, op, prefix } => {
            let old = read_target(env, target)?;
            let old_n = js_to_num(&old);
            let new_n = if matches!(op, UpdateOp::Inc) {
                old_n + 1.0
            } else {
                old_n - 1.0
            };
            write_target(env, target, JsValue::Num(new_n))?;
            if *prefix {
                Ok(JsValue::Num(new_n))
            } else {
                Ok(JsValue::Num(old_n))
            }
        }
        Expr::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    ArrayItem::Expr(e) => out.push(eval_expr(env, e)?),
                    ArrayItem::Spread(e) => match eval_expr(env, e)? {
                        JsValue::Arr(xs) => out.extend(xs),
                        JsValue::Set(s) => out.extend(s.borrow().iter().cloned()),
                        JsValue::Map(m) => out.extend(
                            m.borrow()
                                .iter()
                                .map(|(k, v)| JsValue::Arr(vec![k.clone(), v.clone()])),
                        ),
                        JsValue::Str(s) => {
                            out.extend(s.chars().map(|c| JsValue::Str(c.to_string())))
                        }
                        _ => {}
                    },
                }
            }
            Ok(JsValue::Arr(out))
        }
        Expr::Object(fields) => {
            let mut out: Vec<(String, JsValue)> = Vec::with_capacity(fields.len());
            let mut insert_or_replace = |k: String, v: JsValue| {
                if let Some((_, existing)) = out.iter_mut().find(|(ek, _)| ek == &k) {
                    *existing = v;
                } else {
                    out.push((k, v));
                }
            };
            for item in fields {
                match item {
                    ObjectItem::Field(k, e) => insert_or_replace(k.clone(), eval_expr(env, e)?),
                    ObjectItem::Spread(e) => {
                        if let JsValue::Obj(src) = eval_expr(env, e)? {
                            for (k, v) in src {
                                insert_or_replace(k, v);
                            }
                        }
                    }
                }
            }
            Ok(JsValue::Obj(out))
        }
        Expr::Func { name, params, body } => Ok(JsValue::Fn(JsFn {
            name: name.clone(),
            params: params.clone(),
            body: body.clone(),
            captured: env.capture(),
        })),
        Expr::Template(items) => {
            let mut out = String::new();
            for i in items {
                let v = eval_expr(env, i)?;
                out.push_str(&js_to_string(&v));
            }
            Ok(JsValue::Str(out))
        }
    }
}

fn binary_eval(op: BinOp, l: JsValue, r: JsValue) -> JsValue {
    match op {
        BinOp::Eq => JsValue::Bool(loose_eq(&l, &r)),
        BinOp::NotEq => JsValue::Bool(!loose_eq(&l, &r)),
        BinOp::StrictEq => JsValue::Bool(strict_eq(&l, &r)),
        BinOp::StrictNotEq => JsValue::Bool(!strict_eq(&l, &r)),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => JsValue::Bool(compare(op, &l, &r)),
        BinOp::Add => {
            // JS:+ 任一字符串 → 拼接
            if matches!(l, JsValue::Str(_)) || matches!(r, JsValue::Str(_)) {
                JsValue::Str(format!("{}{}", js_to_string(&l), js_to_string(&r)))
            } else {
                JsValue::Num(js_to_num(&l) + js_to_num(&r))
            }
        }
        BinOp::Sub => JsValue::Num(js_to_num(&l) - js_to_num(&r)),
        BinOp::Mul => JsValue::Num(js_to_num(&l) * js_to_num(&r)),
        BinOp::Div => JsValue::Num(js_to_num(&l) / js_to_num(&r)),
        BinOp::Mod => JsValue::Num(js_to_num(&l) % js_to_num(&r)),
        BinOp::And | BinOp::Or | BinOp::Nullish => unreachable!("短路已在上层处理"),
    }
}

pub(super) fn strict_eq(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Num(x), JsValue::Num(y)) => x == y,
        (JsValue::Str(x), JsValue::Str(y)) => x == y,
        (JsValue::Bool(x), JsValue::Bool(y)) => x == y,
        (JsValue::Null, JsValue::Null) => true,
        (JsValue::Undefined, JsValue::Undefined) => true,
        (JsValue::Date(x), JsValue::Date(y)) => x == y,
        (JsValue::Arr(_) | JsValue::Obj(_), JsValue::Arr(_) | JsValue::Obj(_)) => {
            js_to_json(a) == js_to_json(b)
        }
        _ => false,
    }
}

fn read_target(env: &mut Env, target: &AssignTarget) -> Result<JsValue, String> {
    match target {
        AssignTarget::Ident(name) => Ok(env.lookup(name).unwrap_or(JsValue::Undefined)),
        AssignTarget::Member(obj, prop) => {
            let recv = eval_expr(env, obj)?;
            Ok(get_prop(&recv, prop))
        }
        AssignTarget::Index(obj, idx) => {
            let recv = eval_expr(env, obj)?;
            let key = eval_expr(env, idx)?;
            match recv {
                JsValue::Arr(items) => {
                    let i = js_to_num(&key) as usize;
                    Ok(items.get(i).cloned().unwrap_or(JsValue::Undefined))
                }
                JsValue::Obj(fields) => {
                    let k = js_to_string(&key);
                    Ok(fields
                        .iter()
                        .find(|(kk, _)| kk == &k)
                        .map(|(_, v)| v.clone())
                        .unwrap_or(JsValue::Undefined))
                }
                _ => Ok(JsValue::Undefined),
            }
        }
    }
}

fn expr_to_assign_target(e: &Expr) -> Result<AssignTarget, String> {
    match e {
        Expr::Ident(n) => Ok(AssignTarget::Ident(n.clone())),
        Expr::Member { obj, prop, .. } => Ok(AssignTarget::Member(obj.clone(), prop.clone())),
        Expr::Index { obj, idx, .. } => Ok(AssignTarget::Index(obj.clone(), idx.clone())),
        _ => Err("目标不可回写".into()),
    }
}

fn delete_expr(env: &mut Env, expr: &Expr) -> Result<JsValue, String> {
    match expr {
        Expr::Member { obj, prop, .. } => {
            let mut recv = eval_expr(env, obj)?;
            if let JsValue::Obj(ref mut fields) = recv {
                fields.retain(|(k, _)| k != prop);
                if let Ok(target) = expr_to_assign_target(obj) {
                    let _ = write_target(env, &target, recv);
                }
            }
            Ok(JsValue::Bool(true))
        }
        Expr::Index { obj, idx, .. } => {
            let mut recv = eval_expr(env, obj)?;
            let key = js_to_string(&eval_expr(env, idx)?);
            if let JsValue::Obj(ref mut fields) = recv {
                fields.retain(|(k, _)| k != &key);
                if let Ok(target) = expr_to_assign_target(obj) {
                    let _ = write_target(env, &target, recv);
                }
            }
            Ok(JsValue::Bool(true))
        }
        _ => Ok(JsValue::Bool(true)),
    }
}

fn write_target(env: &mut Env, target: &AssignTarget, value: JsValue) -> Result<(), String> {
    match target {
        AssignTarget::Ident(name) => {
            env.assign(name, value);
            Ok(())
        }
        AssignTarget::Member(obj, prop) => {
            let mut recv = eval_expr(env, obj)?;
            set_prop(&mut recv, prop, value)?;
            if let Ok(parent_target) = expr_to_assign_target(obj) {
                write_target(env, &parent_target, recv)?;
            }
            Ok(())
        }
        AssignTarget::Index(obj, idx) => {
            let mut recv = eval_expr(env, obj)?;
            let key = eval_expr(env, idx)?;
            let k = js_to_string(&key);
            match &mut recv {
                JsValue::Arr(items) => {
                    if let Ok(i) = k.parse::<usize>() {
                        if items.len() <= i {
                            items.resize(i + 1, JsValue::Undefined);
                        }
                        items[i] = value;
                    }
                }
                JsValue::Obj(fields) => {
                    if let Some((_, v)) = fields.iter_mut().find(|(kk, _)| kk == &k) {
                        *v = value;
                    } else {
                        fields.push((k, value));
                    }
                }
                _ => {}
            }
            if let Ok(parent_target) = expr_to_assign_target(obj) {
                write_target(env, &parent_target, recv)?;
            }
            Ok(())
        }
    }
}
