// MagVarUpdate 风格文本命令解析(L1 老层 · parsing/assistant):
// 从 patch.rs 拆出以遵守 check-file-size 上限,负责解析:
//   _.set / _.insert / _.assign / _.add / _.remove / _.unset / _.delete
// 支持完整 1/2/3 参数语义与行注释(//) / 块注释(/* */)原因提取。
use super::json5_repair::parse_json_tolerant;
use super::patch::PatchOp;
use super::vars::escape_json_pointer_segment;
use serde_json::Value;

/// 拼接 3 参命令的父路径与子键,保护子键中含 `.` / `/` / `[` 的字面量不被误拆。
fn join_cmd_subpath(base: &str, sub: &str) -> String {
    if sub.is_empty() {
        return base.to_string();
    }
    if base.starts_with('/') {
        let trimmed = base.trim_end_matches('/');
        format!("{trimmed}/{}", escape_json_pointer_segment(sub))
    } else if sub.contains('.') || sub.contains('/') || sub.contains('[') || sub.contains(']') {
        let escaped = sub.replace('\\', "\\\\").replace('"', "\\\"");
        format!("{base}[\"{escaped}\"]")
    } else {
        format!("{base}.{sub}")
    }
}

/// 宽容解析数值增量(支持数字或 "+2" / "-1.5" 数值字符串)
pub(super) fn parse_numeric_delta(v: Option<&Value>) -> Option<f64> {
    let val = v?;
    if let Some(n) = val.as_f64() {
        return n.is_finite().then_some(n);
    }
    if let Some(s) = val.as_str() {
        let t = s.trim();
        if let Ok(n) = t.parse::<f64>() {
            return n.is_finite().then_some(n);
        }
    }
    None
}

/// 解析 MagVarUpdate 风格文本命令(`_.set`/`_.insert`/`_.assign`/`_.delete`/`_.remove`/`_.unset`/`_.add`)。
/// 被 patch.rs 与 initvar.rs([InitVar] 初始变量)复用,故为 pub(super)。
pub(super) fn parse_set_statements(block: &str) -> Vec<PatchOp> {
    let mut ops = Vec::new();
    let re = regex::Regex::new(r"[_.]\s*(set|insert|assign|delete|remove|unset|add)\s*\(")
        .expect("MVU 命令正则为常量,编译必然成功");
    let mut i = 0usize;
    while let Some(cap) = re.captures(&block[i..]) {
        let Some(m) = cap.get(0) else { break };
        let cmd_name = cap
            .get(1)
            .map(|g| g.as_str().to_ascii_lowercase())
            .unwrap_or_else(|| "set".to_string());
        let open_idx = i + m.end() - 1; // '(' 位置
        let Some(close_idx) = scan_balanced(block, open_idx) else {
            break;
        };
        if close_idx <= open_idx {
            i = open_idx + 1;
            continue;
        }
        // 语句结束:到 ; 或行尾;分号后跟 // 注释时吸收到行尾
        let mut stmt_end = close_idx + 1;
        while stmt_end < block.len() && !matches!(block.as_bytes()[stmt_end], b';' | b'\n' | b'\r')
        {
            stmt_end += 1;
        }
        if stmt_end < block.len() && block.as_bytes()[stmt_end] == b';' {
            let mut k = stmt_end + 1;
            while k < block.len() && block.as_bytes()[k].is_ascii_whitespace() {
                k += 1;
            }
            if block[k..].starts_with("//") {
                stmt_end = block[stmt_end..]
                    .find('\n')
                    .map(|idx| idx + stmt_end)
                    .unwrap_or(block.len());
            }
        }
        let body = &block[open_idx..stmt_end];
        if let Some(op) = parse_command_body(&cmd_name, body) {
            ops.push(op);
        }
        i = (stmt_end + 1).min(block.len());
    }
    ops
}

/// 解析单条 MVU 文本命令体,并按命令名与参数个数归一化为 PatchOp:
/// - `_.remove/unset/delete(path)` → Remove(删除该路径)
/// - `_.remove/unset/delete(path, valOrIdx)` → RemoveItem(数组删下标或首个等值元素;对象删键;绝不删整个容器)
/// - `_.remove/unset/delete(path, sub, valOrIdx)` → RemoveItem(path.sub, valOrIdx)
/// - `_.assign/insert(path, val)` → Assign { key_or_index: None }(数组 push;对象深合并;绝不覆盖标量)
/// - `_.assign/insert(path, keyOrIdx, val)` → Assign { key_or_index: Some }(数组 splice/追加;对象赋值键)
/// - `_.add(path, delta)` / `_.add(path, oldOrKey, delta)` → Delta
/// - `_.set(path, newVal)` / `_.set(path, oldVal, newVal)` → Replace
fn parse_command_body(cmd: &str, body: &str) -> Option<PatchOp> {
    let mut code = body.to_string();
    let reason = if let Some(idx) = find_line_comment(&code) {
        let comment = code[idx + 2..]
            .trim()
            .trim_end_matches(';')
            .trim()
            .to_string();
        code.truncate(idx);
        if comment.is_empty() {
            None
        } else {
            Some(comment)
        }
    } else {
        find_block_reason(&code)
    };
    let code = code.trim().trim_end_matches(';').trim();
    let code = if code.starts_with('(') && code.ends_with(')') {
        &code[1..code.len() - 1]
    } else {
        code
    };
    let parts = split_top_level(code);
    match cmd {
        "delete" | "remove" | "unset" => {
            if parts.is_empty() {
                return None;
            }
            let base = strip_quotes(parts[0].trim());
            if base.is_empty() {
                return None;
            }
            if parts.len() == 1 {
                Some(PatchOp::Remove { path: base, reason })
            } else if parts.len() == 2 {
                let target = parse_js_value(&parts[1]);
                Some(PatchOp::RemoveItem {
                    path: base,
                    target,
                    reason,
                })
            } else {
                let sub = strip_quotes(parts[1].trim());
                let path = join_cmd_subpath(&base, &sub);
                let target = parse_js_value(&parts[2]);
                Some(PatchOp::RemoveItem {
                    path,
                    target,
                    reason,
                })
            }
        }
        "add" => {
            if parts.len() < 2 {
                return None;
            }
            let base = strip_quotes(parts[0].trim());
            if base.is_empty() {
                return None;
            }
            if parts.len() == 2 {
                let val = parse_js_value(&parts[1]);
                let n = parse_numeric_delta(Some(&val))?;
                return Some(PatchOp::Delta {
                    path: base,
                    value: n,
                    reason,
                });
            }
            // 3-arg _.add: 兼容 _.add(path, oldNum, delta) 与 _.add(objPath, 'key', delta)
            let delta_val = parse_js_value(&parts[parts.len() - 1]);
            let n = parse_numeric_delta(Some(&delta_val))?;
            let arg2_val = parse_js_value(&parts[1]);
            let path = if arg2_val.is_number() {
                base
            } else {
                let sub = strip_quotes(parts[1].trim());
                join_cmd_subpath(&base, &sub)
            };
            Some(PatchOp::Delta {
                path,
                value: n,
                reason,
            })
        }
        "insert" | "assign" => {
            if parts.len() < 2 {
                return None;
            }
            let base = strip_quotes(parts[0].trim());
            if parts.len() == 2 {
                let val = parse_js_value(&parts[1]);
                if base.is_empty() && !val.is_object() {
                    return None;
                }
                Some(PatchOp::Assign {
                    path: base,
                    key_or_index: None,
                    value: val,
                    reason,
                })
            } else {
                let key_or_index = parse_js_value(&parts[1]);
                let val = parse_js_value(&parts[2]);
                Some(PatchOp::Assign {
                    path: base,
                    key_or_index: Some(key_or_index),
                    value: val,
                    reason,
                })
            }
        }
        // set: 2 参(path, new) 或 3 参(path, old, new)
        _ => {
            if parts.len() < 2 {
                return None;
            }
            let path = strip_quotes(parts[0].trim());
            if path.is_empty() {
                return None;
            }
            let new_v = parse_js_value(&parts[parts.len() - 1]);
            Some(PatchOp::Replace {
                path,
                value: new_v,
                reason,
            })
        }
    }
}

/// 解析 JS 风格字面量:字符串(单/双引号)、数字、布尔、null、对象/数组(含 JSON5 容错);其余按字符串。
/// 字符串分支做转义还原(unescape_js_string),与前端 parseJsValue 一致。
pub(super) fn parse_js_value(raw: &str) -> Value {
    let t = raw.trim();
    if t.starts_with('\'') || t.starts_with('"') {
        return Value::String(unescape_js_string(&strip_quotes(t)));
    }
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return v;
    }
    if t.starts_with('{') || t.starts_with('[') {
        if let Ok(v) = parse_json_tolerant(t) {
            return v;
        }
    }
    Value::String(t.to_string())
}

/// JS 字符串转义还原(移植前端 parseJsString):
/// \' → '、\" → "、\\ → \、\n → 换行、\r → 回车、\t → 制表符;未知转义保留原样。
fn unescape_js_string(s: &str) -> String {
    s.replace("\\'", "'")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
        .replace("\\n", "\n")
        .replace("\\r", "\r")
        .replace("\\t", "\t")
}

/// 块注释内容(移植前端 findBlockReason:提取首个 /* ... */ 的内容并 trim;无或为空返回 None)
pub(super) fn find_block_reason(s: &str) -> Option<String> {
    let start = s.find("/*")?;
    let rest = &s[start + 2..];
    let end = rest.find("*/")?;
    let content = rest[..end].trim();
    if content.is_empty() {
        None
    } else {
        Some(content.to_string())
    }
}

fn strip_quotes(t: &str) -> String {
    let t = t.trim();
    let bytes = t.as_bytes();
    if bytes.len() >= 2 {
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return t[1..t.len() - 1].to_string();
        }
    }
    t.to_string()
}

/// 从 start(指向 '(')扫描到配对 ')' 的索引;未配对返回 None
fn scan_balanced(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = start;
    let mut quote: Option<u8> = None;
    let mut esc = false;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' | b'\'' => quote = Some(c),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// 顶层逗号切分(忽略引号与嵌套结构)
fn split_top_level(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut esc = false;
    let mut cur = String::new();
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c as u8 == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c as u8);
                cur.push(c);
            }
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                cur.push(c);
            }
            ',' if depth == 0 => {
                parts.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts
}

/// 行注释起点(忽略引号内)
fn find_line_comment(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    let mut esc = false;
    for i in 0..bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            b'"' | b'\'' => quote = Some(c),
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => return Some(i),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsing::assistant::AssistantVars;
    use serde_json::json;

    #[test]
    fn parses_two_and_three_arg_assign_insert_add_remove_commands() {
        let script = r#"
            _.assign('bag', '红药水'); // 拾取
            _.assign('stats', { hp: 80, mp: 20 });
            _.assign('stats', 'stamina', 50);
            _.insert('bag', 0, '木剑');
            _.add('stats.hp', -10);
            _.add('stats', 'mp', 5);
            _.add('stats.stamina', 50, -5);
            _.remove('bag', '红药水');
            _.unset('stats', 'obsolete');
            _.delete('bag', 0);
            _.remove('temp_flag');
        "#;
        let ops = parse_set_statements(script);
        assert_eq!(ops.len(), 11);
        assert_eq!(
            ops[0],
            PatchOp::Assign {
                path: "bag".into(),
                key_or_index: None,
                value: json!("红药水"),
                reason: Some("拾取".into()),
            }
        );
        assert_eq!(
            ops[1],
            PatchOp::Assign {
                path: "stats".into(),
                key_or_index: None,
                value: json!({ "hp": 80, "mp": 20 }),
                reason: None,
            }
        );
        assert_eq!(
            ops[2],
            PatchOp::Assign {
                path: "stats".into(),
                key_or_index: Some(json!("stamina")),
                value: json!(50),
                reason: None,
            }
        );
        assert_eq!(
            ops[3],
            PatchOp::Assign {
                path: "bag".into(),
                key_or_index: Some(json!(0)),
                value: json!("木剑"),
                reason: None,
            }
        );
        assert_eq!(
            ops[4],
            PatchOp::Delta {
                path: "stats.hp".into(),
                value: -10.0,
                reason: None,
            }
        );
        assert_eq!(
            ops[5],
            PatchOp::Delta {
                path: "stats.mp".into(),
                value: 5.0,
                reason: None,
            }
        );
        assert_eq!(
            ops[6],
            PatchOp::Delta {
                path: "stats.stamina".into(),
                value: -5.0,
                reason: None,
            }
        );
        assert_eq!(
            ops[7],
            PatchOp::RemoveItem {
                path: "bag".into(),
                target: json!("红药水"),
                reason: None,
            }
        );
        assert_eq!(
            ops[8],
            PatchOp::RemoveItem {
                path: "stats".into(),
                target: json!("obsolete"),
                reason: None,
            }
        );
        assert_eq!(
            ops[9],
            PatchOp::RemoveItem {
                path: "bag".into(),
                target: json!(0),
                reason: None,
            }
        );
        assert_eq!(
            ops[10],
            PatchOp::Remove {
                path: "temp_flag".into(),
                reason: None,
            }
        );
    }

    #[test]
    fn executes_assign_insert_and_remove_without_clobbering_containers() {
        let mut vars = AssistantVars::from_value(json!({
            "bag": ["火把", "干粮"],
            "scores": [10, 20, 30],
            "hero": { "name": "旅人", "meta": { "lv": 1, "title": "新手" }, "temp": true },
            "flag": 1
        }));
        let script = r#"
            _.assign('bag', '绳索');
            _.insert('bag', 1, '地图');
            _.assign('hero', { meta: { lv: 2, exp: 100 }, guild: '冒险团' });
            _.assign('hero', 'weapon', '铁剑');
            _.remove('bag', '干粮');
            _.remove('bag', 0);
            _.remove('scores', 20);
            _.unset('hero', 'temp');
            _.delete('hero', 'missing_key');
            _.remove('flag');
        "#;
        let ops = parse_set_statements(script);
        vars.apply_patches(&ops).unwrap();

        assert_eq!(vars.get_value("bag"), Some(&json!(["地图", "绳索"])));
        assert_eq!(vars.get_value("scores"), Some(&json!([10, 30])));
        assert_eq!(
            vars.get_value("hero"),
            Some(&json!({
                "name": "旅人",
                "meta": { "lv": 2, "title": "新手", "exp": 100 },
                "guild": "冒险团",
                "weapon": "铁剑"
            }))
        );
        assert_eq!(vars.get_value("flag"), None);

        // 2-arg _.assign 传标量到对象不得覆写整个对象
        let bad = parse_set_statements("_.assign('hero', 'oops');");
        assert!(vars.apply_patches(&bad).is_err());
        assert!(vars.get_value("hero").unwrap().is_object());
    }
}
