// 会话与消息路由:/api/chat/sessions、/history、/messages/:id、/clear
// services 同步 DB 调用均经 state.db_call 挪进阻塞线程池(DB 并发改造)
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{db_err, err_status, WithStatus};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct SessionsQuery {
    #[serde(default)]
    pub character_id: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateSessionBody {
    #[serde(default)]
    pub character_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// 开场序号:0=主开场(first_mes),1..=备用开场(alternate_greetings);缺省 0
    #[serde(default)]
    pub greeting_index: Option<usize>,
}

/// 会话内切换开场请求体:{ greeting_index }
#[derive(Deserialize)]
pub struct RegreetBody {
    pub greeting_index: usize,
    pub expected_character_id: Option<String>,
    pub expected_message_count: Option<usize>,
    pub expected_last_message_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct MessageQuery {
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateMessageBody {
    #[serde(default)]
    pub content: Option<String>,
}

/// 消息快照可附带 MVU 元数据。会话变量接口仍只使用 stat_data。
#[derive(Deserialize)]
pub struct SaveVariablesBody {
    #[serde(default)]
    pub stat_data: Option<serde_json::Value>,
    #[serde(default)]
    pub display_data: Option<serde_json::Value>,
    #[serde(default)]
    pub delta_data: Option<serde_json::Value>,
    #[serde(default)]
    pub schema: Option<serde_json::Value>,
    #[serde(default)]
    pub initialized_lorebooks: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub struct ClearBody {
    #[serde(default)]
    pub session_id: Option<String>,
}

/// 截断消息体:{ anchor_id } — 保留该消息,删除其后所有消息(供「编辑用户消息后重发」)
#[derive(Deserialize)]
pub struct TruncateBody {
    pub anchor_id: i64,
}

/// 切换 swipe 版本体:{ swipe_id } — 目标版本索引(extra.swipes 数组下标)
#[derive(Deserialize)]
pub struct SwipeBody {
    pub swipe_id: usize,
}

/// 重命名会话体:{ title }
#[derive(Deserialize)]
pub struct RenameSessionBody {
    pub title: String,
}

/// 分支会话体:{ upto_message_id?, title? }
#[derive(Deserialize, Default)]
pub struct ForkSessionBody {
    #[serde(default)]
    pub upto_message_id: Option<i64>,
    #[serde(default)]
    pub title: Option<String>,
}

/// 会话列表:
///   - 带 character_id → 仅该角色的会话
///   - 不带 → 全部会话(联表角色名 + 消息数),供聊天记录面板
pub async fn list_sessions(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SessionsQuery>,
) -> Response {
    let Some(cid) = q.character_id else {
        let svc = state.sessions.clone();
        #[derive(serde::Serialize)]
        struct Sessions {
            sessions: Vec<crate::services::session_service::CountedSession>,
        }
        return match state
            .db_call(move || {
                Json(Sessions {
                    sessions: svc.list_all_with_counts(),
                })
                .into_response()
            })
            .await
        {
            Ok(response) => response,
            Err(e) => db_err(&e),
        };
    };
    if cid.trim().is_empty() {
        return err_status("缺少 character_id 查询参数", StatusCode::BAD_REQUEST);
    }
    let svc = state.sessions.clone();
    let sessions = match state.db_call(move || svc.list_by_character(&cid)).await {
        Ok(v) => v,
        Err(e) => return db_err(&e),
    };
    Json(json!({ "sessions": sessions })).into_response()
}

pub async fn create_session(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CreateSessionBody>,
) -> Response {
    let Some(cid) = body.character_id else {
        return err_status("缺少 character_id", StatusCode::BAD_REQUEST);
    };
    if cid.trim().is_empty() {
        return err_status("缺少 character_id", StatusCode::BAD_REQUEST);
    }
    let svc = state.sessions.clone();
    let characters = state.characters.clone();
    let world_books = state.world_books.clone();
    let title = body.title.clone();
    let greeting_index = body.greeting_index.unwrap_or(0);
    match state
        .db_call(move || {
            let s = svc.create(&cid, title.as_deref())?;
            // 角色带开场白时,作为会话第一条 assistant 消息写入,
            // 使聊天窗口自动显示开场白,且引擎上下文天然包含它
            seed_first_message(
                &characters,
                &svc,
                Some(&world_books),
                &s.id,
                &s.character_id,
                greeting_index,
            );
            Ok::<_, String>(s)
        })
        .await
    {
        Err(e) => db_err(&e),
        Ok(Ok(s)) => Json(s).into_response().with_status(StatusCode::CREATED),
        Ok(Err(e)) => err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

/// 收集角色全部开场:主开场(first_mes)+ 备用开场(alternate_greetings),均去空。
/// 返回空 Vec = 无任何开场。
fn collect_greetings(rec: &crate::models::types::CharacterRecord) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    if let Some(fm) = rec.first_mes.as_deref() {
        if !fm.trim().is_empty() {
            list.push(fm.to_string());
        }
    }
    if let Some(alts) = &rec.alternate_greetings {
        list.extend(alts.iter().filter(|s| !s.trim().is_empty()).cloned());
    }
    list
}

/// 若角色有开场且会话尚无任何消息,把指定序号的开场(越界回退至最后一条)作为首条
/// assistant 消息写入;若开场含 `<initvar>` 或 `<UpdateVariable>`/`<Update>`,
/// 同步初始化 `session_assistant_vars` 与首楼 `extra.mvu`。
/// 供 create_session 与 chat/send(ensure_session) 复用。
pub(crate) fn seed_first_message(
    characters: &crate::services::character_service::CharacterService,
    sessions: &crate::services::session_service::SessionService,
    world_books: Option<&crate::services::world_book_service::WorldBookService>,
    session_id: &str,
    character_id: &str,
    greeting_index: usize,
) {
    let Some(rec) = characters.get(character_id) else {
        return;
    };
    let greetings = collect_greetings(&rec);
    if greetings.is_empty() {
        return;
    }
    if !sessions.get_messages(session_id).is_empty() {
        return;
    }
    let idx = greeting_index.min(greetings.len() - 1);
    let fm = &greetings[idx];
    if let Ok(msg) = sessions.add_message(
        session_id,
        "assistant",
        fm,
        json!({ "ts": chrono::Utc::now().timestamp_millis(), "first_mes": true }),
    ) {
        crate::services::session_mvu::init_greeting_mvu(
            sessions,
            characters,
            world_books,
            session_id,
            character_id,
            msg.id,
            fm,
        );
    }
}

/// 并发守卫(P0-3):检查会话是否有活跃或排队中的生成任务,用于写操作返回 409 Conflict。
pub(crate) fn is_session_generating(state: &AppState, session_id: &str) -> bool {
    let pending = state
        .guards
        .pending_runs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(session_id);
    pending || state.engine.is_active(session_id)
}

/// 仅限未写正文的原始开场。已有剧情由前端确认后新建会话。
pub async fn regreet(
    State(state): State<Arc<AppState>>,
    Path(sid): Path<String>,
    JsonBody(body): JsonBody<RegreetBody>,
) -> Response {
    use crate::services::session_service::{GreetingError as Failure, GreetingTarget};
    if is_session_generating(&state, &sid) {
        return err_status("该会话正在生成中", StatusCode::CONFLICT);
    }
    let Ok(lock) = state.undo.session_lock(&sid).try_lock_owned() else {
        return err_status("会话正在变更，请稍后再试", StatusCode::CONFLICT);
    };
    let svc = state.sessions.clone();
    let characters = state.characters.clone();
    let books = state.world_books.clone();
    let index = body.greeting_index;
    let result = state
        .db_call(move || {
            let _lock = lock;
            let session = svc.get(&sid).ok_or(Failure::Missing)?;
            if body
                .expected_character_id
                .as_ref()
                .is_some_and(|value| value != &session.character_id)
            {
                return Err(Failure::Changed);
            }
            let card = characters
                .get(&session.character_id)
                .ok_or(Failure::Missing)?;
            let greetings = collect_greetings(&card);
            let text = greetings.get(index).ok_or(Failure::Invalid)?;
            let mvu = crate::services::session_mvu::prepare_greeting_mvu(
                &characters,
                Some(&books),
                &sid,
                &card.id,
                text,
            );
            svc.replace_greeting(
                GreetingTarget {
                    session_id: &sid,
                    character: &card,
                    greetings: &greetings,
                    index,
                    expected_count: body.expected_message_count,
                    expected_last: body.expected_last_message_id,
                },
                mvu,
            )
        })
        .await;
    match result {
        Err(e) | Ok(Err(Failure::Db(e))) => db_err(&e),
        Ok(Err(Failure::Missing)) => err_status("会话或角色不存在", StatusCode::NOT_FOUND),
        Ok(Err(Failure::Changed)) => err_status(
            "会话已有剧情或内容已更改。请刷新后另开会话，原剧情已保留。",
            StatusCode::CONFLICT,
        ),
        Ok(Err(Failure::Invalid)) => err_status("所选开场不存在", StatusCode::BAD_REQUEST),
        Ok(Ok(())) => Json(json!({"ok":true,"greeting_index":index})).into_response(),
    }
}

/// PATCH /api/chat/sessions/{id}:重命名会话标题
pub async fn rename_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<RenameSessionBody>,
) -> Response {
    let db = state.sessions.db().clone();
    let title = body.title;
    let res = state
        .db_call(move || crate::services::session_fork::rename_session(&db, &id, &title))
        .await;
    match res {
        Err(e) => db_err(&e),
        Ok(Ok(session)) => Json(json!({ "ok": true, "session": session })).into_response(),
        Ok(Err(crate::services::session_fork::SessionOpError::NotFound(m))) => {
            err_status(&m, StatusCode::NOT_FOUND)
        }
        Ok(Err(crate::services::session_fork::SessionOpError::BadRequest(m))) => {
            err_status(&m, StatusCode::BAD_REQUEST)
        }
        Ok(Err(crate::services::session_fork::SessionOpError::Internal(m))) => {
            err_status(&m, StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// POST /api/chat/sessions/{id}/fork:从指定楼层(或会话末尾)创建分支会话
pub async fn fork_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<ForkSessionBody>,
) -> Response {
    if is_session_generating(&state, &id) {
        return err_status("该会话正在生成中", StatusCode::CONFLICT);
    }
    let db = state.sessions.db().clone();
    let data_dir = state.config.data_dir.clone();
    let upto = body.upto_message_id;
    let title = body.title;
    let parent_id = id.clone();
    let res = state
        .db_call(move || {
            crate::services::session_fork::fork_session(&db, &data_dir, &id, upto, title.as_deref())
        })
        .await;
    match res {
        Err(e) => db_err(&e),
        Ok(Ok(outcome)) => {
            if let Ok(mut meta) = state.branch_meta.lock() {
                meta.record_fork(&outcome.session.id, &parent_id, upto, None);
            }
            Json(json!({
                "ok": true,
                "session": outcome.session,
                "message_count": outcome.message_count,
            }))
            .into_response()
        }
        Ok(Err(crate::services::session_fork::SessionOpError::NotFound(m))) => {
            err_status(&m, StatusCode::NOT_FOUND)
        }
        Ok(Err(crate::services::session_fork::SessionOpError::BadRequest(m))) => {
            err_status(&m, StatusCode::BAD_REQUEST)
        }
        Ok(Err(crate::services::session_fork::SessionOpError::Internal(m))) => {
            err_status(&m, StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[derive(Deserialize)]
pub struct BranchTreeQuery {
    #[serde(default)]
    pub character_id: Option<String>,
}

/// GET /api/chat/sessions/tree?character_id=...（Phase 3.3：剧情分支树视图）
pub async fn session_tree(
    State(state): State<Arc<AppState>>,
    Query(q): Query<BranchTreeQuery>,
) -> Response {
    let Some(cid) = q.character_id.filter(|s| !s.trim().is_empty()) else {
        return err_status("缺少 character_id 查询参数", StatusCode::BAD_REQUEST);
    };
    let sessions_svc = state.sessions.clone();
    let db = state.db.clone();
    let cid_q = cid.clone();
    let branch_meta_ref = state.branch_meta.clone();
    let res = state
        .db_call(move || {
            let list = sessions_svc.list_by_character(&cid_q);
            let stats =
                crate::services::branch_meta_service::session_stats_for_character(&db, &cid_q);
            let fork_pairs: Vec<(String, i64)> = {
                let guard = branch_meta_ref.lock().unwrap_or_else(|e| e.into_inner());
                list.iter()
                    .filter_map(|s| {
                        guard
                            .get(&s.id)
                            .fork_from_message_id
                            .map(|mid| (s.id.clone(), mid))
                    })
                    .collect()
            };
            let excerpts =
                crate::services::branch_meta_service::fork_excerpts_for_sessions(&db, &fork_pairs);
            (list, stats, excerpts)
        })
        .await;
    let (sessions, stats, excerpts) = match res {
        Ok(v) => v,
        Err(e) => return db_err(&e),
    };
    let nodes = state
        .branch_meta
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .build_tree(&sessions, &stats, &excerpts);
    Json(json!({ "ok": true, "character_id": cid, "nodes": nodes })).into_response()
}

#[derive(Deserialize)]
pub struct UpdateSessionMetaBody {
    #[serde(default)]
    pub branch_label: Option<String>,
    #[serde(default)]
    pub starred: Option<bool>,
}

/// PATCH /api/chat/sessions/{id}/meta（Phase 3.3：分支标签 / 星标收藏结局）
pub async fn update_session_meta(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<UpdateSessionMetaBody>,
) -> Response {
    let svc = state.sessions.clone();
    let sid = id.clone();
    match state.db_call(move || svc.get(&sid)).await {
        Err(e) => return db_err(&e),
        Ok(None) => return err_status("会话不存在", StatusCode::NOT_FOUND),
        Ok(Some(_)) => {}
    }
    let updated = state
        .branch_meta
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update_meta(&id, body.branch_label, body.starred);
    match updated {
        Ok(meta) => Json(json!({ "ok": true, "meta": meta })).into_response(),
        Err(e) => err_status(&e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

pub async fn delete_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match crate::api::group_chat::close_session(&state, id, false, true, None).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(response) => response,
    }
}

mod history;
pub use history::history;

async fn update_message_inner(
    state: Arc<AppState>,
    sid: String,
    id: i64,
    content: String,
) -> Response {
    if sid.trim().is_empty() {
        return err_status("缺少 session_id 或 id", StatusCode::BAD_REQUEST);
    }
    if is_session_generating(&state, &sid) {
        return err_status("该会话正在生成中", StatusCode::CONFLICT);
    }
    let svc = state.sessions.clone();
    let characters = state.characters.clone();
    let world_books = state.world_books.clone();
    match state
        .db_call(move || {
            let updated = svc.update_message(&sid, id, &content)?;
            let synced = crate::services::session_mvu::reparse_edited_assistant_mvu(
                &svc,
                &characters,
                Some(&world_books),
                &sid,
                &updated,
            )
            .unwrap_or(updated);
            Some(synced)
        })
        .await
    {
        Err(e) => db_err(&e),
        Ok(Some(m)) => Json(m).into_response(),
        Ok(None) => err_status("消息不存在", StatusCode::NOT_FOUND),
    }
}

pub async fn update_message(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Query(q): Query<MessageQuery>,
    JsonBody(body): JsonBody<UpdateMessageBody>,
) -> Response {
    let Some(sid) = q.session_id else {
        return err_status("缺少 session_id 或 id", StatusCode::BAD_REQUEST);
    };
    let Some(content) = body.content else {
        return err_status("缺少 content", StatusCode::BAD_REQUEST);
    };
    update_message_inner(state, sid, id, content).await
}

/// PUT /api/sessions/{id}/messages/{mid}:按路径参数编辑消息(与 /api/chat/messages/{id} 共用重算逻辑)
pub async fn update_session_message(
    State(state): State<Arc<AppState>>,
    Path((sid, mid)): Path<(String, i64)>,
    JsonBody(body): JsonBody<UpdateMessageBody>,
) -> Response {
    let Some(content) = body.content else {
        return err_status("缺少 content", StatusCode::BAD_REQUEST);
    };
    update_message_inner(state, sid, mid, content).await
}

/// POST /api/chat/messages/{id}/swipe — 切换消息的 swipe 版本。
/// 从 extra.swipes 取目标版本,更新 content 与 extra.swipe_id,并还原 mvu / status_bar / truncated,
/// 当目标版本含 mvu 快照时同步 session_assistant_vars;单版本或索引越界返回 400。
pub async fn swipe_message(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Query(q): Query<MessageQuery>,
    JsonBody(body): JsonBody<SwipeBody>,
) -> Response {
    let Some(sid) = q.session_id else {
        return err_status("缺少 session_id 或 id", StatusCode::BAD_REQUEST);
    };
    if sid.trim().is_empty() {
        return err_status("缺少 session_id 或 id", StatusCode::BAD_REQUEST);
    }
    if is_session_generating(&state, &sid) {
        return err_status("该会话正在生成中", StatusCode::CONFLICT);
    }
    let svc = state.sessions.clone();
    let sid_c = sid.clone();
    let msg = match state.db_call(move || svc.get_message(&sid_c, id)).await {
        Err(e) => return db_err(&e),
        Ok(Some(m)) => m,
        Ok(None) => return err_status("消息不存在", StatusCode::NOT_FOUND),
    };
    let swipes = match msg.extra.get("swipes").and_then(|s| s.as_array()) {
        Some(arr) if !arr.is_empty() => arr,
        _ => return err_status("该消息没有可切换的版本", StatusCode::BAD_REQUEST),
    };
    let swipe = match swipes.get(body.swipe_id) {
        Some(v) => v,
        None => return err_status("swipe_id 越界", StatusCode::BAD_REQUEST),
    };
    let content = swipe
        .get("content")
        .and_then(|c| c.as_str())
        .unwrap_or_default()
        .to_string();
    let swipes_count = swipes.len();
    let has_any_mvu = swipes.iter().any(|s| s.get("mvu").is_some());
    let mut next_extra = msg.extra.as_object().cloned().unwrap_or_default();
    next_extra.insert("swipe_id".into(), json!(body.swipe_id));
    match swipe.get("mvu").filter(|v| !v.is_null()) {
        Some(mvu) => {
            next_extra.insert("mvu".into(), mvu.clone());
        }
        None if has_any_mvu => {
            next_extra.remove("mvu");
        }
        None => {}
    }
    match swipe.get("status_bar").filter(|v| !v.is_null()) {
        Some(bar) => {
            next_extra.insert("status_bar".into(), bar.clone());
        }
        None => {
            next_extra.remove("status_bar");
        }
    }
    if swipe.get("truncated").and_then(|v| v.as_bool()) == Some(true) {
        next_extra.insert("truncated".into(), json!(true));
    } else {
        next_extra.remove("truncated");
    }
    match swipe
        .get("thinking")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        Some(t) => {
            next_extra.insert("thinking".into(), json!(t));
        }
        None => {
            next_extra.remove("thinking");
        }
    }
    let target_stat_data = swipe
        .get("mvu")
        .and_then(|m| m.get("stat_data"))
        .filter(|v| !v.is_null())
        .cloned();
    let svc = state.sessions.clone();
    let content_write = content.clone();
    let extra_write = serde_json::Value::Object(next_extra);
    let extra_resp = extra_write.clone();
    let written = state
        .db_call(move || {
            svc.update_message_full(&sid, id, &content_write, extra_write)?;
            sync_swipe_assistant_vars(&svc, &sid, id, target_stat_data, &content_write);
            Some(())
        })
        .await;
    match written {
        Err(e) => return db_err(&e),
        Ok(None) => return err_status("消息不存在", StatusCode::NOT_FOUND),
        Ok(Some(())) => {}
    }
    Json(json!({
        "content": content,
        "swipe_id": body.swipe_id,
        "swipes_count": swipes_count,
        "extra": extra_resp,
    }))
    .into_response()
}

pub async fn delete_message(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Query(q): Query<MessageQuery>,
) -> Response {
    let Some(sid) = q.session_id else {
        return err_status("缺少 session_id 或 id", StatusCode::BAD_REQUEST);
    };
    if sid.trim().is_empty() {
        return err_status("缺少 session_id 或 id", StatusCode::BAD_REQUEST);
    }
    if is_session_generating(&state, &sid) {
        return err_status("该会话正在生成中", StatusCode::CONFLICT);
    }
    let svc = state.sessions.clone();
    match state.db_call(move || svc.delete_message(&sid, id)).await {
        Err(e) => db_err(&e),
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err_status("消息不存在", StatusCode::NOT_FOUND),
    }
}

pub async fn clear(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ClearBody>,
) -> Response {
    let Some(sid) = body.session_id else {
        return err_status("缺少 session_id", StatusCode::BAD_REQUEST);
    };
    if sid.trim().is_empty() {
        return err_status("缺少 session_id", StatusCode::BAD_REQUEST);
    }
    if is_session_generating(&state, &sid) {
        return err_status("该会话正在生成中", StatusCode::CONFLICT);
    }
    let Ok(lock) = state.undo.session_lock(&sid).try_lock_owned() else {
        return err_status("会话正在变更，请稍后再试", StatusCode::CONFLICT);
    };
    let svc = state.sessions.clone();
    if let Err(e) | Ok(Err(e)) = state
        .db_call(move || {
            let _lock = lock;
            svc.clear_messages(&sid)
        })
        .await
    {
        return db_err(&e);
    }
    Json(json!({ "ok": true })).into_response()
}

/// POST /api/chat/sessions/{id}/truncate:保留 anchor_id 消息,删除其后所有消息。
/// 供「编辑用户消息后重发」:先更新消息内容,再截断其后上下文,最后重新触发生成。
pub async fn truncate_messages(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<TruncateBody>,
) -> Response {
    if body.anchor_id <= 0 {
        // 负/零 id 是流式临时消息标记或非法值;按 id>anchor 语义会把整段历史删光。
        // 防御任何调用方误传(重发锚点必须是落库后的真实 id)。
        return err_status(
            "截断锚点无效:必须是落库消息的正 id",
            StatusCode::BAD_REQUEST,
        );
    }
    if is_session_generating(&state, &session_id) {
        return err_status("该会话正在生成中", StatusCode::CONFLICT);
    }
    let svc = state.sessions.clone();
    let anchor_id = body.anchor_id;
    let deleted = state
        .db_call(move || {
            svc.get(&session_id)?;
            Some(svc.truncate_messages_after(&session_id, anchor_id))
        })
        .await;
    match deleted {
        Err(e) => db_err(&e),
        Ok(None) => err_status("会话不存在", StatusCode::NOT_FOUND),
        Ok(Some(deleted)) => Json(json!({ "ok": true, "deleted": deleted })).into_response(),
    }
}

pub(crate) async fn apply_manual_mvu(
    State(state): State<Arc<AppState>>,
    Path(sid): Path<String>,
    JsonBody(change): JsonBody<crate::services::session_service::manual_mvu::ManualChange>,
) -> Response {
    let Ok(lock) = state.undo.session_lock(&sid).try_lock_owned() else {
        return err_status("会话正在变更，请稍后再试", StatusCode::CONFLICT);
    };
    if is_session_generating(&state, &sid) {
        return err_status("请等本次生成结束后再试", StatusCode::CONFLICT);
    }
    let svc = state.sessions.clone();
    let result = state
        .db_call(move || {
            let _lock = lock;
            svc.apply_manual_mvu(&sid, change)
        })
        .await;
    match result {
        Err(e) => db_err(&e),
        Ok(Err(message)) => err_status(message, StatusCode::CONFLICT),
        Ok(Ok((mvu, live))) => Json(json!({"ok":true, "mvu":mvu, "live":live})).into_response(),
    }
}

#[derive(Deserialize)]
pub(crate) struct CompactMvu {
    character_id: String,
    latest_id: i64,
    keep: usize,
    #[serde(default)]
    apply: bool,
}

pub(crate) async fn compact_mvu(
    State(state): State<Arc<AppState>>,
    Path(sid): Path<String>,
    JsonBody(body): JsonBody<CompactMvu>,
) -> Response {
    if body.keep == 0 || body.keep > 1_000_000 {
        return err_status("至少保留最近一条消息", StatusCode::BAD_REQUEST);
    }
    let Ok(lock) = state.undo.session_lock(&sid).try_lock_owned() else {
        return err_status("会话正在变更，请稍后再试", StatusCode::CONFLICT);
    };
    if is_session_generating(&state, &sid) {
        return err_status("请等本次生成结束后再试", StatusCode::CONFLICT);
    }
    let svc = state.sessions.clone();
    let result = state
        .db_call(move || {
            let _lock = lock;
            if !svc
                .get(&sid)
                .is_some_and(|s| s.character_id == body.character_id)
            {
                return Err("当前会话已变化，请重新打开对话。".to_string());
            }
            svc.compact_mvu(&sid, body.keep, body.latest_id, body.apply)
        })
        .await;
    match result {
        Err(e) => db_err(&e),
        Ok(Err(_)) => err_status("无法安全清理，请重新打开对话核对。", StatusCode::CONFLICT),
        Ok(Ok((count, bytes))) => {
            Json(json!({"ok":true, "count":count, "bytes":bytes})).into_response()
        }
    }
}

/// PATCH /api/chat/messages/:id/variables:保存 mvu 变量快照到消息 extra.mvu
pub async fn save_variables(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Query(q): Query<MessageQuery>,
    JsonBody(body): JsonBody<SaveVariablesBody>,
) -> Response {
    let Some(sid) = q.session_id else {
        return err_status("缺少 session_id 或 id", StatusCode::BAD_REQUEST);
    };
    let mut patch = serde_json::Map::new();
    if let Some(sd) = body.stat_data {
        patch.insert("stat_data".into(), sd);
    }
    if let Some(dd) = body.display_data {
        patch.insert("display_data".into(), dd);
    }
    if patch.is_empty() {
        return err_status("缺少变量数据", StatusCode::BAD_REQUEST);
    }
    for (key, value) in [
        ("delta_data", body.delta_data),
        ("schema", body.schema),
        ("initialized_lorebooks", body.initialized_lorebooks),
    ] {
        if let Some(value) = value {
            patch.insert(key.into(), value);
        }
    }
    let svc = state.sessions.clone();
    match state
        .db_call(move || svc.patch_message_mvu(&sid, id, patch))
        .await
    {
        Err(e) => db_err(&e),
        Ok(Some(m)) => Json(m).into_response(),
        Ok(None) => err_status("消息不存在", StatusCode::NOT_FOUND),
    }
}

/// PUT /api/chat/sessions/{id}/assistant-vars:覆盖会话级 mvu 变量树(整树覆写)。
/// 用于「编辑/重发消息(truncate)后回滚变量状态」:前端把截断点前最近一条
/// assistant 消息的 extra.mvu 快照推回,避免新分支基于旧变量状态生成。
pub async fn save_assistant_vars(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<SaveVariablesBody>,
) -> Response {
    // 会话树只存 stat_data(与引擎一致);无 stat_data 时视为空树覆写
    let tree = body
        .stat_data
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let vars = crate::parsing::assistant::AssistantVars::from_value(tree);
    let svc = state.sessions.clone();
    let saved = state
        .db_call(move || {
            svc.get(&id)?;
            Some(svc.save_assistant_vars(&id, &vars))
        })
        .await;
    match saved {
        Err(e) => return db_err(&e),
        Ok(None) => return err_status("会话不存在", StatusCode::NOT_FOUND),
        Ok(Some(Err(e))) => return err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
        Ok(Some(Ok(()))) => {}
    }
    Json(json!({ "ok": true })).into_response()
}

/// GET /api/chat/init-vars?character_id=xx:角色可用 [InitVar] 初始变量(供前端首屏注入)
pub async fn init_vars(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SessionsQuery>,
) -> Response {
    let Some(cid) = q.character_id else {
        return err_status("缺少 character_id 查询参数", StatusCode::BAD_REQUEST);
    };
    // 角色卡内嵌 character_book + 独立世界书(绑定该角色或全局),读取合并进同一阻塞任务
    let characters = state.characters.clone();
    let world_books = state.world_books.clone();
    let cid_c = cid.clone();
    let entries: Vec<crate::parsing::world_book::WorldEntry> = match state
        .db_call(move || {
            let mut entries: Vec<crate::parsing::world_book::WorldEntry> = Vec::new();
            if let Some(rec) = characters.get(&cid_c) {
                if let Some(raw) = rec.data_raw.as_ref() {
                    entries.extend(crate::parsing::world_book::character_book_entries(raw));
                }
            }
            entries.extend(world_books.collect_entries_for_character(&cid_c));
            entries
        })
        .await
    {
        Ok(v) => v,
        Err(e) => return db_err(&e),
    };
    // 过滤出 [InitVar] 条目(含禁用的——初始化约定允许禁用条目提供初始值);
    // 判定与引擎 collect_init_vars 同一谓词(大小写不敏感 + [InitialVariables] 别名),
    // 否则小写标签卡(如碧蓝卡 `[initvar]变量初始化`)前端变量源为空、状态栏全兜底值
    let mut vars = serde_json::json!({});
    for e in entries {
        if !crate::parsing::assistant::is_init_var_comment(&e.comment) {
            continue;
        }
        if let Some(obj) = vars.as_object_mut() {
            obj.insert(e.comment.clone(), serde_json::Value::String(e.content));
        }
    }
    Json(json!({ "character_id": cid, "entries": vars })).into_response()
}

/// 切换 swipe 后同步 `session_assistant_vars`:
/// - 目标 swipe 自带 `extra.mvu.stat_data` 时直接落库;
/// - 否则回滚到前序最近一条含 `extra.mvu.stat_data` 的 assistant 消息(无则 `{}`),
///   若目标 swipe 正文自身含 `<UpdateVariable>` 补丁则在该基线上补算并落库,杜绝上一 swipe 幽灵变量残留。
fn sync_swipe_assistant_vars(
    svc: &crate::services::session_service::SessionService,
    sid: &str,
    msg_id: i64,
    target_stat_data: Option<serde_json::Value>,
    content: &str,
) {
    if let Some(sd) = target_stat_data {
        let vars = crate::parsing::assistant::AssistantVars::from_value(sd);
        let _ = svc.save_assistant_vars(sid, &vars);
        return;
    }
    let mut vars = svc.recalculate_assistant_vars(sid, Some(msg_id));
    let (_, ops) = crate::parsing::assistant::parse_update_variable(content);
    if !ops.is_empty() {
        let _ = vars.apply_patches_lenient(&ops);
        let _ = svc.save_assistant_vars(sid, &vars);
    }
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
