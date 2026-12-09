// 输出协议解析与应用(L1 老层 · parsing/assistant):
// <UpdateVariable>/<JSONPatch> 输出协议解析。
// 兼容 JSON Patch(RFC 6902 子集 + delta 扩展)与 MagVarUpdate 的 _.set(...) 两种协议。
use super::json5_repair::{parse_json_tolerant, salvage_json_object_array, strip_code_fence};
pub(super) use super::patch_ops::{parse_numeric_delta, parse_set_statements};
use serde_json::Value;

// ===================== JSON Patch 操作 =====================

/// <JSONPatch> 与 MagVarUpdate 文本命令统一操作表示。
/// reason 为 MagVarUpdate 风格语句(_.set/_.assign/_.insert/_.add/_.remove 等)携带的注释原因
/// (行注释 // 与块注释 /* */);JSON Patch 数组无注释概念,各变体 reason 恒为 None。
#[derive(Debug, Clone, PartialEq)]
pub enum PatchOp {
    Replace {
        path: String,
        value: Value,
        reason: Option<String>,
    },
    /// RFC 6902 `"add"` / `"insert"`:对数组按索引移位插入(`"-"` 或越界追加),对对象赋值属性键
    Insert {
        path: String,
        value: Value,
        reason: Option<String>,
    },
    /// MagVarUpdate `_.assign` / `_.insert`(2 参或 3 参):
    /// - `key_or_index: None`:数组末尾 push;对象深合并;绝不用标量覆写容器
    /// - `key_or_index: Some(k)`:数组按索引 splice/`"-"` 追加;对象按字面键赋值
    Assign {
        path: String,
        key_or_index: Option<Value>,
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
    /// MagVarUpdate 2/3 参 `_.remove` / `_.unset` / `_.delete`:
    /// 对数组按界内整数下标或首个等值元素删除,对对象按键删除;绝不删除整个容器
    RemoveItem {
        path: String,
        target: Value,
        reason: Option<String>,
    },
    Move {
        from: String,
        to: String,
        reason: Option<String>,
    },
    /// RFC 6902 `"copy"`:将 `from` 处的值深拷贝并按 `"add"` 语义写入 `to`
    Copy {
        from: String,
        to: String,
        reason: Option<String>,
    },
    /// RFC 6902 `"test"`:断言 `path` 处的值等于 `value`;失败则中止后续补丁
    Test {
        path: String,
        value: Value,
        reason: Option<String>,
    },
}

impl PatchOp {
    /// 操作携带的原因注释(仅 MagVarUpdate 语句解析产生,JSON Patch 恒为 None)
    pub fn reason(&self) -> Option<&str> {
        match self {
            PatchOp::Replace { reason, .. }
            | PatchOp::Insert { reason, .. }
            | PatchOp::Assign { reason, .. }
            | PatchOp::Delta { reason, .. }
            | PatchOp::Remove { reason, .. }
            | PatchOp::RemoveItem { reason, .. }
            | PatchOp::Move { reason, .. }
            | PatchOp::Copy { reason, .. }
            | PatchOp::Test { reason, .. } => reason.as_deref(),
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

/// 从 AI 输出中提取 `<UpdateVariable>` / `<VariableUpdate>` / `<Update>` 块:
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
    // 兼容 <UpdateVariable> / <VariableUpdate> / <Update> 三种标签别名(对齐 MagVarUpdate structured_update.ts)
    let re = regex::Regex::new(
        r"(?is)<\s*(?:UpdateVariable|VariableUpdate|Update)\b[^>]*>([\s\S]*?)</\s*(?:UpdateVariable|VariableUpdate|Update)\s*>",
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
    // 截断容错:尾部出现未闭合的 <UpdateVariable>/<VariableUpdate>/<Update>（如达 max_tokens 被拦腰截断）时，
    // 仍抢救已完整输出的前序补丁，并从正文剥离残缺标签，避免原始标签泄入气泡。
    // 注意跳过行内代码反引号包裹的 `<UpdateVariable>` 说明文本，以及不含协议特征的孤立 `<Update>` 正文。
    let tail_from = remove_ranges.last().map(|(_, e)| *e).unwrap_or(0);
    let open_re = regex::Regex::new(r"(?is)<\s*(UpdateVariable|VariableUpdate|Update)\b[^>]*>")
        .expect("未闭合 UpdateVariable 起点正则为常量,编译必然成功");
    let bytes = scan_text.as_bytes();
    for cap in open_re.captures_iter(&scan_text[tail_from..]) {
        let Some(m) = cap.get(0) else { continue };
        let tag_name = cap.get(1).map(|g| g.as_str()).unwrap_or("");
        let abs_start = tail_from + m.start();
        let abs_body_start = tail_from + m.end();
        let in_inline_code = abs_start > 0
            && bytes[abs_start - 1] == b'`'
            && bytes.get(abs_body_start) == Some(&b'`');
        if in_inline_code {
            continue;
        }
        let tail_block = &scan_text[abs_body_start..];
        let mut tail_ops = Vec::new();
        if let Some(p) = extract_json_patch(tail_block) {
            tail_ops.extend(p);
        } else {
            let masked_block = mask_thinking_tags(tail_block);
            tail_ops.extend(parse_set_statements(&masked_block));
        }
        // 对于短标签别名 <Update>,未闭合时仅当尾部确实包含补丁或协议特征才截断剥离,防止误伤普通正文
        if tag_name.eq_ignore_ascii_case("update") && tail_ops.is_empty() {
            let lower_tail = tail_block.to_ascii_lowercase();
            let looks_mvu = lower_tail.contains("<jsonpatch")
                || lower_tail.contains("<json_patch")
                || lower_tail.contains("<analysis")
                || lower_tail.contains("_.")
                || lower_tail.contains("```")
                || lower_tail.trim_start().starts_with('[');
            if !looks_mvu {
                continue;
            }
        }
        ops.extend(tail_ops);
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
            "replace" | "set" => {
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
            // RFC 6902 "add" 与 "insert" 始终产出 PatchOp::Insert(数组 splice/追加、对象设键),
            // 绝不误当作数值增量 Delta!
            "add" | "insert" => {
                if path.is_empty() {
                    continue;
                }
                let Some(val) = obj.get("value").cloned() else {
                    tracing::warn!(
                        op = op.as_str(),
                        path = path.as_str(),
                        "MVU add/insert 补丁缺少 value,已跳过"
                    );
                    continue;
                };
                ops.push(PatchOp::Insert {
                    path,
                    value: val,
                    reason: None,
                });
            }
            "delta" | "addvar" => {
                if path.is_empty() {
                    continue;
                }
                // 无效值(非数字)跳过整条;兼容 "+2"/"-1.5" 数值字符串
                let Some(n) = parse_numeric_delta(obj.get("value")) else {
                    tracing::warn!(
                        op = op.as_str(),
                        path = path.as_str(),
                        "MVU delta/addvar 补丁 value 非数值,已跳过"
                    );
                    continue;
                };
                ops.push(PatchOp::Delta {
                    path,
                    value: n,
                    reason: None,
                });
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
                let target_path = if path.is_empty() {
                    obj.get("to")
                        .and_then(|x| x.as_str())
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string()
                } else {
                    path
                };
                if from.is_empty() || target_path.is_empty() {
                    continue;
                }
                ops.push(PatchOp::Move {
                    from,
                    to: target_path,
                    reason: None,
                });
            }
            "copy" => {
                let from = obj
                    .get("from")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                let target_path = if path.is_empty() {
                    obj.get("to")
                        .and_then(|x| x.as_str())
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string()
                } else {
                    path
                };
                if from.is_empty() || target_path.is_empty() {
                    continue;
                }
                ops.push(PatchOp::Copy {
                    from,
                    to: target_path,
                    reason: None,
                });
            }
            "test" => {
                if path.is_empty() {
                    continue;
                }
                let Some(val) = obj.get("value").cloned() else {
                    tracing::warn!(
                        op = op.as_str(),
                        path = path.as_str(),
                        "MVU test 补丁缺少 value,已跳过"
                    );
                    continue;
                };
                ops.push(PatchOp::Test {
                    path,
                    value: val,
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

#[cfg(test)]
mod tests {
    use super::super::patch_ops::{find_block_reason, parse_js_value};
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

    /// RFC 6902: insert / add op 产出 PatchOp::Insert(绝不误映射为 Delta 或吞掉数组 splice)
    #[test]
    fn insert_and_rfc_add_emit_insert_never_delta() {
        let arr = json!([
            { "op": "insert", "path": "/芽衣/行动", "value": "看书" },
            { "op": "add", "path": "/hp", "value": 10 },
            { "op": "add", "path": "/scores/-", "value": 99 },
            { "op": "delta", "path": "/hp", "value": 5 },
            { "op": "addvar", "path": "/mp", "value": "-3" }
        ]);
        let ops = parse_patch_array(&arr).expect("应解析");
        assert_eq!(ops.len(), 5);
        assert_eq!(
            ops[0],
            PatchOp::Insert {
                path: "/芽衣/行动".into(),
                value: json!("看书"),
                reason: None
            }
        );
        assert_eq!(
            ops[1],
            PatchOp::Insert {
                path: "/hp".into(),
                value: json!(10),
                reason: None
            }
        );
        assert_eq!(
            ops[2],
            PatchOp::Insert {
                path: "/scores/-".into(),
                value: json!(99),
                reason: None
            }
        );
        assert_eq!(
            ops[3],
            PatchOp::Delta {
                path: "/hp".into(),
                value: 5.0,
                reason: None
            }
        );
        assert_eq!(
            ops[4],
            PatchOp::Delta {
                path: "/mp".into(),
                value: -3.0,
                reason: None
            }
        );
    }

    /// Phase 2 Block 3:addvar / RFC 6902 add / 大小写不敏感 / 代码围栏 / 字符串化 patches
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
            PatchOp::Insert {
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
        let quoted =
            "仅在未走工具时才使用 `<UpdateVariable>` 文本协议作为回退。\n后续正文应完整保留。";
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
            PatchOp::Insert {
                path,
                value,
                reason,
            } => json!({
                "op": "insert", "path": path, "new": value,
                "reason": reason.as_deref(),
            }),
            PatchOp::Assign {
                path,
                key_or_index,
                value,
                reason,
            } => json!({
                "op": "assign", "path": path, "key": key_or_index, "new": value,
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
            PatchOp::RemoveItem {
                path,
                target,
                reason,
            } => json!({
                "op": "remove_item", "path": path, "new": target,
                "reason": reason.as_deref(),
            }),
            PatchOp::Move { from, to, reason } => json!({
                "op": "move", "path": to, "from": from, "new": Value::Null,
                "reason": reason.as_deref(),
            }),
            PatchOp::Copy { from, to, reason } => json!({
                "op": "copy", "path": to, "from": from, "new": Value::Null,
                "reason": reason.as_deref(),
            }),
            PatchOp::Test {
                path,
                value,
                reason,
            } => json!({
                "op": "test", "path": path, "new": value,
                "reason": reason.as_deref(),
            }),
        }
    }
}
