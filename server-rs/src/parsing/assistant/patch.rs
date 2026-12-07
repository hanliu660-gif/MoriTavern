// 输出协议解析与应用(L1 老层 · parsing/assistant):
// <UpdateVariable>/<JSONPatch> 输出协议解析。
// 兼容 JSON Patch(RFC 6902 子集 + delta 扩展)与 MagVarUpdate 的 _.set(...) 两种协议。
use super::json5_repair::{parse_json_tolerant, salvage_json_object_array, strip_code_fence};
use serde_json::Value;

// ===================== JSON Patch 操作 =====================

/// <JSONPatch> 支持的操作(附件角色卡协议:replace/delta/insert/remove/move)。
/// reason 为 MagVarUpdate 风格语句(_.set(...))携带的注释原因(行注释 // 与块注释 /* */);
/// JSON Patch 数组无注释概念,各变体 reason 恒为 None。
/// Insert 已并入 Replace(前端 replace/set/insert 统一映射为 set,两者语义相同)。
#[derive(Debug, Clone, PartialEq)]
pub enum PatchOp {
    Replace {
        path: String,
        value: Value,
        reason: Option<String>,
    },
    Delta {
        path: String,
        value: f64,
        reason: Option<String>,
    },
    Remove {
        path: String,
        reason: Option<String>,
    },
    Move {
        from: String,
        to: String,
        reason: Option<String>,
    },
}

impl PatchOp {
    /// 操作携带的原因注释(仅 MagVarUpdate 语句解析产生,JSON Patch 恒为 None)
    pub fn reason(&self) -> Option<&str> {
        match self {
            PatchOp::Replace { reason, .. }
            | PatchOp::Delta { reason, .. }
            | PatchOp::Remove { reason, .. }
            | PatchOp::Move { reason, .. } => reason.as_deref(),
        }
    }
}

// ===================== 输出协议解析 =====================

/// 屏蔽思考/分析标签内部内容(等长空格替换),避免思考区示例被误判为变量更新命令。
fn mask_thinking_tags(text: &str) -> String {
    let re = regex::Regex::new(
        r"(?is)<\s*(think|thinking|reasoning|analysis|analyze)\b[^>]*>[\s\S]*?</\s*(?:think|thinking|reasoning|analysis|analyze)\s*>",
    )
    .expect("thinking 屏蔽正则为常量,编译必然成功");
    re.replace_all(text, |caps: &regex::Captures| " ".repeat(caps[0].len()))
        .into_owned()
}

/// 从 AI 输出中提取 `<UpdateVariable>` / `<VariableUpdate>` 块:
/// 返回 (剥离块后的文本, 解析出的补丁操作)。
/// 兼容两种块内格式:
///   1. assistant 格式:<Analysis>…</Analysis><JSONPatch>[{...}]</JSONPatch>(兼容 `<json_patch>` 与 JSON5)
///   2. MagVarUpdate 格式:_.set / _.insert / _.assign / _.delete / _.remove / _.unset / _.add
pub fn parse_update_variable(text: &str) -> (String, Vec<PatchOp>) {
    let mut ops = Vec::new();
    // 屏蔽外层思考区(<think>/<thinking>/<reasoning>),避免思考过程里的示范标签被误执行
    let outer_re = regex::Regex::new(
        r"(?is)<\s*(think|thinking|reasoning)\b[^>]*>[\s\S]*?</\s*(?:think|thinking|reasoning)\s*>",
    )
    .expect("外层思考屏蔽正则为常量,编译必然成功");
    let scan_text = outer_re
        .replace_all(text, |caps: &regex::Captures| " ".repeat(caps[0].len()))
        .into_owned();
    let re = regex::Regex::new(
        r"(?is)<\s*(?:UpdateVariable|VariableUpdate)\b[^>]*>([\s\S]*?)</\s*(?:UpdateVariable|VariableUpdate)\s*>",
    )
    .expect("UpdateVariable 块正则为常量,编译必然成功");
    let mut remove_ranges: Vec<(usize, usize)> = Vec::new();
    for cap in re.captures_iter(&scan_text) {
        if let Some(m) = cap.get(0) {
            remove_ranges.push((m.start(), m.end()));
        }
        let block = &cap[1];
        if let Some(p) = extract_json_patch(block) {
            ops.extend(p);
        } else {
            let masked_block = mask_thinking_tags(block);
            ops.extend(parse_set_statements(&masked_block));
        }
    }
    // 截断容错:尾部出现未闭合的 <UpdateVariable>（如达 max_tokens 被拦腰截断）时，
    // 仍抢救已完整输出的前序补丁，并从正文剥离残缺标签，避免原始标签泄入气泡。
    // 注意跳过行内代码反引号包裹的 `<UpdateVariable>` 说明文本，防止正常正文或系统提示词回显被误截断。
    let tail_from = remove_ranges.last().map(|(_, e)| *e).unwrap_or(0);
    let open_re = regex::Regex::new(r"(?is)<\s*(?:UpdateVariable|VariableUpdate)\b[^>]*>")
        .expect("未闭合 UpdateVariable 起点正则为常量,编译必然成功");
    let bytes = scan_text.as_bytes();
    for m in open_re.find_iter(&scan_text[tail_from..]) {
        let abs_start = tail_from + m.start();
        let abs_body_start = tail_from + m.end();
        let in_inline_code = abs_start > 0
            && bytes[abs_start - 1] == b'`'
            && bytes.get(abs_body_start) == Some(&b'`');
        if in_inline_code {
            continue;
        }
        let tail_block = &scan_text[abs_body_start..];
        if let Some(p) = extract_json_patch(tail_block) {
            ops.extend(p);
        } else {
            let masked_block = mask_thinking_tags(tail_block);
            ops.extend(parse_set_statements(&masked_block));
        }
        remove_ranges.push((abs_start, text.len()));
        break;
    }
    if remove_ranges.is_empty() {
        return (text.to_string(), ops);
    }
    let mut cleaned = String::with_capacity(text.len());
    let mut last = 0usize;
    for (s, e) in remove_ranges {
        if s >= last && e <= text.len() {
            cleaned.push_str(&text[last..s]);
            last = e;
        }
    }
    if last <= text.len() {
        cleaned.push_str(&text[last..]);
    }
    (cleaned, ops)
}

/// 提取块内 `<JSONPatch>` / `<json_patch>` 数组并解析为操作;支持 Markdown 代码围栏、JSON5 容错与截断数组抢救。
fn extract_json_patch(block: &str) -> Option<Vec<PatchOp>> {
    let re = regex::Regex::new(
        r"(?is)<\s*(?:JSONPatch|json_patch)\b[^>]*>([\s\S]*?)</\s*(?:JSONPatch|json_patch)\s*>",
    )
    .expect("JSONPatch 块正则为常量,编译必然成功");
    let open_re = regex::Regex::new(r"(?is)<\s*(?:JSONPatch|json_patch)\b[^>]*>")
        .expect("未闭合 JSONPatch 正则为常量,编译必然成功");
    let raw_body = if let Some(cap) = re.captures(block) {
        cap.get(1)?.as_str()
    } else if let Some(m) = open_re.find(block) {
        // 截断容错:存在未闭合的 <JSONPatch> 起点
        &block[m.end()..]
    } else {
        // 容错:部分模型直接在 <UpdateVariable> 内输出围栏 JSON/JSON5 数组而漏写 <JSONPatch> 标签
        let trimmed = strip_code_fence(block);
        if trimmed.starts_with('[') {
            trimmed
        } else {
            return None;
        }
    };
    let body = strip_code_fence(raw_body);
    if body.is_empty() {
        return None;
    }
    match parse_json_tolerant(body) {
        Ok(v) => parse_patch_array(&v),
        Err(e) => {
            if let Some(salvaged) = salvage_json_object_array(body) {
                tracing::warn!(
                    error = %e,
                    "MVU JSONPatch 存在截断或尾部畸形,已逐条抢救有效补丁"
                );
                return parse_patch_array(&salvaged);
            }
            tracing::warn!(error = %e, "MVU JSONPatch 块 JSON/JSON5 解析失败");
            None
        }
    }
}

fn parse_numeric_delta(v: Option<&Value>) -> Option<f64> {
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

/// 解析 JSON Patch 数组(支持 Value::Array 或围栏/JSON 字符串化的数组)为操作序列;
/// 支持 replace/set/insert/delta/add/addvar/remove/move(op 大小写不敏感),失败记 warn。
pub fn parse_patch_array(v: &Value) -> Option<Vec<PatchOp>> {
    let owned: Value;
    let arr = match v {
        Value::Array(a) => a,
        Value::String(s) => {
            let trimmed = strip_code_fence(s);
            if !trimmed.starts_with('[') {
                return None;
            }
            match parse_json_tolerant(trimmed) {
                Ok(parsed) => {
                    owned = parsed;
                    owned.as_array()?
                }
                Err(e) => {
                    tracing::warn!(error = %e, "MVU patches 字符串 JSON/JSON5 解析失败");
                    return None;
                }
            }
        }
        _ => return None,
    };
    let mut ops = Vec::new();
    for item in arr {
        let obj = match item.as_object() {
            Some(o) => o,
            None => continue,
        };
        let Some(raw_op) = obj.get("op").and_then(|x| x.as_str()) else {
            continue;
        };
        let op = raw_op.trim().to_ascii_lowercase();
        let path = obj
            .get("path")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        match op.as_str() {
            // insert 与 replace/set 语义相同(前端统一映射为 set),并入 Replace
            "replace" | "set" | "insert" => {
                if path.is_empty() {
                    continue;
                }
                let Some(val) = obj.get("value").cloned() else {
                    tracing::warn!(
                        op = op.as_str(),
                        path = path.as_str(),
                        "MVU 补丁缺少 value,已跳过"
                    );
                    continue;
                };
                ops.push(PatchOp::Replace {
                    path,
                    value: val,
                    reason: None,
                });
            }
            "delta" => {
                if path.is_empty() {
                    continue;
                }
                // 无效值(非数字)跳过整条;兼容 "+2"/"-1.5" 数值字符串
                let Some(n) = parse_numeric_delta(obj.get("value")) else {
                    tracing::warn!(path = path.as_str(), "MVU delta 补丁 value 非数值,已跳过");
                    continue;
                };
                ops.push(PatchOp::Delta {
                    path,
                    value: n,
                    reason: None,
                });
            }
            // add / addvar:数值或数值串按增量 Delta 处理,其余类型按 RFC 6902 新增/覆写 Replace 处理
            "add" | "addvar" => {
                if path.is_empty() {
                    continue;
                }
                if let Some(n) = parse_numeric_delta(obj.get("value")) {
                    ops.push(PatchOp::Delta {
                        path,
                        value: n,
                        reason: None,
                    });
                } else if let Some(val) = obj.get("value").cloned() {
                    ops.push(PatchOp::Replace {
                        path,
                        value: val,
                        reason: None,
                    });
                } else {
                    tracing::warn!(
                        op = op.as_str(),
                        path = path.as_str(),
                        "MVU add/addvar 补丁缺少 value,已跳过"
                    );
                }
            }
            "remove" => {
                if path.is_empty() {
                    continue;
                }
                ops.push(PatchOp::Remove { path, reason: None });
            }
            "move" => {
                let from = obj
                    .get("from")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                if from.is_empty() || path.is_empty() {
                    continue;
                }
                ops.push(PatchOp::Move {
                    from,
                    to: path,
                    reason: None,
                });
            }
            _ => continue,
        }
    }
    if ops.is_empty() {
        if !arr.is_empty() {
            tracing::warn!(
                count = arr.len(),
                "MVU patches 数组全部条目无效,未产生任何补丁"
            );
        }
        None
    } else {
        Some(ops)
    }
}

/// 解析 MagVarUpdate 风格文本命令(`_.set`/`_.insert`/`_.assign`/`_.delete`/`_.remove`/`_.unset`/`_.add`)。
/// 被 initvar 模块([InitVar] 初始变量)复用,故为 pub(super)。
pub(super) fn parse_set_statements(block: &str) -> Vec<PatchOp> {
    let mut ops = Vec::new();
    // 正则为写死字面量,编译必然成功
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

/// 解析单条 MVU 文本命令体,并按命令名归一化为 PatchOp。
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
            let path = strip_quotes(parts[0].trim()).to_string();
            if path.is_empty() {
                return None;
            }
            Some(PatchOp::Remove { path, reason })
        }
        "add" => {
            if parts.len() != 2 {
                return None;
            }
            let path = strip_quotes(parts[0].trim()).to_string();
            if path.is_empty() {
                return None;
            }
            let val = parse_js_value(&parts[1]);
            let n = parse_numeric_delta(Some(&val))?;
            Some(PatchOp::Delta {
                path,
                value: n,
                reason,
            })
        }
        // set / insert / assign:2 参(path, new)或 3 参(path, old_or_key, new)
        _ => {
            if parts.len() < 2 {
                return None;
            }
            let base = strip_quotes(parts[0].trim()).to_string();
            if base.is_empty() {
                return None;
            }
            let path = if matches!(cmd, "insert" | "assign") && parts.len() >= 3 {
                let sub = strip_quotes(parts[1].trim());
                if sub.is_empty() {
                    base
                } else {
                    format!("{base}.{sub}")
                }
            } else {
                base
            };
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
fn parse_js_value(raw: &str) -> Value {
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
/// 替换顺序与前端逐字一致(\' 与 \" 先于 \\,再 \n/\r/\t),保证 '\\n'、'\\'n' 等
/// 组合序列跨端结果相同(如 'a\\nb' 三个字符最终还原为真实换行)。
fn unescape_js_string(s: &str) -> String {
    s.replace("\\'", "'")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
        .replace("\\n", "\n")
        .replace("\\r", "\r")
        .replace("\\t", "\t")
}

/// 块注释内容(移植前端 findBlockReason:提取首个 /* ... */ 的内容并 trim;无或为空返回 None)
fn find_block_reason(s: &str) -> Option<String> {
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
                    // 无匹配的开括号:容错返回当前位置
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
    use serde_json::json;

    /// 任务1:JS 字符串转义还原(与前端 parseJsString 逐字符一致)。
    /// 关键:模型输出 'a\nb' 应还原为真实换行(此前只 strip_quotes 存字面两字符)。
    #[test]
    fn unescape_string_escapes() {
        assert_eq!(
            parse_js_value(r"'a\nb'"),
            json!("a\nb"),
            "\\n 应还原为真实换行"
        );
        assert_eq!(parse_js_value(r"'a\rb'"), json!("a\rb"));
        assert_eq!(parse_js_value(r"'a\tb'"), json!("a\tb"));
        assert_eq!(parse_js_value(r"'a\\b'"), json!(r"a\b"));
        assert_eq!(parse_js_value(r#"'a\'b'"#), json!("a'b"));
        assert_eq!(parse_js_value(r#"'a\"b'"#), json!("a\"b"));
        // 顺序组合:序列 \ 与 n 一起还原(前端 \' \" 先于 \\,再 \n,故 'a\\nb' → 换行)
        assert_eq!(parse_js_value(r"'a\\nb'"), json!("a\nb"));
        // 未知转义保留原样
        assert_eq!(parse_js_value(r"'\x41'"), json!(r"\x41"));
    }

    /// 任务2:行注释 reason('//')提取(前端 findLineComment 语义)。
    #[test]
    fn parse_set_statement_line_reason() {
        // 分号后紧跟 //(无空格)
        let ops = parse_set_statements("_.set('x', 0, 1);//好感度+1");
        assert_eq!(ops.len(), 1);
        assert_eq!(
            ops[0],
            PatchOp::Replace {
                path: "x".into(),
                value: json!(1),
                reason: Some("好感度+1".into()),
            }
        );
        // 分号后空格再 //(旧实现会漏判,前端 findSetCalls 语义要求吸收)
        let ops2 = parse_set_statements("_.set('x', 0, 1); // 好感度+1");
        assert_eq!(ops2.len(), 1);
        assert_eq!(ops2[0].reason(), Some("好感度+1"));
        // 块注释作为 reason,且不截断语句(前端 findBlockReason 不截断代码)
        let ops3 = parse_set_statements("_.set('x', /* 块原因 */ 0, 1)");
        assert_eq!(ops3.len(), 1);
        assert_eq!(ops3[0].reason(), Some("块原因"));
        // 语句内块注释参与参数切分,reason 取块注释内容
        let ops3b = parse_set_statements("_.set('x', /* 内嵌 */ 0, 1)");
        assert_eq!(ops3b.len(), 1);
        assert_eq!(ops3b[0].reason(), Some("内嵌"));
        // 括号外块注释:与前端 parseSetStatement 一致,语句整体丢弃
        // (块注释不在括号内则无法剥离最外层括号,splitTopLevel 视为单参数)
        let ops4 = parse_set_statements("_.set('x', 0, 1) /* 尾注 */;");
        assert!(ops4.is_empty(), "括号外块注释:命令应被丢弃(与前端一致)");
        // 无注释 → None
        let ops5 = parse_set_statements("_.set('x', 0, 1);");
        assert_eq!(ops5.len(), 1);
        assert_eq!(ops5[0].reason(), None);
        // 空注释 → None
        let ops6 = parse_set_statements("_.set('x', 0, 1);//");
        assert_eq!(ops6.len(), 1);
        assert_eq!(ops6[0].reason(), None);
    }

    /// 任务2:块注释提取(前端 findBlockReason 语义)。
    #[test]
    fn block_reason_extraction() {
        assert_eq!(find_block_reason("/* 原因 */"), Some("原因".to_string()));
        assert_eq!(find_block_reason("a /* b */ c"), Some("b".to_string()));
        assert_eq!(
            find_block_reason("/* 多行\n注释 */"),
            Some("多行\n注释".to_string())
        );
        assert_eq!(find_block_reason("没有块注释"), None);
        assert_eq!(find_block_reason("/* */"), None, "空块注释无 reason");
    }

    /// 任务3:delta 无效值跳过整条(as_f64 失败即跳过该条,锁定现有行为)。
    #[test]
    fn delta_invalid_value_skips_entry() {
        // 'abc' 非数字 → delta 条目被跳过,其余条目保留
        let arr = json!([
            { "op": "delta", "path": "/好感度", "value": "abc" },
            { "op": "replace", "path": "/x", "value": 1 }
        ]);
        let ops = parse_patch_array(&arr).expect("应解析");
        assert_eq!(ops.len(), 1, "非数字 delta 应被跳过");
        assert_eq!(
            ops[0],
            PatchOp::Replace {
                path: "/x".into(),
                value: json!(1),
                reason: None
            }
        );
        // 缺 value → 跳过
        let arr2 = json!([{ "op": "delta", "path": "/好感度" }]);
        assert!(
            parse_patch_array(&arr2).is_none(),
            "delta 缺 value 整批视为无效"
        );
        // 数字 delta 正常
        let arr3 = json!([{ "op": "delta", "path": "/好感度", "value": 2 }]);
        let ops3 = parse_patch_array(&arr3).expect("应解析");
        assert_eq!(
            ops3[0],
            PatchOp::Delta {
                path: "/好感度".into(),
                value: 2.0,
                reason: None
            }
        );
    }

    /// 任务4:insert op 并入 Replace(reason 恒 None)。
    #[test]
    fn insert_op_maps_to_replace() {
        let arr = json!([{ "op": "insert", "path": "/芽衣/行动", "value": "看书" }]);
        let ops = parse_patch_array(&arr).expect("应解析");
        assert_eq!(
            ops[0],
            PatchOp::Replace {
                path: "/芽衣/行动".into(),
                value: json!("看书"),
                reason: None
            }
        );
    }

    /// Phase 2 Block 3:addvar / RFC 6902 非数值 add / 大小写不敏感 / 代码围栏 / 字符串化 patches
    #[test]
    fn parse_patch_array_supports_addvar_rfc_add_fences_and_stringified_array() {
        let arr = json!([
            { "op": "addvar", "path": "/好感度", "value": "+3" },
            { "op": "ADD", "path": "/物品/钥匙", "value": "铜钥匙" },
            { "op": "Replace", "path": "/情绪", "value": "开心" },
            { "op": "replace", "path": "/缺值应跳过" },
            { "op": "delta", "path": "", "value": 5 }
        ]);
        let ops = parse_patch_array(&arr).expect("应解析");
        assert_eq!(ops.len(), 3);
        assert_eq!(
            ops[0],
            PatchOp::Delta {
                path: "/好感度".into(),
                value: 3.0,
                reason: None
            }
        );
        assert_eq!(
            ops[1],
            PatchOp::Replace {
                path: "/物品/钥匙".into(),
                value: json!("铜钥匙"),
                reason: None
            }
        );
        assert_eq!(
            ops[2],
            PatchOp::Replace {
                path: "/情绪".into(),
                value: json!("开心"),
                reason: None
            }
        );

        // 字符串化 + Markdown 代码围栏 patches 参数
        let fenced_str =
            json!("```json\n[{\"op\":\"addvar\",\"path\":\"/金币\",\"value\":10}]\n```");
        let ops2 = parse_patch_array(&fenced_str).expect("应解析字符串化围栏 patches");
        assert_eq!(
            ops2,
            vec![PatchOp::Delta {
                path: "/金币".into(),
                value: 10.0,
                reason: None
            }]
        );

        // <UpdateVariable><JSONPatch> 内含 Markdown 代码围栏
        let text = "正文<UpdateVariable><JSONPatch>\n```json\n[{\"op\":\"add\",\"path\":\"/道具\",\"value\":\"地图\"}]\n```\n</JSONPatch></UpdateVariable>";
        let (clean, ops3) = parse_update_variable(text);
        assert_eq!(clean, "正文");
        assert_eq!(ops3.len(), 1);

        // 截断容错:未闭合 <UpdateVariable><JSONPatch> 仍抢救已完整的补丁并剥离残缺标签
        let cut = "剧情正文\n<UpdateVariable><JSONPatch>[{\"op\":\"replace\",\"path\":\"/金币\",\"value\":88},{\"op\":\"replace\",\"path\":\"/状态\",\"value\":\"被截断";
        let (clean_cut, ops_cut) = parse_update_variable(cut);
        assert_eq!(clean_cut.trim(), "剧情正文");
        assert_eq!(ops_cut.len(), 1);
        assert_eq!(
            ops_cut[0],
            PatchOp::Replace {
                path: "/金币".into(),
                value: json!(88),
                reason: None
            }
        );

        // 行内代码提及 `<UpdateVariable>` 属于说明文案而非截断协议块，不得截断后续正文
        let quoted = "仅在未走工具时才使用 `<UpdateVariable>` 文本协议作为回退。\n后续正文应完整保留。";
        let (clean_quoted, ops_quoted) = parse_update_variable(quoted);
        assert_eq!(clean_quoted, quoted);
        assert!(ops_quoted.is_empty());
    }

    /// 任务1+2:_.set 值内的转义字符串经语句解析同样还原(前后端结果一致)。
    #[test]
    fn set_statement_value_with_escapes_and_reason() {
        let ops = parse_set_statements("_.set('x', old, 'a\\nb');//原因");
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            PatchOp::Replace {
                path,
                value,
                reason,
            } => {
                assert_eq!(path, "x");
                assert_eq!(value, &json!("a\nb"), "语句值内 \\n 应还原为真实换行");
                assert_eq!(reason, &Some("原因".into()));
            }
            other => panic!("应为 Replace,实际: {other:?}"),
        }
    }

    /// 跨端协议一致性(批次 F):读 `docs/fixtures/mvu_patch_cases.json`,与
    /// 前端 `web/src/mvu/parser.contract.test.ts` 断言同一份期望。
    ///
    /// 这是「同一协议两份实现」的机器化对拍——此前只有注释声明「逐字对齐前端」,
    /// 无任何机制阻止两端漂移。任一端的 `_.set` 解析行为改变,本测试或 TS 侧测试即红。
    /// fixture 只覆盖 `_.set`(JSON Patch 路径格式两端存差异,属待评审项,见 fixture 说明)。
    #[test]
    fn mvu_protocol_fixture_is_consistent() {
        const FIXTURE: &str = include_str!("../../../../docs/fixtures/mvu_patch_cases.json");
        let root: Value = serde_json::from_str(FIXTURE).expect("fixture 应为合法 JSON");
        let cases = root
            .get("cases")
            .and_then(|c| c.as_array())
            .expect("fixture 应有 cases 数组");
        assert!(
            cases.len() >= 15,
            "fixture 应至少 15 个用例,实际 {}",
            cases.len()
        );

        for case in cases {
            let name = case
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("(未命名)");
            let input = case
                .get("input")
                .and_then(|i| i.as_str())
                .expect("用例应有 input");
            let expected = case
                .get("ops")
                .and_then(|o| o.as_array())
                .expect("用例应有 ops");

            let (_cleaned, ops) = parse_update_variable(input);
            let actual: Vec<Value> = ops.iter().map(normalize_op).collect();

            assert_eq!(
                &actual, expected,
                "用例「{name}」两端解析不一致\n  输入: {input:?}\n  Rust: {actual:?}\n  期望: {expected:?}"
            );
        }
    }

    /// 把 PatchOp 规范化为 fixture 形态(与 TS 侧 normalize 对齐):
    /// 缺省字段不出现;reason 无则 null。JSON 中数字统一为 f64 比较(serde_json 语义)。
    fn normalize_op(op: &PatchOp) -> Value {
        match op {
            PatchOp::Replace {
                path,
                value,
                reason,
            } => json!({
                "op": "set", "path": path, "new": value,
                "reason": reason.as_deref(),
            }),
            PatchOp::Delta {
                path,
                value,
                reason,
            } => json!({
                "op": "delta", "path": path, "new": value,
                "reason": reason.as_deref(),
            }),
            PatchOp::Remove { path, reason } => json!({
                "op": "remove", "path": path, "new": Value::Null,
                "reason": reason.as_deref(),
            }),
            PatchOp::Move { from, to, reason } => json!({
                "op": "move", "path": to, "from": from, "new": Value::Null,
                "reason": reason.as_deref(),
            }),
        }
    }
}
