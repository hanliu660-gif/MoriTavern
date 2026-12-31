use super::{agent_tools::ToolDeps, registry::ToolRegistry};
use crate::models::types::{ToolContext, ToolDefinition};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn register_read(registry: &ToolRegistry, deps: Arc<ToolDeps>) {
    registry.register(
        ToolDefinition {
            name: "read".into(),
            description: "查询当前角色的设定或此角色启用的世界书条目。".into(),
            parameters: json!({
                "type": "object", "additionalProperties": false,
                "properties": {
                    "type": {"type": "string", "enum": ["world_book", "character_prompt"]},
                    "name": {"type":"string", "description": "按词条标题筛选"},
                    "keywords": {"type":"array", "items":{"type":"string"}, "maxItems": 16}
                },
                "required": ["type"]
            }),
        },
        Arc::new(move |args: Value, ctx: ToolContext| {
            let deps = deps.clone();
            Box::pin(async move {
                let result = match args.get("type").and_then(Value::as_str) {
                    Some("world_book") => {
                        let name = args.get("name").and_then(Value::as_str).unwrap_or("");
                        let keywords: Vec<_> = args
                            .get("keywords")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .take(16)
                            .filter_map(Value::as_str)
                            .map(|key| key.to_lowercase())
                            .filter(|key| !key.is_empty())
                            .collect();
                        read_world_book(&deps, &ctx, name, &keywords)?
                    }
                    Some("character_prompt") => read_character_prompt(&deps, &ctx)?,
                    _ => return Err("仅可查询当前角色设定或世界书".into()),
                };
                Ok(result.chars().take(32000).collect())
            })
        }),
    );
}

fn read_world_book(
    deps: &ToolDeps,
    ctx: &ToolContext,
    name: &str,
    keywords: &[String],
) -> Result<String, String> {
    let mut entries: Vec<crate::parsing::world_book::WorldEntry> = Vec::new();
    if let Some(raw) = deps
        .characters
        .get(&ctx.character_id)
        .and_then(|c| c.data_raw)
    {
        entries.extend(crate::parsing::world_book::character_book_entries(&raw));
    }
    entries.extend(
        deps.world_books
            .collect_entries_for_character(&ctx.character_id),
    );
    let name_lower = name.to_lowercase();
    let mut parts: Vec<String> = Vec::new();
    for e in entries {
        if !e.enabled || e.content.trim().is_empty() {
            continue;
        }
        let comment_lower = e.comment.to_lowercase();
        if !name_lower.is_empty() && !comment_lower.contains(&name_lower) {
            continue;
        }
        if !keywords.is_empty() {
            let hay: String = format!(
                "{} {} {} {}",
                e.comment,
                e.keys.join(" "),
                e.regex.clone().unwrap_or_default(),
                e.content
            );
            let hay_lower = hay.to_lowercase();
            if !keywords.iter().any(|k| hay_lower.contains(k)) {
                continue;
            }
        }
        parts.push(format!("[{}]\n{}", e.comment, e.content.trim()));
    }
    if parts.is_empty() {
        return Err("未命中任何世界书条目".into());
    }
    Ok(parts.join("\n\n"))
}

fn read_character_prompt(deps: &ToolDeps, ctx: &ToolContext) -> Result<String, String> {
    let c = deps.characters.get(&ctx.character_id).ok_or("角色不存在")?;
    let mut out = format!("角色名: {}\n", c.chara_name);
    if !c.description.trim().is_empty() {
        out.push_str(&format!("\n角色设定:\n{}\n", c.description.trim()));
    }
    if let Some(fm) = c.first_mes.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("\n开场白(first_mes):\n{fm}\n"));
    }
    Ok(out)
}
