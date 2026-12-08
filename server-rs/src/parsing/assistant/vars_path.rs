// 酒馆助手路径工具与变更叶子 diff(L1 老层 · parsing/assistant):
// 从 vars.rs 拆出以遵守 check-file-size 上限,负责:
//   - RFC 6901 JSON Pointer 转义/反转义与无损分段(保护键名中的 `.`/`/`/`~`)
//   - 点分 + lodash bracket 路径解析(`NPC["Dr. Smith"].hp` / `items[0].name`)
//   - 深度值相等判定(`json_values_equal`,兼容整数与等值浮点)与 `compute_delta_data`
use serde_json::{json, Map, Value};

/// RFC 6901 JSON Pointer 单段转义:`~` → `~0`,`/` → `~1`。
pub fn escape_json_pointer_segment(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}

/// RFC 6901 JSON Pointer 单段反转义:`~1` → `/`,`~0` → `~`(顺序不可互换)。
pub fn unescape_json_pointer_segment(seg: &str) -> String {
    seg.replace("~1", "/").replace("~0", "~")
}

/// 将路径段无损编码为 RFC 6901 JSON Pointer(`/seg1/seg2`),保留含 `.`/`/`/`~` 的字面键名。
pub fn format_json_pointer(segs: &[String]) -> String {
    if segs.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for s in segs {
        out.push('/');
        out.push_str(&escape_json_pointer_segment(s));
    }
    out
}

/// 判定非 `/` 开头路径是否在引号/方括号之外含 `/`(用于区分裸斜杠路径与 bracket 内的字面斜杠)。
fn has_unquoted_slash(s: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut esc = false;
    let mut in_bracket = false;
    for ch in s.chars() {
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '[' => in_bracket = true,
            ']' => in_bracket = false,
            '/' if !in_bracket => return true,
            _ => {}
        }
    }
    false
}

/// 解析点分 + 可选 lodash bracket 路径(`NPC["Dr. Smith"].hp` / `items[0].name` / `a.b.c`)。
fn parse_dot_bracket_path(p: &str) -> Vec<String> {
    let chars: Vec<char> = p.chars().collect();
    let mut segs = Vec::new();
    let mut cur = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '.' => {
                if !cur.trim().is_empty() {
                    segs.push(cur.trim().to_string());
                }
                cur.clear();
                i += 1;
            }
            '[' => {
                if !cur.trim().is_empty() {
                    segs.push(cur.trim().to_string());
                }
                cur.clear();
                i += 1;
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                    let q = chars[i];
                    i += 1;
                    let mut quoted = String::new();
                    let mut esc = false;
                    while i < chars.len() {
                        let c = chars[i];
                        i += 1;
                        if esc {
                            quoted.push(c);
                            esc = false;
                        } else if c == '\\' {
                            esc = true;
                        } else if c == q {
                            break;
                        } else {
                            quoted.push(c);
                        }
                    }
                    while i < chars.len() && chars[i] != ']' {
                        i += 1;
                    }
                    if i < chars.len() && chars[i] == ']' {
                        i += 1;
                    }
                    if !quoted.is_empty() {
                        segs.push(quoted);
                    }
                } else {
                    let mut raw = String::new();
                    while i < chars.len() && chars[i] != ']' {
                        raw.push(chars[i]);
                        i += 1;
                    }
                    if i < chars.len() && chars[i] == ']' {
                        i += 1;
                    }
                    let t = raw.trim();
                    if !t.is_empty() {
                        segs.push(t.to_string());
                    }
                }
            }
            c => {
                cur.push(c);
                i += 1;
            }
        }
    }
    if !cur.trim().is_empty() {
        segs.push(cur.trim().to_string());
    }
    segs
}

/// 拆分变量路径:剥 stat_data 前缀;支持 RFC 6901 JSON Pointer(`/NPC/Dr. Smith/hp`、`/Dr. Smith`、
/// `/a~1b/c~0d`)与点分/bracket 路径(`NPC["Dr. Smith"].hp` / `a.b.c`)。
/// JSON Pointer(以 `/` 开头或含裸 `/`)严格按 `/` 切分并逐段还原 `~1` → `/`、`~0` → `~`,
/// 绝不做有损点拆分(避免 `Dr. Smith` 被误拆为 `Dr` 与 `Smith`)。
/// 危险段(__proto__/constructor/prototype)被过滤,与前端 pathGet/pathSet 语义一致。
pub fn split_path(path: &str) -> Vec<String> {
    let mut p = path.trim();
    if p.is_empty() || p == "stat_data" || p == "/stat_data" {
        return Vec::new();
    }
    let safe = |s: &str| {
        let t = s.trim();
        !t.is_empty() && !matches!(t, "__proto__" | "constructor" | "prototype")
    };
    let is_json_pointer = p.starts_with('/') || has_unquoted_slash(p);
    if is_json_pointer {
        let stripped = p.trim_start_matches('/');
        if stripped.is_empty() {
            return Vec::new();
        }
        let mut segs: Vec<String> = stripped
            .split('/')
            .map(|s| unescape_json_pointer_segment(s.trim()))
            .filter(|s| safe(s))
            .collect();
        if segs.first().map(String::as_str) == Some("stat_data") {
            segs.remove(0);
        }
        return segs;
    }
    if let Some(rest) = p.strip_prefix("stat_data.") {
        p = rest;
    } else if p.starts_with("stat_data[") {
        p = &p["stat_data".len()..];
    }
    let p = p.trim_start_matches('.');
    if p.is_empty() {
        return Vec::new();
    }
    if p.contains('[') {
        parse_dot_bracket_path(p)
            .into_iter()
            .filter(|s| safe(s))
            .collect()
    } else {
        p.split('.')
            .map(|s| s.trim().to_string())
            .filter(|s| safe(s))
            .collect()
    }
}

/// 递归比较两个 JSON 值是否语义相等(兼容整数 `10` 与等值浮点 `10.0`)。
pub(super) fn json_values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => match (na.as_f64(), nb.as_f64()) {
            (Some(fa), Some(fb)) => fa == fb,
            _ => na == nb,
        },
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len()
                && aa
                    .iter()
                    .zip(ab.iter())
                    .all(|(x, y)| json_values_equal(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, va)| ob.get(k).is_some_and(|vb| json_values_equal(va, vb)))
        }
        _ => a == b,
    }
}

fn is_vwd_tuple(v: &Value) -> bool {
    matches!(v, Value::Array(arr) if arr.len() == 2 && arr[1].is_string())
}

fn format_delta_leaf(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            Some(f) => format!("{f}"),
            None => n.to_string(),
        },
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// 计算两棵 `stat_data` 变量树的变更叶子差异,产出 `MvuData.delta_data`:
/// - 未变更的键不出现,无变化时返回 `{}`;
/// - 嵌套对象递归 diff,仅保留实际变更的子树;
/// - 既有叶子变更记录 `"{old}->{new}"`(VWD 二元组 `[val, desc]` 仅值变更时解包首项);
/// - 新增键保留新增值,删除键记录 `"{old}->null"`。
pub fn compute_delta_data(before: &Value, after: &Value) -> Value {
    if json_values_equal(before, after) {
        return json!({});
    }
    match (before, after) {
        (Value::Object(b), Value::Object(a)) => {
            let mut out = Map::new();
            for (k, av) in a {
                match b.get(k) {
                    Some(bv) => {
                        if json_values_equal(bv, av) {
                            continue;
                        }
                        if bv.is_object() && av.is_object() {
                            let child = compute_delta_data(bv, av);
                            if child.as_object().is_some_and(|m| !m.is_empty()) {
                                out.insert(k.clone(), child);
                            }
                        } else if is_vwd_tuple(bv) && is_vwd_tuple(av) {
                            let b0 = &bv[0];
                            let a0 = &av[0];
                            if !json_values_equal(b0, a0) {
                                out.insert(
                                    k.clone(),
                                    Value::String(format!(
                                        "{}->{}",
                                        format_delta_leaf(b0),
                                        format_delta_leaf(a0)
                                    )),
                                );
                            } else {
                                out.insert(
                                    k.clone(),
                                    Value::String(format!(
                                        "{}->{}",
                                        format_delta_leaf(bv),
                                        format_delta_leaf(av)
                                    )),
                                );
                            }
                        } else {
                            out.insert(
                                k.clone(),
                                Value::String(format!(
                                    "{}->{}",
                                    format_delta_leaf(bv),
                                    format_delta_leaf(av)
                                )),
                            );
                        }
                    }
                    None => {
                        out.insert(k.clone(), av.clone());
                    }
                }
            }
            for (k, bv) in b {
                if !a.contains_key(k) {
                    out.insert(
                        k.clone(),
                        Value::String(format!("{}->null", format_delta_leaf(bv))),
                    );
                }
            }
            Value::Object(out)
        }
        (_, Value::Object(_)) => after.clone(),
        _ => Value::String(format!(
            "{}->{}",
            format_delta_leaf(before),
            format_delta_leaf(after)
        )),
    }
}
