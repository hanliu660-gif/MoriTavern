// SillyTavern 聊天记录 .jsonl 双向互导(L1 老层 · parsing):
// 对齐 ST chats.js 契约:
//   - 导入:按行切分 → 先过滤空白行(尾部换行不炸整份) → 逐行 JSON 解析(任一行非法 = 整份拒收)
//         → 首行弹出作为 header({ user_name, character_name, create_date, chat_metadata })
//         → 其余行逐条映射为 StMessage(保真 swipes / swipe_id / send_date / extra)
//   - 导出:第 0 行写 header + 后续每行 1 条消息 JSON,以 `\n` 连接。
use crate::models::types::StMessage;
use serde_json::{json, Map, Value};

/// 解析后的 ST JSONL 聊天文件。
#[derive(Debug, Clone)]
pub struct ParsedStJsonl {
    pub user_name: String,
    pub character_name: String,
    pub create_date: String,
    pub chat_metadata: Value,
    pub messages: Vec<StMessage>,
}

/// 解析 SillyTavern `.jsonl` 聊天记录文本。
/// 严格遵守 ST 契约:空行过滤、首行作为 header、任一非空行非法则整份报错(不静默跳过坏行)。
pub fn parse_st_jsonl(text: &str) -> Result<ParsedStJsonl, String> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty())
        .collect();

    if lines.is_empty() {
        return Err("JSONL 文件为空".into());
    }

    let mut objects: Vec<(usize, Map<String, Value>)> = Vec::with_capacity(lines.len());
    for (line_no, raw) in lines {
        let v: Value = serde_json::from_str(raw)
            .map_err(|e| format!("JSONL 第 {line_no} 行 JSON 解析失败(整份已拒收): {e}"))?;
        let obj = v
            .as_object()
            .cloned()
            .ok_or_else(|| format!("JSONL 第 {line_no} 行不是 JSON 对象(整份已拒收)"))?;
        objects.push((line_no, obj));
    }

    // 弹出第 0 行作为文件头(若首行明显是消息而非 header,仍按 ST 规范 shift 弹出,不崩溃)
    let (_, header) = objects.remove(0);
    let user_name = header
        .get("user_name")
        .and_then(|v| v.as_str())
        .unwrap_or("User")
        .to_string();
    let character_name = header
        .get("character_name")
        .and_then(|v| v.as_str())
        .unwrap_or("Character")
        .to_string();
    let create_date = header
        .get("create_date")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let chat_metadata = header
        .get("chat_metadata")
        .cloned()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}));

    let mut messages = Vec::with_capacity(objects.len());
    for (line_no, obj) in objects {
        let is_user = obj
            .get("is_user")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let is_system = obj
            .get("is_system")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let role = if is_system {
            "system".to_string()
        } else if is_user {
            "user".to_string()
        } else if let Some(explicit) = obj.get("role").and_then(|v| v.as_str()) {
            match explicit.trim().to_ascii_lowercase().as_str() {
                "user" => "user".to_string(),
                "system" => "system".to_string(),
                _ => "assistant".to_string(),
            }
        } else {
            "assistant".to_string()
        };

        let content = obj
            .get("mes")
            .or_else(|| obj.get("content"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("JSONL 第 {line_no} 行缺少 mes/content 字段"))?
            .to_string();
        if content.is_empty() {
            return Err(format!("JSONL 第 {line_no} 行消息正文为空"));
        }

        let mut extra = obj
            .get("extra")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();

        if let Some(name) = obj.get("name").and_then(|v| v.as_str()) {
            if !name.is_empty() {
                extra
                    .entry("st_name".to_string())
                    .or_insert_with(|| Value::String(name.to_string()));
            }
        }
        if let Some(send_date) = obj.get("send_date").and_then(|v| v.as_str()) {
            if !send_date.is_empty() {
                extra
                    .entry("send_date".to_string())
                    .or_insert_with(|| Value::String(send_date.to_string()));
            }
        }
        if let Some(swipes) = obj.get("swipes").and_then(|v| v.as_array()) {
            let swipe_objs: Vec<Value> = swipes
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    if s.is_object() {
                        s.clone()
                    } else {
                        json!({
                            "swipe_id": i,
                            "content": s.as_str().unwrap_or(""),
                        })
                    }
                })
                .collect();
            if !swipe_objs.is_empty() {
                extra.insert("swipes".into(), Value::Array(swipe_objs));
            }
        }
        if let Some(swipe_id) = obj.get("swipe_id").and_then(|v| v.as_u64()) {
            extra.insert("swipe_id".into(), json!(swipe_id));
        }
        // 还原 ST / TauriTavern / 酒馆助手每楼层 MVU 变量快照（variables[swipe_id].stat_data）
        if !extra.contains_key("mvu") {
            let swipe_idx = obj.get("swipe_id").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let var_slot = match obj.get("variables") {
                Some(Value::Array(arr)) => arr.get(swipe_idx).or_else(|| arr.first()),
                Some(v @ Value::Object(_)) => Some(v),
                _ => None,
            };
            if let Some(stat_data) = var_slot
                .and_then(|v| v.get("stat_data"))
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
            {
                extra.insert("mvu".into(), json!({ "stat_data": stat_data }));
            }
        }

        messages.push(StMessage {
            id: None,
            role,
            content,
            extra: Some(Value::Object(extra)),
        });
    }

    Ok(ParsedStJsonl {
        user_name,
        character_name,
        create_date,
        chat_metadata,
        messages,
    })
}

/// 将会话消息列表导出为 SillyTavern 标准 `.jsonl` 文本(第 0 行 header + 逐行消息 JSON)。
pub fn format_st_jsonl(
    messages: &[StMessage],
    user_name: &str,
    character_name: &str,
    create_date: &str,
    chat_metadata: Option<&Value>,
) -> String {
    let mut lines = Vec::with_capacity(messages.len() + 1);
    let header = json!({
        "user_name": user_name,
        "character_name": character_name,
        "create_date": create_date,
        "chat_metadata": chat_metadata.cloned().unwrap_or_else(|| json!({})),
    });
    lines.push(header.to_string());

    for m in messages {
        let is_user = m.role == "user";
        let is_system = m.role == "system";
        let extra_obj = m
            .extra
            .as_ref()
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        let name = extra_obj
            .get("st_name")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                if is_user {
                    user_name.to_string()
                } else if is_system {
                    "System".to_string()
                } else {
                    character_name.to_string()
                }
            });
        let send_date = extra_obj
            .get("send_date")
            .and_then(|v| v.as_str())
            .unwrap_or(create_date);

        let swipes: Vec<String> = extra_obj
            .get("swipes")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|item| {
                        item.as_str()
                            .or_else(|| item.get("content").and_then(|c| c.as_str()))
                            .unwrap_or("")
                            .to_string()
                    })
                    .collect()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec![m.content.clone()]);

        let swipe_id = extra_obj
            .get("swipe_id")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let mut row = json!({
            "name": name,
            "is_user": is_user,
            "is_system": is_system,
            "send_date": send_date,
            "mes": m.content,
            "swipes": swipes,
            "swipe_id": swipe_id,
            "extra": Value::Object(extra_obj.clone()),
        });
        if let Some(stat_data) = extra_obj
            .get("mvu")
            .and_then(|v| v.get("stat_data"))
            .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
        {
            if let Some(map) = row.as_object_mut() {
                map.insert(
                    "variables".into(),
                    json!([{ "stat_data": stat_data }]),
                );
            }
        }
        lines.push(row.to_string());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonl_filters_blank_lines_and_roundtrips_swipes_and_metadata() {
        let raw = "\n{\"user_name\":\"千夏\",\"character_name\":\"星野\",\"create_date\":\"2026-12-04\",\"chat_metadata\":{\"note\":\"hi\"}}\n\n\
            {\"name\":\"星野\",\"is_user\":false,\"is_system\":false,\"send_date\":\"2026-12-04\",\"mes\":\"你好\",\"swipes\":[\"你好\",\"早安\"],\"swipe_id\":1,\"extra\":{\"mood\":\"happy\"}}\n\
            {\"name\":\"千夏\",\"is_user\":true,\"is_system\":false,\"send_date\":\"2026-12-04\",\"mes\":\"早安！\"}\n\n";
        let parsed = parse_st_jsonl(raw).expect("应解析含空行的 ST JSONL");
        assert_eq!(parsed.user_name, "千夏");
        assert_eq!(parsed.character_name, "星野");
        assert_eq!(parsed.chat_metadata["note"], json!("hi"));
        assert_eq!(parsed.messages.len(), 2);
        assert_eq!(parsed.messages[0].role, "assistant");
        assert_eq!(parsed.messages[0].content, "你好");
        assert_eq!(
            parsed.messages[0].extra.as_ref().unwrap()["swipe_id"],
            json!(1)
        );
        assert_eq!(parsed.messages[1].role, "user");

        let exported = format_st_jsonl(
            &parsed.messages,
            &parsed.user_name,
            &parsed.character_name,
            &parsed.create_date,
            Some(&parsed.chat_metadata),
        );
        let reparsed = parse_st_jsonl(&exported).expect("导出后应可无损回读");
        assert_eq!(reparsed.messages.len(), 2);
        assert_eq!(reparsed.messages[0].content, "你好");
        assert_eq!(reparsed.messages[1].content, "早安！");
    }

    #[test]
    fn jsonl_rejects_entire_file_if_any_line_is_corrupt() {
        let bad = "{\"user_name\":\"u\",\"character_name\":\"c\"}\n{\"mes\":\"ok\",\"is_user\":true}\n{broken json}\n";
        let err = parse_st_jsonl(bad).unwrap_err();
        assert!(err.contains("第 3 行"), "err: {err}");
    }

    #[test]
    fn jsonl_roundtrips_mvu_variables_stat_data_by_swipe_id() {
        let raw = "{\"user_name\":\"千夏\",\"character_name\":\"雨宮家\"}\n\
            {\"name\":\"雨宮家\",\"is_user\":false,\"mes\":\"晚安\",\"swipe_id\":1,\
            \"variables\":[{\"stat_data\":{\"好感\":10}},{\"stat_data\":{\"好感\":88,\"地点\":\"客厅\"}}]}\n";
        let parsed = parse_st_jsonl(raw).expect("应解析含 variables.stat_data 的 JSONL");
        assert_eq!(parsed.messages.len(), 1);
        let mvu = parsed.messages[0]
            .extra
            .as_ref()
            .and_then(|e| e.get("mvu"))
            .and_then(|m| m.get("stat_data"))
            .expect("应提取 swipe_id=1 对应的 stat_data");
        assert_eq!(mvu["好感"], json!(88));
        assert_eq!(mvu["地点"], json!("客厅"));

        let exported = format_st_jsonl(
            &parsed.messages,
            &parsed.user_name,
            &parsed.character_name,
            &parsed.create_date,
            Some(&parsed.chat_metadata),
        );
        let reparsed = parse_st_jsonl(&exported).expect("导出后应保留 MVU stat_data");
        let mvu2 = reparsed.messages[0]
            .extra
            .as_ref()
            .and_then(|e| e.get("mvu"))
            .and_then(|m| m.get("stat_data"))
            .expect("回读应保留 stat_data");
        assert_eq!(mvu2["好感"], json!(88));
        assert_eq!(mvu2["地点"], json!("客厅"));
    }
}
