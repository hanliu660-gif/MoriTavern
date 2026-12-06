// 快速回复路由:/api/quick-replies(列表/新建/更新/删除)
use crate::api::app_state::AppState;
use crate::api::{db_err, not_found, validation, WithStatus};
use crate::services::quick_reply_service::QuickReplyRecord;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub all: Option<bool>,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListQuery>,
) -> Json<serde_json::Value> {
    let only_enabled = !q.all.unwrap_or(false);
    let svc = state.quick_replies.clone();
    let list = state
        .db_call(move || svc.list(only_enabled))
        .await
        .expect("读取快速回复任务失败");
    Json(json!({ "quick_replies": list }))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Json(body): Json<QuickReplyRecord>,
) -> Response {
    let svc = state.quick_replies.clone();
    match state.db_call(move || svc.create(body)).await {
        Err(e) => db_err(&e),
        Ok(Ok(record)) => Json(json!({ "ok": true, "quick_reply": record }))
            .into_response()
            .with_status(StatusCode::CREATED),
        Ok(Err(e)) => validation(e),
    }
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(body): Json<QuickReplyRecord>,
) -> Response {
    let svc = state.quick_replies.clone();
    match state.db_call(move || svc.update(id, body)).await {
        Err(e) => db_err(&e),
        Ok(Some(record)) => Json(json!({ "ok": true, "quick_reply": record })).into_response(),
        Ok(None) => not_found("快速回复不存在"),
    }
}

pub async fn delete(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> Response {
    let svc = state.quick_replies.clone();
    match state.db_call(move || svc.delete(id)).await {
        Err(e) => db_err(&e),
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found("快速回复不存在"),
    }
}

/// GET /api/quick-replies/export — 导出 SillyTavern QuickReplies v2 JSON(`{ version: 2, qrList: [...] }`)
pub async fn export_st(State(state): State<Arc<AppState>>) -> Response {
    let svc = state.quick_replies.clone();
    let list = match state.db_call(move || svc.list(false)).await {
        Ok(v) => v,
        Err(e) => return db_err(&e),
    };
    let qr_list: Vec<serde_json::Value> = list
        .iter()
        .enumerate()
        .map(|(idx, q)| {
            json!({
                "id": idx + 1,
                "icon": "",
                "showLabel": false,
                "label": if q.label.trim().is_empty() { q.name.as_str() } else { q.label.as_str() },
                "title": q.name,
                "message": q.content,
                "contextList": [],
                "preventAutoExecute": true,
                "isHidden": !q.enabled,
                "executeOnStartup": false,
                "executeOnUser": false,
                "executeOnAi": false,
                "executeOnChatChange": false,
                "executeOnGroupMemberDraft": false,
                "executeOnNewChat": false,
                "automationId": "",
            })
        })
        .collect();
    let payload = json!({
        "version": 2,
        "name": "Kedai Quick Replies",
        "disableSend": false,
        "placeBeforeInput": false,
        "injectInput": false,
        "color": "rgba(0, 0, 0, 0)",
        "onlyBorderColor": false,
        "qrList": qr_list,
    });
    let body = serde_json::to_vec_pretty(&payload).unwrap_or_else(|_| b"{}".to_vec());
    (
        StatusCode::OK,
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/json; charset=utf-8".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                "attachment; filename=\"kedai-quick-replies.json\"".to_string(),
            ),
        ],
        body,
    )
        .into_response()
}
