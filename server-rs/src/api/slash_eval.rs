// STscript 后端求值端点:POST /api/sessions/{id}/slash (及 /api/chat/sessions/{id}/slash 别名)。
//
// 职责:
//   1) 加载会话对应的角色卡名称/设定、当前生效用户面具名称、会话本地变量(session_vars +
//      session_assistant_vars)与全局变量(scope_variables.global);
//   2) 通过 state.slash (SlashRegistry + STscript 引擎)执行脚本,捕获输出(outputs)与
//      /event-emit 事件(events);
//   3) 若本地/全局变量发生变更,落库持久化并返回变更标记与最新快照。
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{db_err, internal, not_found};
use crate::parsing::scopes::{Scope, ScopeVars};
use crate::slash::SlashEvalContext;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct SlashEvalBody {
    #[serde(default)]
    pub script: String,
    #[serde(default)]
    pub pipe: Option<String>,
}

fn extract_card_str(data_raw: Option<&Value>, key: &str) -> String {
    let Some(raw) = data_raw else {
        return String::new();
    };
    raw.get("data")
        .and_then(|d| d.get(key))
        .or_else(|| raw.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn build_session_vars_snapshot(
    chat_flat: &HashMap<String, String>,
    chat_tree: &Value,
) -> Value {
    let mut merged = Map::new();
    for (k, v) in chat_flat {
        merged.insert(k.clone(), Value::String(v.clone()));
    }
    if let Some(obj) = chat_tree.as_object() {
        for (k, v) in obj {
            merged.insert(k.clone(), v.clone());
        }
    }
    Value::Object(merged)
}

fn normalize_object(v: Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(map),
        _ => Value::Object(Map::new()),
    }
}

/// POST /api/sessions/{id}/slash:在指定会话上下文中执行 STscript 脚本文本。
pub async fn eval_slash(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<SlashEvalBody>,
) -> Response {
    let sessions = state.sessions.clone();
    let characters = state.characters.clone();
    let user_persona = state.user_persona.clone();
    let slash = state.slash.clone();
    let sid = session_id.clone();
    let script = body.script;
    let initial_pipe = body.pipe.unwrap_or_default();

    let outcome = state
        .db_call(move || -> Result<Option<Value>, String> {
            let Some(session) = sessions.get(&sid) else {
                return Ok(None);
            };
            let char_rec = characters.get(&session.character_id);
            let character_name = char_rec
                .as_ref()
                .map(|c| {
                    if c.chara_name.trim().is_empty() {
                        c.name.clone()
                    } else {
                        c.chara_name.clone()
                    }
                })
                .unwrap_or_default();
            let character_description = char_rec
                .as_ref()
                .map(|c| c.description.clone())
                .unwrap_or_default();
            let data_raw = char_rec.as_ref().and_then(|c| c.data_raw.as_ref());
            let personality = extract_card_str(data_raw, "personality");
            let scenario = extract_card_str(data_raw, "scenario");
            let mes_example = extract_card_str(data_raw, "mes_example");

            let resolved_persona = user_persona
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get()
                .resolve_for_character(Some(&session.character_id));
            let user_name = resolved_persona
                .user_name()
                .unwrap_or("用户")
                .to_string();
            let user_description = if resolved_persona.enabled {
                resolved_persona.description
            } else {
                String::new()
            };

            let orig_flat = sessions.load_session_vars(&sid);
            let orig_tree_vars = sessions.load_assistant_vars(&sid);
            let orig_tree = orig_tree_vars.tree().clone();
            let orig_global = normalize_object(
                sessions
                    .load_scope_variables("global", "")
                    .unwrap_or_else(|| json!({})),
            );

            let mut scope_vars = ScopeVars::new();
            scope_vars.sync_chat_flat(&orig_flat);
            scope_vars.sync_chat_tree(&orig_tree_vars);
            scope_vars.with_scope(Scope::Global, "", orig_global.clone());
            scope_vars.set_character_scope_id(Some(session.character_id.clone()));
            if let Some(ch_vars) = sessions.load_scope_variables("character", &session.character_id)
            {
                scope_vars.with_scope(Scope::Character, &session.character_id, ch_vars);
            }

            let eval_ctx = SlashEvalContext {
                character_name,
                character_description,
                user_name,
                user_description,
                personality,
                scenario,
                mes_example,
                initial_pipe,
            };

            let Some(result) = slash.execute_with_context(&script, &mut scope_vars, &eval_ctx)
            else {
                let session_vars = build_session_vars_snapshot(&orig_flat, &orig_tree);
                return Ok(Some(json!({
                    "ok": false,
                    "error": format!("未知 Slash 命令: {}", script.trim()),
                    "pipe": "",
                    "outputs": [],
                    "events": [],
                    "variables_changed": false,
                    "session_vars": session_vars,
                    "global_vars": orig_global,
                })));
            };

            let flat_changed = scope_vars.chat_flat != orig_flat;
            let tree_changed = scope_vars.chat_tree.tree() != &orig_tree;
            let new_global = normalize_object(
                scope_vars
                    .scope_data(Scope::Global, "")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            );
            let global_changed = new_global != orig_global;
            let variables_changed = flat_changed || tree_changed || global_changed;

            if flat_changed {
                sessions.save_session_vars(&sid, &scope_vars.chat_flat);
            }
            if tree_changed {
                sessions.save_assistant_vars(&sid, &scope_vars.chat_tree)?;
                sessions.save_scope_variables("chat", &sid, scope_vars.chat_tree.tree());
            }
            if global_changed {
                sessions.save_scope_variables("global", "", &new_global);
            }

            let session_vars =
                build_session_vars_snapshot(&scope_vars.chat_flat, scope_vars.chat_tree.tree());

            Ok(Some(json!({
                "ok": true,
                "pipe": result.pipe,
                "outputs": result.outputs,
                "events": result.events,
                "variables_changed": variables_changed,
                "session_vars": session_vars,
                "global_vars": new_global,
            })))
        })
        .await;

    match outcome {
        Err(e) => db_err(&e),
        Ok(Err(e)) => internal(&e),
        Ok(Ok(None)) => not_found("会话不存在"),
        Ok(Ok(Some(payload))) => Json(payload).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_session_vars_merges_flat_and_tree() {
        let mut flat = HashMap::new();
        flat.insert("hp".into(), "100".into());
        let tree = json!({ "hero": { "mp": 50 } });
        let snap = build_session_vars_snapshot(&flat, &tree);
        assert_eq!(snap["hp"], json!("100"));
        assert_eq!(snap["hero"]["mp"], json!(50));
    }

    #[test]
    fn extract_card_str_prefers_v2_data_block_then_top_level() {
        let raw = json!({ "personality": "top", "data": { "personality": "nested", "scenario": "tavern" } });
        assert_eq!(extract_card_str(Some(&raw), "personality"), "nested");
        assert_eq!(extract_card_str(Some(&raw), "scenario"), "tavern");
        assert_eq!(extract_card_str(Some(&raw), "missing"), "");
        assert_eq!(extract_card_str(None, "personality"), "");
    }
}
