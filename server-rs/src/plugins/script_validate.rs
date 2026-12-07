use super::script_eval::{parse_assign, split_statements, split_terminator};

/// 允许的全局函数(白名单;与 `eval_call` 的 match 清单一致)
const ALLOWED_GLOBAL_FNS: &[&str] = &[
    "JSON.stringify",
    "JSON.parse",
    "String",
    "Number",
    "Math.max",
    "Math.min",
    "Math.floor",
    "Math.ceil",
    "Math.round",
];
/// 允许的字符串/数组方法(白名单;与 `apply_method` 一致)
const ALLOWED_METHODS: &[&str] = &["toUpperCase", "toLowerCase", "includes", "trim", "replace"];

/// 加载期脚本语法校验(PLGM 1.2,2026-10-07):**纯解析,不执行**。
///
/// 只做结构校验:语句形态(中间 `ident = 表达式`、末句 `return`/`result =`)、
/// 词法配平(引号/括号)、函数与方法名白名单、表达式非空。取值期问题(缺失参数、
/// 下标越界、类型不符)不在此拦截——由求值期显式报错。
///
/// 与求值器共享 `split_statements` 词法助手(同一份切分即无两套语法漂移);
/// 表达式级检查刻意保守(允收从严:宁可求值期再报,不误杀合法脚本)。
pub fn validate_script(script: &str) -> Result<(), String> {
    let stmts = split_statements(script)?;
    let Some((last, init)) = stmts.split_last() else {
        return Err("脚本为空:末句须为 `return <表达式>` 或 `result = <表达式>`".into());
    };
    for stmt in init {
        let (name, expr) = parse_assign(stmt)
            .ok_or_else(|| format!("语句须为 `变量 = 表达式` 赋值形式: {stmt}"))?;
        if name == "args" {
            return Err("不允许给 args 赋值(args 为入参命名空间)".into());
        }
        check_expr_shape(expr)?;
    }
    let (_, expr) = split_terminator(last)?;
    check_expr_shape(expr)
}

/// 表达式结构检查(保守;见 [`validate_script`] 的口径说明)
fn check_expr_shape(expr: &str) -> Result<(), String> {
    let t = expr.trim();
    if t.is_empty() {
        return Err("空表达式".into());
    }
    // 词法配平(与 split_statements 同口径,但这里是单个表达式片段)
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in t.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    if quote.is_some() {
        return Err(format!("字符串引号未闭合: {t}"));
    }
    if depth != 0 {
        return Err(format!("括号不配平: {t}"));
    }
    // 函数/方法调用名白名单:扫描 `名(`(含点路径,跳过引号内容与分组左括号)
    let bytes = t.as_bytes();
    let mut quote: Option<char> = None;
    for (i, c) in t.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            quote = Some(c);
            continue;
        }
        if c != '(' {
            continue;
        }
        // 向前读点名路径(字母/数字/下划线/点);前面不是标识符则是分组/列表左括号,跳过
        let mut start = i;
        while start > 0 {
            let pc = bytes[start - 1] as char;
            if pc.is_ascii_alphanumeric() || pc == '_' || pc == '.' {
                start -= 1;
            } else {
                break;
            }
        }
        if start == i {
            continue;
        }
        let full = &t[start..i];
        if is_allowed_callable(full) {
            continue;
        }
        return Err(format!(
            "不支持的函数/方法 `{full}`(加载期校验)。可用:JSON.stringify/parse、String、Number、Math.max/min/floor/ceil/round、字符串方法(toUpperCase/toLowerCase/includes/trim/replace)"
        ));
    }
    Ok(())
}

/// 调用名是否在白名单内(全局函数全名匹配;或末段为允许的方法名)
fn is_allowed_callable(full: &str) -> bool {
    let name = full.trim_start_matches('.');
    if ALLOWED_GLOBAL_FNS.contains(&name) {
        return true;
    }
    name.rsplit('.')
        .next()
        .is_some_and(|m| ALLOWED_METHODS.contains(&m))
}
