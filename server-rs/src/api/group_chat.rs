//! 多角色群聊 HTTP 接口（Phase 4.1）：
//!   GET    /api/group-chat                 — 列出全部群聊
//!   POST   /api/group-chat                 — 创建新群聊（自动建首成员会话并挂载群配置）
//!   GET    /api/group-chat/{session_id}    — 查询指定会话的群聊配置与成员信息
//!   PUT    /api/group-chat/{session_id}    — 新增或更新群成员 / 策略 / 禁言 / 点将
//!   POST   /api/group-chat/{session_id}/next — 快捷点将（设置下一位发言人）
//!   DELETE /api/group-chat/{session_id}    — 解散群聊元数据（保留原聊天记录）

use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{err_status, validation};
use crate::services::group_chat_service::{
    avatar_basename, default_generation_mode, default_merge_worldbooks, GroupChatConfig,
    GroupMemberView,
};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct CreateGroupBody {
    #[serde(default)]
    pub name: String,
    pub member_ids: Vec<String>,
    #[serde(default)]
    pub strategy: String,
    #[serde(default)]
    pub generation_mode: Option<String>,
    #[serde(default)]
    pub muted_ids: Vec<String>,
    #[serde(default)]
    pub greeting: Option<String>,
    /// 可选：直接选用指定成员卡的 first_mes 作为群聊开场白
    #[serde(default)]
    pub greeting_character_id: Option<String>,
    /// 可选：独立群聊舞台背景/共同场景
    #[serde(default)]
    pub stage_prompt: String,
    /// 是否合并各成员世界书（默认 true；混搭重型 RPG 卡时可关）
    #[serde(default)]
    pub merge_worldbooks: Option<bool>,
}

#[derive(Deserialize)]
pub struct UpdateGroupBody {
    #[serde(default)]
    pub name: String,
    pub member_ids: Vec<String>,
    #[serde(default)]
    pub strategy: String,
    #[serde(default)]
    pub generation_mode: Option<String>,
    #[serde(default)]
    pub next_speaker_id: Option<String>,
    #[serde(default)]
    pub muted_ids: Vec<String>,
    #[serde(default)]
    pub stage_prompt: Option<String>,
    #[serde(default)]
    pub merge_worldbooks: Option<bool>,
}

#[derive(Deserialize, Default)]
pub struct DeleteGroupQuery {
    /// 转为单人聊时指定保留的单角色 ID（同步迁移 session.character_id）
    #[serde(default)]
    pub keep_character_id: Option<String>,
    /// 为 true 时同时彻底删除该群聊会话与消息记录（快捷删除群聊）
    #[serde(default)]
    pub delete_session: bool,
}

#[derive(Deserialize)]
pub struct SetNextSpeakerBody {
    #[serde(default)]
    pub speaker_id: Option<String>,
}

fn resolve_member_views(state: &AppState, cfg: &GroupChatConfig) -> Vec<GroupMemberView> {
    cfg.member_ids
        .iter()
        .filter_map(|id| {
            let ch = state.characters.get(id)?;
            Some(GroupMemberView {
                id: ch.id.clone(),
                name: ch.name.clone(),
                chara_name: if ch.chara_name.trim().is_empty() {
                    ch.name.clone()
                } else {
                    ch.chara_name.clone()
                },
                avatar_file: avatar_basename(ch.avatar_path.as_deref()),
                muted: cfg.muted_ids.iter().any(|m| m == id),
            })
        })
        .collect()
}

pub async fn list_groups(State(state): State<Arc<AppState>>) -> Response {
    let groups = {
        state
            .group_chat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list()
    };
    let items: Vec<_> = groups
        .into_iter()
        .map(|g| {
            let members = resolve_member_views(&state, &g);
            let session = state.sessions.get(&g.session_id);
            json!({
                "session_id": g.session_id,
                "character_id": session.as_ref().map(|s| s.character_id.clone()).unwrap_or_else(|| g.member_ids.first().cloned().unwrap_or_default()),
                "name": g.name,
                "strategy": g.strategy,
                "generation_mode": g.generation_mode,
                "member_ids": g.member_ids,
                "muted_ids": g.muted_ids,
                "stage_prompt": g.stage_prompt,
                "merge_worldbooks": g.merge_worldbooks,
                "next_speaker_id": g.next_speaker_id,
                "last_speaker_id": g.last_speaker_id,
                "updated_at": g.updated_at,
                "members": members,
            })
        })
        .collect();
    Json(json!({ "ok": true, "groups": items })).into_response()
}

pub async fn create_group(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CreateGroupBody>,
) -> Response {
    let mut member_ids = Vec::new();
    for id in body.member_ids {
        let clean = id.trim().to_string();
        if !clean.is_empty()
            && !member_ids.contains(&clean)
            && state.characters.get(&clean).is_some()
        {
            member_ids.push(clean);
        }
    }
    if member_ids.len() < 2 {
        return validation("请至少选择 2 位已存在的角色卡组成群聊");
    }
    let host_char_id = member_ids[0].clone();
    let group_name = if body.name.trim().is_empty() {
        let names: Vec<String> = member_ids
            .iter()
            .take(3)
            .filter_map(|id| state.characters.get(id).map(|c| c.chara_name))
            .collect();
        format!("群聊 · {}", names.join(" / "))
    } else {
        body.name.trim().chars().take(48).collect()
    };

    let session = match state.sessions.create(&host_char_id, Some(&group_name)) {
        Ok(s) => s,
        Err(e) => {
            return err_status(
                format!("创建群聊会话失败: {e}"),
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    };

    // 写入群聊开场白：自定义文案 > 选定成员卡 first_mes > 简短入场提示
    let mut opening_extra = json!({ "group_opening": true });
    let opening = if let Some(custom) = body
        .greeting
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        custom.to_string()
    } else if let Some(gcid) = body
        .greeting_character_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty() && member_ids.iter().any(|m| m == id))
    {
        if let Some(ch) = state.characters.get(gcid) {
            let first_mes = ch
                .data_raw
                .as_ref()
                .and_then(|r| {
                    r.get("first_mes")
                        .or_else(|| r.get("data").and_then(|d| d.get("first_mes")))
                        .and_then(|v| v.as_str())
                })
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(fm) = first_mes {
                let sname = if ch.chara_name.trim().is_empty() {
                    ch.name.clone()
                } else {
                    ch.chara_name.clone()
                };
                if let Some(obj) = opening_extra.as_object_mut() {
                    obj.insert("speaker_character_id".into(), json!(ch.id));
                    obj.insert("speaker_name".into(), json!(sname));
                    if let Some(av) = avatar_basename(ch.avatar_path.as_deref()) {
                        obj.insert("speaker_avatar".into(), json!(av));
                    }
                }
                fm
            } else {
                default_group_opening(&state, &group_name, &member_ids, &body.muted_ids)
            }
        } else {
            default_group_opening(&state, &group_name, &member_ids, &body.muted_ids)
        }
    } else {
        default_group_opening(&state, &group_name, &member_ids, &body.muted_ids)
    };
    let _ = state
        .sessions
        .add_message(&session.id, "assistant", &opening, opening_extra);

    let cfg = GroupChatConfig {
        session_id: session.id.clone(),
        name: group_name,
        member_ids,
        strategy: body.strategy,
        generation_mode: body.generation_mode.unwrap_or_else(default_generation_mode),
        next_speaker_id: None,
        last_speaker_id: None,
        muted_ids: body.muted_ids,
        stage_prompt: body.stage_prompt,
        merge_worldbooks: body
            .merge_worldbooks
            .unwrap_or_else(default_merge_worldbooks),
        updated_at: String::new(),
    };
    let saved = {
        let mut svc = state.group_chat.lock().unwrap_or_else(|e| e.into_inner());
        svc.upsert(cfg)
    };
    match saved {
        Ok(g) => {
            let members = resolve_member_views(&state, &g);
            Json(json!({
                "ok": true,
                "session": session,
                "group": g,
                "members": members,
            }))
            .into_response()
        }
        Err(e) => validation(e),
    }
}

pub async fn get_group(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Response {
    let found = {
        state
            .group_chat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&session_id)
    };
    match found {
        Some(g) => {
            let members = resolve_member_views(&state, &g);
            Json(json!({ "ok": true, "group": g, "members": members })).into_response()
        }
        None => Json(json!({ "ok": true, "group": null, "members": [] })).into_response(),
    }
}

pub async fn update_group(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<UpdateGroupBody>,
) -> Response {
    let (prev_last, prev_mode, prev_stage, prev_merge_wb) = {
        let guard = state.group_chat.lock().unwrap_or_else(|e| e.into_inner());
        let prev = guard.get(&session_id);
        (
            prev.as_ref().and_then(|g| g.last_speaker_id.clone()),
            prev.as_ref()
                .map(|g| g.generation_mode.clone())
                .unwrap_or_else(default_generation_mode),
            prev.as_ref()
                .map(|g| g.stage_prompt.clone())
                .unwrap_or_default(),
            prev.map(|g| g.merge_worldbooks)
                .unwrap_or_else(default_merge_worldbooks),
        )
    };
    let cfg = GroupChatConfig {
        session_id,
        name: body.name,
        member_ids: body.member_ids,
        strategy: body.strategy,
        generation_mode: body.generation_mode.unwrap_or(prev_mode),
        next_speaker_id: body.next_speaker_id,
        last_speaker_id: prev_last,
        muted_ids: body.muted_ids,
        stage_prompt: body.stage_prompt.unwrap_or(prev_stage),
        merge_worldbooks: body.merge_worldbooks.unwrap_or(prev_merge_wb),
        updated_at: String::new(),
    };
    let res = {
        let mut svc = state.group_chat.lock().unwrap_or_else(|e| e.into_inner());
        svc.upsert(cfg)
    };
    match res {
        Ok(g) => {
            let members = resolve_member_views(&state, &g);
            Json(json!({ "ok": true, "group": g, "members": members })).into_response()
        }
        Err(e) => validation(e),
    }
}

pub async fn set_next_speaker(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<SetNextSpeakerBody>,
) -> Response {
    let res = {
        let mut svc = state.group_chat.lock().unwrap_or_else(|e| e.into_inner());
        svc.set_next_speaker(&session_id, body.speaker_id)
    };
    match res {
        Ok(g) => {
            let members = resolve_member_views(&state, &g);
            Json(json!({ "ok": true, "group": g, "members": members })).into_response()
        }
        Err(e) => validation(e),
    }
}

fn default_group_opening(
    state: &AppState,
    group_name: &str,
    member_ids: &[String],
    muted_ids: &[String],
) -> String {
    let active: Vec<String> = member_ids
        .iter()
        .filter(|id| !muted_ids.iter().any(|m| m == *id))
        .filter_map(|id| state.characters.get(id).map(|c| c.chara_name))
        .collect();
    let bg: Vec<String> = member_ids
        .iter()
        .filter(|id| muted_ids.iter().any(|m| m == *id))
        .filter_map(|id| state.characters.get(id).map(|c| c.chara_name))
        .collect();
    let active_str = if active.is_empty() {
        member_ids
            .iter()
            .filter_map(|id| state.characters.get(id).map(|c| c.chara_name))
            .collect::<Vec<_>>()
            .join("、")
    } else {
        active.join("、")
    };
    if bg.is_empty() {
        format!(
            "*【{group_name}】已开启，在场角色：{active_str}。点击下方成员头像可随时点将或切换背景卡，直接输入即可开始。*"
        )
    } else {
        format!(
            "*【{group_name}】已开启，在场角色：{active_str}；背景设定卡：{}。直接输入即可开始。*",
            bg.join("、")
        )
    }
}

pub async fn delete_group(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    Query(query): Query<DeleteGroupQuery>,
) -> Response {
    if query.delete_session && crate::api::sessions::is_session_generating(&state, &session_id) {
        return err_status("该群聊正在生成中，请稍后再删除", StatusCode::CONFLICT);
    }
    let res = {
        let mut svc = state.group_chat.lock().unwrap_or_else(|e| e.into_inner());
        svc.remove(&session_id)
    };
    if query.delete_session {
        let sessions = state.sessions.clone();
        let kaleido = state.kaleido_state.clone();
        let sid = session_id.clone();
        let session_deleted = state
            .db_call(move || {
                let _ = sessions.cleanup_dependent_rows_before_delete(&sid);
                let ok = sessions.delete(&sid);
                if ok {
                    let _ = kaleido.delete_for_session(&sid);
                }
                ok
            })
            .await
            .unwrap_or(false);
        return match res {
            Ok(removed) => Json(json!({
                "ok": true,
                "removed": removed,
                "session_deleted": session_deleted,
                "character_id": null,
            }))
            .into_response(),
            Err(e) => err_status(&e, StatusCode::INTERNAL_SERVER_ERROR),
        };
    }
    let mut final_char_id = state.sessions.get(&session_id).map(|s| s.character_id);
    if let Some(keep_cid) = query
        .keep_character_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if state.characters.get(keep_cid).is_some()
            && state.sessions.reassign_character(&session_id, keep_cid)
        {
            final_char_id = Some(keep_cid.to_string());
        }
    }
    match res {
        Ok(removed) => Json(json!({
            "ok": true,
            "removed": removed,
            "session_deleted": false,
            "character_id": final_char_id,
        }))
        .into_response(),
        Err(e) => err_status(&e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}
