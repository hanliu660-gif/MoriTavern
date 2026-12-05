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
    avatar_basename, GroupChatConfig, GroupMemberView,
};
use axum::extract::{Path, State};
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
    pub greeting: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateGroupBody {
    #[serde(default)]
    pub name: String,
    pub member_ids: Vec<String>,
    #[serde(default)]
    pub strategy: String,
    #[serde(default)]
    pub next_speaker_id: Option<String>,
    #[serde(default)]
    pub muted_ids: Vec<String>,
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
                "member_ids": g.member_ids,
                "muted_ids": g.muted_ids,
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
        if !clean.is_empty() && !member_ids.contains(&clean) && state.characters.get(&clean).is_some() {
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
        Err(e) => return err_status(&format!("创建群聊会话失败: {e}"), StatusCode::INTERNAL_SERVER_ERROR),
    };

    // 写入群聊开场白（若未自定义则拼接简短入场提示）
    let opening = body
        .greeting
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let names: Vec<String> = member_ids
                .iter()
                .filter_map(|id| state.characters.get(id).map(|c| c.chara_name))
                .collect();
            format!(
                "*【{}】已开启，在场角色：{}。点击上方成员头像可随时点将下一位发言，或直接输入开场剧情。*",
                group_name,
                names.join("、")
            )
        });
    let _ = state.sessions.add_message(
        &session.id,
        "assistant",
        &opening,
        json!({ "group_opening": true }),
    );

    let cfg = GroupChatConfig {
        session_id: session.id.clone(),
        name: group_name,
        member_ids,
        strategy: body.strategy,
        next_speaker_id: None,
        last_speaker_id: None,
        muted_ids: Vec::new(),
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
    let prev_last = {
        state
            .group_chat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&session_id)
            .and_then(|g| g.last_speaker_id)
    };
    let cfg = GroupChatConfig {
        session_id,
        name: body.name,
        member_ids: body.member_ids,
        strategy: body.strategy,
        next_speaker_id: body.next_speaker_id,
        last_speaker_id: prev_last,
        muted_ids: body.muted_ids,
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

pub async fn delete_group(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Response {
    let res = {
        let mut svc = state.group_chat.lock().unwrap_or_else(|e| e.into_inner());
        svc.remove(&session_id)
    };
    match res {
        Ok(removed) => Json(json!({ "ok": true, "removed": removed })).into_response(),
        Err(e) => err_status(&e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}
