// 容错 JSON5 / LLM JSON 修复器(L1 老层 · parsing/assistant):
// 无额外第三方依赖,零 Cargo.lock 变动。专门处理 LLM 在 <JSONPatch> 与 [InitVar] 中
// 常见的非标准 JSON 写法:
//   - Markdown 代码围栏(```json ... ``` / ``` ... ```)
//   - 单行注释(// ...)与块注释(/* ... */)
//   - 尾随逗号([1, 2,] / {"a": 1,})
//   - 单引号字符串('foo')与中文弯引号(“foo” / ‘foo’)
//   - 无引号对象键名({ op: "replace", path: "/a", value: 1 })
//   - is_json_safe 递归校验(拒绝非有限数值)
use serde_json::Value;

/// 剥离可选 Markdown 代码围栏(```json ... ``` / ``` ... ```)。
pub fn strip_code_fence(raw: &str) -> &str {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix("```") {
        let body = rest.find('\n').map(|i| &rest[i + 1..]).unwrap_or(rest);
        if let Some(end) = body.rfind("```") {
            return body[..end].trim();
        }
        return body.trim();
    }
    t
}

/// 递归校验 Value 是否为安全 JSON(拒绝 NaN / Inf)。
pub fn is_json_safe(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(_) | Value::String(_) => true,
        Value::Number(n) => n.as_f64().map(|f| f.is_finite()).unwrap_or(true),
        Value::Array(arr) => arr.iter().all(is_json_safe),
        Value::Object(map) => map.values().all(is_json_safe),
    }
}

/// 容错解析 JSON / JSON5:先试标准 serde_json,失败则走 repair_json5 修复后再解析,
/// 最终过 is_json_safe 校验。
pub fn parse_json_tolerant(raw: &str) -> Result<Value, String> {
    let body = strip_code_fence(raw);
    if body.is_empty() {
        return Err("内容为空".into());
    }
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if is_json_safe(&v) {
            return Ok(v);
        }
        return Err("包含非有限数值".into());
    }
    let repaired = repair_json5(body);
    let v = serde_json::from_str::<Value>(&repaired).map_err(|e| e.to_string())?;
    if !is_json_safe(&v) {
        return Err("包含非有限数值".into());
    }
    Ok(v)
}

/// 抢救被截断或尾部畸形的 JSON 对象数组（常见于 LLM 达 max_tokens 被拦腰截断的 `<JSONPatch>`）：
/// 逐个扫描顶层配对的 `{ ... }` 对象并独立走 `parse_json_tolerant`，
/// 保留所有完整合法条目、丢弃残缺尾条，避免一条坏补丁拖垮整楼状态更新。
pub fn salvage_json_object_array(raw: &str) -> Option<Value> {
    let body = strip_code_fence(raw);
    let start = body.find('[')?;
    let slice = &body[start + 1..];
    let bytes = slice.as_bytes();
    let mut items = Vec::new();
    let mut i = 0usize;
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
        if c == b'"' || c == b'\'' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if c == b'{' {
            let obj_start = i;
            let mut depth = 0usize;
            let mut oq: Option<u8> = None;
            let mut oesc = false;
            let mut obj_end: Option<usize> = None;
            let mut j = i;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = oq {
                    if oesc {
                        oesc = false;
                    } else if b == b'\\' {
                        oesc = true;
                    } else if b == q {
                        oq = None;
                    }
                    j += 1;
                    continue;
                }
                match b {
                    b'"' | b'\'' => oq = Some(b),
                    b'{' => depth += 1,
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            obj_end = Some(j + 1);
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            let Some(end) = obj_end else {
                // 尾部对象未闭合（被截断），结束抢救
                break;
            };
            if let Ok(v) = parse_json_tolerant(&slice[obj_start..end]) {
                if v.is_object() {
                    items.push(v);
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    if items.is_empty() {
        None
    } else {
        Some(Value::Array(items))
    }
}

/// 把常见 JSON5 / LLM 脏 JSON 修复为标准 RFC 8259 JSON 文本:
///   1. 弯引号归一(“/” → ", ‘/’ → ')
///   2. 剥离字符串外的 // 行注释与 /* ... */ 块注释
///   3. 单引号字符串转为双引号字符串(自动转义内嵌双引号)
///   4. 对象无引号键名补双引号
///   5. 剥离 } 与 ] 之前的尾随逗号
pub fn repair_json5(input: &str) -> String {
    let normalized = normalize_smart_quotes(input);
    let no_comments = strip_json_comments(&normalized);
    let quoted = normalize_strings_and_keys(&no_comments);
    strip_trailing_commas(&quoted)
}

/// 字符串外中文/排版弯引号转为 ASCII 引号;字符串内保留原文以免误伤正文。
fn normalize_smart_quotes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut quote: Option<char> = None;
    let mut esc = false;
    for ch in input.chars() {
        if let Some(q) = quote {
            out.push(ch);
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
            '"' | '\'' => {
                quote = Some(ch);
                out.push(ch);
            }
            '\u{201C}' | '\u{201D}' => out.push('"'),
            '\u{2018}' | '\u{2019}' => out.push('\''),
            _ => out.push(ch),
        }
    }
    out
}

/// 剥离字符串字面量之外的 // 与 /* ... */ 注释。
fn strip_json_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut quote: Option<char> = None;
    let mut esc = false;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            out.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// 单引号字符串转为双引号字符串,并为对象内无引号键名补双引号。
fn normalize_strings_and_keys(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 16);
    let mut i = 0;
    // 上下文栈:记录当前是否在对象 '{' 内,避免把数组里的 true/false/null 当成键
    let mut stack: Vec<char> = Vec::new();
    let mut expect_key = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            out.push('"');
            i += 1;
            let mut esc = false;
            while i < chars.len() {
                let c = chars[i];
                out.push(c);
                i += 1;
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    break;
                }
            }
            if expect_key {
                expect_key = false;
            }
            continue;
        }
        if ch == '\'' {
            out.push('"');
            i += 1;
            let mut esc = false;
            while i < chars.len() {
                let c = chars[i];
                i += 1;
                if esc {
                    match c {
                        '\'' => out.push('\''),
                        '"' => out.push_str("\\\""),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    }
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '\'' {
                    break;
                } else if c == '"' {
                    out.push_str("\\\"");
                } else {
                    out.push(c);
                }
            }
            out.push('"');
            if expect_key {
                expect_key = false;
            }
            continue;
        }
        if ch == '{' {
            stack.push('{');
            expect_key = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '[' {
            stack.push('[');
            expect_key = false;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '}' || ch == ']' {
            stack.pop();
            expect_key = false;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ',' {
            expect_key = stack.last() == Some(&'{');
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ':' {
            expect_key = false;
            out.push(ch);
            i += 1;
            continue;
        }
        if expect_key && is_unquoted_key_start(ch) {
            let start = i;
            while i < chars.len() && is_unquoted_key_continue(chars[i]) {
                i += 1;
            }
            let mut look = i;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            if look < chars.len() && chars[look] == ':' {
                out.push('"');
                out.push_str(&ident);
                out.push('"');
                expect_key = false;
            } else {
                out.push_str(&ident);
            }
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn is_unquoted_key_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == '$'
}

fn is_unquoted_key_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$' || ch == '-'
}

/// 剥离 `}` 与 `]` 之前的尾随逗号(忽略字符串内部)。
fn strip_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_str = false;
    let mut esc = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_str {
            out.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn repairs_json5_comments_trailing_commas_single_quotes_and_unquoted_keys() {
        let dirty = r#"
        ```json5
        [
          // 提升好感度
          { op: 'replace', path: '/心之所向/好感度', value: 42, /* 块注释 */ },
          { op: "delta", path: '/金币', value: 10, },
        ]
        ```
        "#;
        let v = parse_json_tolerant(dirty).expect("应容错解析 JSON5");
        assert_eq!(
            v,
            json!([
                { "op": "replace", "path": "/心之所向/好感度", "value": 42 },
                { "op": "delta", "path": "/金币", "value": 10 }
            ])
        );
    }

    #[test]
    fn preserves_url_slashes_inside_strings_and_escapes_inner_double_quotes() {
        let dirty = "{ url: 'https://example.com/a//b', msg: 'say \"hi\"', }";
        let v = parse_json_tolerant(dirty).expect("字符串内 // 与双引号不应损坏");
        assert_eq!(
            v,
            json!({ "url": "https://example.com/a//b", "msg": "say \"hi\"" })
        );
    }

    #[test]
    fn repairs_smart_quotes_outside_strings() {
        let dirty = "{ \u{201C}a\u{201D}: \u{2018}hello\u{2019}, }";
        let v = parse_json_tolerant(dirty).expect("弯引号应修复");
        assert_eq!(v, json!({ "a": "hello" }));
    }

    #[test]
    fn salvages_valid_objects_from_truncated_patch_array() {
        let truncated = r#"
        ```json
        [
          { op: 'replace', path: '/金币', value: 120, },
          { "op": "delta", "path": "/好感度", "value": 5 },
          { "op": "replace", "path": "/日记", "value": "写到一半被截断了
        "#;
        let salvaged = salvage_json_object_array(truncated).expect("应抢救出前两条完整补丁");
        assert_eq!(
            salvaged,
            json!([
                { "op": "replace", "path": "/金币", "value": 120 },
                { "op": "delta", "path": "/好感度", "value": 5 }
            ])
        );
    }
}
