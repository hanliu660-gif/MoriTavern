// SillyTavern 人设面具(Persona)解析与导出(L1 老层 · parsing, 零上层依赖):
// 兼容两种上游来源:
//   1. ST 官方「Persona Management → Backup」导出的 `personas_*.json`
//   2. ST `data/<user>/settings.json` 内的 `power_user` 对象(含角色绑定 `connections`)
// 导出侧自动使用安全虚拟键(如 `kedai-<id>.png`),绝不输出失效的 `user-default.png` 引发 ST 红错。
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StPersonaRecord {
    /// ST 原始键名(通常为头像文件名,如 `alice.png`)
    pub avatar_key: String,
    /// 面具称呼
    pub name: String,
    /// 面具设定描述
    pub description: String,
    /// 与该面具绑定的角色标识列表(来自 ST `persona_descriptions[k].connections` type=character 的 id)
    pub char_links: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedStPersonas {
    pub items: Vec<StPersonaRecord>,
    pub default_avatar: Option<String>,
}

/// 从 ST `personas_*.json` 或 `settings.json` 中提取全部人设面具与角色锁。
pub fn parse_st_personas_json(raw: &Value) -> Result<ParsedStPersonas, String> {
    let root = raw
        .get("power_user")
        .filter(|v| v.is_object())
        .unwrap_or(raw);
    let Some(obj) = root.as_object() else {
        return Err("Persona JSON 必须是对象".into());
    };
    let personas_map = obj.get("personas").and_then(|v| v.as_object());
    let desc_map = obj.get("persona_descriptions").and_then(|v| v.as_object());
    if personas_map.is_none() && desc_map.is_none() {
        return Err("未找到 SillyTavern personas / persona_descriptions 字段".into());
    }

    let default_avatar = obj
        .get("default_persona")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    // 收集所有出现过的键并按字典序稳定遍历
    let mut keys: Vec<String> = Vec::new();
    if let Some(m) = personas_map {
        for k in m.keys() {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    if let Some(m) = desc_map {
        for k in m.keys() {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    keys.sort();

    let mut items = Vec::new();
    for key in keys {
        let name = personas_map
            .and_then(|m| m.get(&key))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let desc_entry = desc_map
            .and_then(|m| m.get(&key))
            .and_then(|v| v.as_object());
        let description = desc_entry
            .and_then(|d| d.get("description"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let mut char_links = Vec::new();
        if let Some(conns) = desc_entry
            .and_then(|d| d.get("connections"))
            .and_then(|v| v.as_array())
        {
            for c in conns {
                let kind = c.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if kind.eq_ignore_ascii_case("character") {
                    if let Some(cid) = c
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        char_links.push(cid.to_string());
                    }
                }
            }
        }
        // 跳过既无名又无描述的纯幽灵键(如旧版残存空 user-default.png)
        if name.is_empty() && description.is_empty() {
            continue;
        }
        let fallback_name = if name.is_empty() {
            key.trim_end_matches(".png")
                .trim_end_matches(".jpg")
                .trim_end_matches(".webp")
                .to_string()
        } else {
            name
        };
        items.push(StPersonaRecord {
            avatar_key: key,
            name: fallback_name,
            description,
            char_links,
        });
    }

    Ok(ParsedStPersonas {
        items,
        default_avatar,
    })
}

/// 将 Kedai 面具列表导出为 SillyTavern Persona Management 可直接 Restore 的 JSON。
/// 使用 `kedai-<id>.png` 安全键(绝不输出 `user-default.png` 引发 ST 缺头像红错)。
pub fn export_st_personas_json(items: &[(String, String, String)], default_id: &str) -> Value {
    let mut personas = Map::new();
    let mut descriptions = Map::new();
    let mut default_key = String::new();

    for (idx, (id, name, description)) in items.iter().enumerate() {
        let clean_name = name.trim();
        let clean_desc = description.trim();
        if clean_name.is_empty() && clean_desc.is_empty() {
            continue;
        }
        let safe_id: String = id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let key = if safe_id.is_empty() {
            format!("kedai-persona-{}.png", idx + 1)
        } else {
            format!("kedai-{safe_id}.png")
        };
        if id == default_id || default_key.is_empty() {
            default_key = key.clone();
        }
        personas.insert(
            key.clone(),
            Value::String(if clean_name.is_empty() {
                format!("Persona {}", idx + 1)
            } else {
                clean_name.to_string()
            }),
        );
        descriptions.insert(
            key,
            json!({
                "description": clean_desc,
                "position": 0,
                "depth": 2,
                "role": 0,
                "lorebook": "",
                "title": ""
            }),
        );
    }

    json!({
        "personas": Value::Object(personas),
        "persona_descriptions": Value::Object(descriptions),
        "default_persona": default_key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_settings_power_user_with_connections_and_skip_ghost() {
        let raw = json!({
            "power_user": {
                "personas": {
                    "qianxia.png": "千夏",
                    "user-default.png": ""
                },
                "persona_descriptions": {
                    "qianxia.png": {
                        "description": "银发旅人",
                        "connections": [
                            { "type": "character", "id": "Seraphina.png" },
                            { "type": "group", "id": "g1" }
                        ]
                    },
                    "user-default.png": { "description": "" }
                },
                "default_persona": "qianxia.png"
            }
        });
        let parsed = parse_st_personas_json(&raw).unwrap();
        assert_eq!(parsed.default_avatar.as_deref(), Some("qianxia.png"));
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].name, "千夏");
        assert_eq!(parsed.items[0].description, "银发旅人");
        assert_eq!(parsed.items[0].char_links, vec!["Seraphina.png"]);
    }

    #[test]
    fn export_and_reparse_roundtrip_avoids_user_default_png() {
        let items = vec![
            (
                "default".to_string(),
                "千夏".to_string(),
                "主角设定".to_string(),
            ),
            (
                "mask-2".to_string(),
                "旅人".to_string(),
                "异界来客".to_string(),
            ),
        ];
        let exported = export_st_personas_json(&items, "mask-2");
        let text = serde_json::to_string(&exported).unwrap();
        assert!(!text.contains("user-default.png"));
        let reparsed = parse_st_personas_json(&exported).unwrap();
        assert_eq!(reparsed.items.len(), 2);
        assert_eq!(reparsed.default_avatar.as_deref(), Some("kedai-mask-2.png"));
    }
}
