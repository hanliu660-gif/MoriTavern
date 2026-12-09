//! 剧情联动小手机 HTTP 接口（Phase 4.2：朋友圈 / 角色内心日记 / 小剧场番外）。
//!   GET    /api/phone-sim/config
//!   PUT    /api/phone-sim/config
//!   GET    /api/phone-sim/session/{session_id}
//!   POST   /api/phone-sim/session/{session_id}/moment
//!   POST   /api/phone-sim/session/{session_id}/moment/{moment_id}/like
//!   POST   /api/phone-sim/session/{session_id}/moment/{moment_id}/comment
//!   POST   /api/phone-sim/session/{session_id}/diary
//!   POST   /api/phone-sim/session/{session_id}/theater
//!   DELETE /api/phone-sim/session/{session_id}/item/{kind}/{item_id}

use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{err_status, validation};
use crate::connectors::Connector;
use crate::models::types::{GenerationParams, LlmStreamChunk};
use crate::services::compaction_prefs::clean_message_for_compaction;
use crate::services::group_chat_service::avatar_basename;
use crate::services::phone_sim_service::{
    build_diary_prompt, build_moment_prompt, build_moment_reply_prompt, build_theater_prompt,
    extract_json_object, load_session_phone_data, resolve_author_override, sanitize_npc_likes,
    save_session_phone_data, MiniTheaterEntry, MomentComment, PhoneMoment, PhoneSimConfig,
    SecretDiaryEntry,
};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct GenerateMomentBody {
    #[serde(default)]
    pub character_id: Option<String>,
}

#[derive(Deserialize)]
pub struct CommentMomentBody {
    pub content: String,
}

#[derive(Deserialize)]
pub struct GenerateTheaterBody {
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub character_id: Option<String>,
}

async fn resolve_phone_connector(
    state: &AppState,
    cfg: &PhoneSimConfig,
) -> Result<Connector, String> {
    let (cid_owned, m_ov_owned) = crate::services::aux_api_service::effective_aux_target(
        &state.config.data_dir,
        &cfg.connection_id,
        &cfg.model_override,
    );
    let cid = cid_owned.as_str();
    let m_ov = m_ov_owned.as_str();
    let profile = {
        let s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        if !cid.is_empty() {
            s.connections.iter().find(|c| c.id == cid).cloned()
        } else if !m_ov.is_empty() {
            let active_id = s.active_connection_id.as_deref().unwrap_or("");
            s.connections
                .iter()
                .find(|c| c.id == active_id)
                .or_else(|| s.connections.iter().find(|c| c.enabled))
                .or_else(|| s.connections.first())
                .cloned()
        } else {
            None
        }
    };
    let conn = if let Some(mut p) = profile {
        if !m_ov.is_empty() {
            p.id = format!("{}::phone::{}", p.id, m_ov);
            p.model = m_ov.to_string();
        }
        state.engine.connector_pool.connector_for(&p)
    } else {
        state.engine.connector.read().await.clone()
    };
    if conn.type_name() != "mock" && conn.model().trim().is_empty() {
        return Err("未指定可用模型，请在设置或小手机偏好中配置连接".into());
    }
    Ok(conn)
}

async fn run_phone_llm(
    state: &AppState,
    cfg: &PhoneSimConfig,
    sys_prompt: &str,
    user_prompt: &str,
    max_tokens: u32,
    expect_json: bool,
) -> Result<String, String> {
    let conn = resolve_phone_connector(state, cfg).await?;
    let sw = crate::services::background_llm::resolve_background_framing(
        &state.config.data_dir,
        &state.prompt_inject,
        "",
        "用户",
    );
    let tail_rule = if expect_json {
        "严格按系统提示要求的 JSON 格式输出，严禁输出任何思考标签、选项标签或正文外包裹标签。"
    } else {
        "只输出角色的一句自然口语回复正文，不要输出 JSON、思考标签、引号或人名前缀。"
    };
    let msgs = crate::services::background_llm::build_background_sandwich(
        &sw,
        sys_prompt,
        user_prompt,
        tail_rule,
    );
    let (_abort_tx, abort_rx) = tokio::sync::watch::channel(false);
    let params = GenerationParams {
        temperature: 0.85,
        top_p: 0.95,
        max_tokens,
        stop: None,
        tools: Vec::new(),
        max_tool_rounds: None,
        tool_choice: crate::models::types::ToolChoice::None,
        connection_id: None,
        parallel_tool_calls: None,
        step_budget: None,
        semantic_guard: None,
        response_format: None,
        focused_action: false,
        reasoning_effort: None,
    };
    let chunks = conn
        .generate(&msgs, params, abort_rx)
        .await
        .map_err(|e| e.to_string())?;
    let mut text = String::new();
    for ch in chunks {
        if let LlmStreamChunk::Token(t) = ch {
            text.push_str(&t);
        }
    }
    if let Some(reason) = crate::services::background_llm::detect_upstream_refusal(&text) {
        return Err(reason.to_string());
    }
    let text = crate::services::background_llm::sanitize_background_output(&text);
    let cleaned = clean_message_for_compaction(&text);
    if cleaned.is_empty() {
        return Err("副模型返回空内容，请重试".into());
    }
    Ok(cleaned)
}

fn load_story_context(
    state: &AppState,
    session_id: &str,
    override_char_id: Option<&str>,
) -> Result<(String, String, Option<String>, String, String), String> {
    let session = state
        .sessions
        .get(session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    let target_cid = override_char_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&session.character_id);
    let ch = state
        .characters
        .get(target_cid)
        .or_else(|| state.characters.get(&session.character_id));
    let author_name = ch
        .as_ref()
        .map(|c| {
            if c.chara_name.trim().is_empty() {
                c.name.clone()
            } else {
                c.chara_name.clone()
            }
        })
        .unwrap_or_else(|| "角色".to_string());
    let author_desc: String = ch
        .as_ref()
        .map(|c| c.description.chars().take(360).collect())
        .unwrap_or_default();
    let author_avatar = ch
        .as_ref()
        .and_then(|c| avatar_basename(c.avatar_path.as_deref()));

    let user_name = state
        .user_persona
        .lock()
        .ok()
        .and_then(|p| {
            p.get()
                .resolve_for_character(Some(&session.character_id))
                .user_name()
                .map(str::to_string)
        })
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "你".to_string());

    let scripts = crate::services::background_llm::load_enabled_prompt_regex(Some(&state.regex));
    let msgs = state.sessions.get_messages(session_id);
    let recent: String = msgs
        .iter()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .enumerate()
        .map(|(i, m)| {
            let speaker = if m.role == "user" {
                user_name.as_str()
            } else {
                m.extra
                    .get("speaker_name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&author_name)
            };
            let masked = crate::services::background_llm::apply_prompt_regex_for_background(
                &m.role,
                &m.content,
                8usize.saturating_sub(i + 1) as u32,
                &scripts,
                &author_name,
                &user_name,
            );
            let body: String = clean_message_for_compaction(&masked)
                .chars()
                .take(420)
                .collect();
            format!("{speaker}: {body}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let story = if recent.trim().is_empty() {
        format!("（刚刚开启与「{author_name}」的初次相遇）")
    } else {
        recent
    };
    Ok((author_name, author_desc, author_avatar, user_name, story))
}

pub async fn get_config(State(state): State<Arc<AppState>>) -> Response {
    let cfg = PhoneSimConfig::load(&state.config.data_dir);
    Json(json!({ "ok": true, "config": cfg })).into_response()
}

pub async fn update_config(
    State(state): State<Arc<AppState>>,
    JsonBody(cfg): JsonBody<PhoneSimConfig>,
) -> Response {
    match cfg.save(&state.config.data_dir) {
        Ok(()) => {
            Json(json!({ "ok": true, "config": PhoneSimConfig::load(&state.config.data_dir) }))
                .into_response()
        }
        Err(e) => err_status(&e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

pub async fn get_session_phone(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Response {
    let cfg = PhoneSimConfig::load(&state.config.data_dir);
    let data = load_session_phone_data(&state.config.data_dir, &session_id);
    Json(json!({ "ok": true, "config": cfg, "data": data })).into_response()
}

pub async fn generate_moment(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<GenerateMomentBody>,
) -> Response {
    let cfg = PhoneSimConfig::load(&state.config.data_dir);
    let (author_name, author_desc, author_avatar, user_name, story) =
        match load_story_context(&state, &session_id, body.character_id.as_deref()) {
            Ok(v) => v,
            Err(e) => return validation(e),
        };
    let (sys, usr) = build_moment_prompt(&author_name, &author_desc, &user_name, &story);
    let raw = match run_phone_llm(&state, &cfg, &sys, &usr, 1024, true).await {
        Ok(t) => t,
        Err(e) => return err_status(format!("生成朋友圈失败: {e}"), StatusCode::BAD_GATEWAY),
    };
    let (resolved_author, content, location, mood, npc_likes) = match extract_json_object(&raw) {
        Some(obj) => {
            let author = resolve_author_override(
                obj.get("author").and_then(|v| v.as_str()),
                &author_name,
                &user_name,
            );
            let c = obj
                .get("content")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&raw)
                .to_string();
            let loc = obj
                .get("location")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let m = obj
                .get("mood")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let raw_likes: Vec<String> = obj
                .get("npc_likes")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let likes = sanitize_npc_likes(raw_likes, &author, &author_name, &user_name);
            (author, c, loc, m, likes)
        }
        None => (
            author_name.clone(),
            raw.chars().take(260).collect(),
            String::new(),
            "日常".to_string(),
            Vec::new(),
        ),
    };
    let moment = PhoneMoment {
        id: uuid::Uuid::new_v4().to_string(),
        author_name: resolved_author,
        author_avatar,
        content,
        location,
        mood,
        liked_by_user: false,
        likes: npc_likes,
        comments: Vec::new(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    let mut data = load_session_phone_data(&state.config.data_dir, &session_id);
    data.moments.insert(0, moment.clone());
    data.moments.truncate(60);
    if let Err(e) = save_session_phone_data(&state.config.data_dir, &session_id, &data) {
        return err_status(&e, StatusCode::INTERNAL_SERVER_ERROR);
    }
    Json(json!({ "ok": true, "moment": moment, "data": data })).into_response()
}

pub async fn toggle_like_moment(
    State(state): State<Arc<AppState>>,
    Path((session_id, moment_id)): Path<(String, String)>,
) -> Response {
    let mut data = load_session_phone_data(&state.config.data_dir, &session_id);
    let user_name = state
        .sessions
        .get(&session_id)
        .and_then(|s| {
            state.user_persona.lock().ok().and_then(|p| {
                p.get()
                    .resolve_for_character(Some(&s.character_id))
                    .user_name()
                    .map(str::to_string)
            })
        })
        .unwrap_or_else(|| "我".to_string());
    let Some(m) = data.moments.iter_mut().find(|x| x.id == moment_id) else {
        return err_status("未找到该条朋友圈", StatusCode::NOT_FOUND);
    };
    m.liked_by_user = !m.liked_by_user;
    // 清理可能遗留的重复用户称呼（如「我」与人设名同时存在）
    m.likes.retain(|n| n != &user_name && n != "我");
    if m.liked_by_user {
        m.likes.insert(0, user_name);
    }
    if let Err(e) = save_session_phone_data(&state.config.data_dir, &session_id, &data) {
        return err_status(&e, StatusCode::INTERNAL_SERVER_ERROR);
    }
    Json(json!({ "ok": true, "data": data })).into_response()
}

pub async fn comment_moment(
    State(state): State<Arc<AppState>>,
    Path((session_id, moment_id)): Path<(String, String)>,
    JsonBody(body): JsonBody<CommentMomentBody>,
) -> Response {
    let comment_text = body.content.trim().to_string();
    if comment_text.is_empty() {
        return validation("评论内容不能为空");
    }
    let cfg = PhoneSimConfig::load(&state.config.data_dir);
    let (_, author_desc, _, user_name, recent_story) =
        match load_story_context(&state, &session_id, None) {
            Ok(v) => v,
            Err(e) => return validation(e),
        };
    let mut data = load_session_phone_data(&state.config.data_dir, &session_id);
    let Some((author_name, moment_content, existing_comments)) = data
        .moments
        .iter()
        .find(|x| x.id == moment_id)
        .map(|m| (m.author_name.clone(), m.content.clone(), m.comments.clone()))
    else {
        return err_status("未找到该条朋友圈", StatusCode::NOT_FOUND);
    };

    let user_comment = MomentComment {
        id: uuid::Uuid::new_v4().to_string(),
        author: user_name.clone(),
        is_user: true,
        content: comment_text.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    let (sys, usr) = build_moment_reply_prompt(
        &author_name,
        &author_desc,
        &user_name,
        &moment_content,
        &existing_comments,
        &comment_text,
        &recent_story,
    );
    // 评论回复给足 1024 token（兼容思考型副模型），且绝不静默吞错
    let (reply_opt, reply_error) = match run_phone_llm(&state, &cfg, &sys, &usr, 1024, false).await
    {
        Ok(raw) => {
            // 兜底：若模型仍返回 JSON（如 {"reply":"..."} / {"content":"..."}），自动提取正文
            let unpacked = extract_json_object(&raw)
                .and_then(|obj| {
                    obj.get("reply")
                        .or_else(|| obj.get("content"))
                        .or_else(|| obj.get("text"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
                .unwrap_or(raw);
            let cleaned = unpacked
                .trim()
                .trim_matches('"')
                .trim_matches('“')
                .trim_matches('”')
                .to_string();
            if cleaned.is_empty() {
                (None, Some("副模型返回空回复，请重试".to_string()))
            } else {
                (Some(cleaned), None)
            }
        }
        Err(e) => {
            tracing::warn!(session_id = %session_id, error = %e, "剧情小手机朋友圈评论回复失败");
            (None, Some(e))
        }
    };

    if let Some(m) = data.moments.iter_mut().find(|x| x.id == moment_id) {
        m.comments.push(user_comment);
        if let Some(reply_text) = reply_opt {
            m.comments.push(MomentComment {
                id: uuid::Uuid::new_v4().to_string(),
                author: author_name,
                is_user: false,
                content: reply_text,
                created_at: chrono::Utc::now().to_rfc3339(),
            });
        }
    }
    if let Err(e) = save_session_phone_data(&state.config.data_dir, &session_id, &data) {
        return err_status(&e, StatusCode::INTERNAL_SERVER_ERROR);
    }
    Json(json!({ "ok": true, "data": data, "reply_error": reply_error })).into_response()
}

pub async fn generate_diary(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<GenerateMomentBody>,
) -> Response {
    let cfg = PhoneSimConfig::load(&state.config.data_dir);
    let (author_name, author_desc, _, user_name, story) =
        match load_story_context(&state, &session_id, body.character_id.as_deref()) {
            Ok(v) => v,
            Err(e) => return validation(e),
        };
    let (sys, usr) = build_diary_prompt(&author_name, &author_desc, &user_name, &story);
    let raw = match run_phone_llm(&state, &cfg, &sys, &usr, 1200, true).await {
        Ok(t) => t,
        Err(e) => return err_status(format!("生成内心日记失败: {e}"), StatusCode::BAD_GATEWAY),
    };
    let (resolved_author, title, mood, content) = match extract_json_object(&raw) {
        Some(obj) => (
            resolve_author_override(
                obj.get("author").and_then(|v| v.as_str()),
                &author_name,
                &user_name,
            ),
            obj.get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("私密备忘")
                .trim()
                .to_string(),
            obj.get("mood")
                .and_then(|v| v.as_str())
                .unwrap_or("心事")
                .trim()
                .to_string(),
            obj.get("content")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&raw)
                .to_string(),
        ),
        None => (
            author_name.clone(),
            "此刻心声".to_string(),
            "微妙".to_string(),
            raw,
        ),
    };
    let entry = SecretDiaryEntry {
        id: uuid::Uuid::new_v4().to_string(),
        author_name: resolved_author,
        title,
        mood,
        content,
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    let mut data = load_session_phone_data(&state.config.data_dir, &session_id);
    data.diaries.insert(0, entry.clone());
    data.diaries.truncate(40);
    if let Err(e) = save_session_phone_data(&state.config.data_dir, &session_id, &data) {
        return err_status(&e, StatusCode::INTERNAL_SERVER_ERROR);
    }
    Json(json!({ "ok": true, "diary": entry, "data": data })).into_response()
}

pub async fn generate_theater(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<GenerateTheaterBody>,
) -> Response {
    let cfg = PhoneSimConfig::load(&state.config.data_dir);
    let (author_name, author_desc, _, user_name, story) =
        match load_story_context(&state, &session_id, body.character_id.as_deref()) {
            Ok(v) => v,
            Err(e) => return validation(e),
        };
    let theme = if body.theme.trim().is_empty() {
        "雨夜独处".to_string()
    } else {
        body.theme.trim().chars().take(60).collect()
    };
    let (sys, usr) = build_theater_prompt(&author_name, &author_desc, &user_name, &theme, &story);
    let raw = match run_phone_llm(&state, &cfg, &sys, &usr, 1800, true).await {
        Ok(t) => t,
        Err(e) => return err_status(format!("生成小剧场失败: {e}"), StatusCode::BAD_GATEWAY),
    };
    let (title, content) = match extract_json_object(&raw) {
        Some(obj) => (
            obj.get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(&theme)
                .trim()
                .to_string(),
            obj.get("content")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&raw)
                .to_string(),
        ),
        None => (theme.clone(), raw),
    };
    let entry = MiniTheaterEntry {
        id: uuid::Uuid::new_v4().to_string(),
        theme,
        title,
        content,
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    let mut data = load_session_phone_data(&state.config.data_dir, &session_id);
    data.theaters.insert(0, entry.clone());
    data.theaters.truncate(40);
    if let Err(e) = save_session_phone_data(&state.config.data_dir, &session_id, &data) {
        return err_status(&e, StatusCode::INTERNAL_SERVER_ERROR);
    }
    Json(json!({ "ok": true, "theater": entry, "data": data })).into_response()
}

pub async fn delete_item(
    State(state): State<Arc<AppState>>,
    Path((session_id, kind, item_id)): Path<(String, String, String)>,
) -> Response {
    let mut data = load_session_phone_data(&state.config.data_dir, &session_id);
    match kind.as_str() {
        "moment" => data.moments.retain(|x| x.id != item_id),
        "diary" => data.diaries.retain(|x| x.id != item_id),
        "theater" => data.theaters.retain(|x| x.id != item_id),
        _ => return validation("未知条目类型"),
    }
    if let Err(e) = save_session_phone_data(&state.config.data_dir, &session_id, &data) {
        return err_status(&e, StatusCode::INTERNAL_SERVER_ERROR);
    }
    Json(json!({ "ok": true, "data": data })).into_response()
}
