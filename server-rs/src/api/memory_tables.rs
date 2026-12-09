// 结构化记忆表格 HTTP 路由（Phase 3.1）：
//   GET  /api/memory-tables/config
//   PUT  /api/memory-tables/config
//   GET  /api/memory-tables/session/{session_id}
//   PUT  /api/memory-tables/session/{session_id}
//   POST /api/memory-tables/session/{session_id}/extract
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{db_err, err_status, internal, not_found, validation};
use crate::connectors::Connector;
use crate::models::types::{GenerationParams, LlmStreamChunk};
use crate::services::memory_table_service::{
    build_delta_prompt, parse_and_apply_delta, resolve_session_snapshot, sanitize_snapshot,
    MemoryTableConfig, MemoryTableSnapshot, SNAPSHOT_EXTRA_KEY,
};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct SessionSnapshotQuery {
    #[serde(default)]
    pub upto_message_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct SaveSnapshotBody {
    pub snapshot: MemoryTableSnapshot,
    #[serde(default)]
    pub message_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct ExtractBody {
    #[serde(default)]
    pub message_id: Option<i64>,
    /// "latest"（默认，增量抽取最近 4 条对话）| "full"（全会话回扫最近 32 条对话建表）
    #[serde(default)]
    pub mode: Option<String>,
}

/// 按记忆表配置的 connection_id / model_override 解析副 API 连接器（复用现有连接池）。
pub async fn resolve_memory_table_connector(
    state: &AppState,
    cfg: &MemoryTableConfig,
) -> Result<Connector, String> {
    let (cid_owned, m_ov_owned) = crate::services::aux_api_service::effective_aux_target(
        &state.config.data_dir,
        &cfg.connection_id,
        &cfg.model_override,
    );
    let cid = cid_owned.as_str();
    let m_ov = m_ov_owned.as_str();
    let resolved_profile = {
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
    let conn = if let Some(mut p) = resolved_profile {
        if !m_ov.is_empty() {
            p.id = format!("{}::memtbl::{}", p.id, m_ov);
            p.model = m_ov.to_string();
        }
        state.engine.connector_pool.connector_for(&p)
    } else {
        state.engine.connector.read().await.clone()
    };
    if conn.type_name() != "mock" && conn.model().trim().is_empty() {
        return Err("未指定可用的抽取模型，请在设置中配置连接或副 API".to_string());
    }
    Ok(conn)
}

/// 执行单次记忆表增量抽取并落库至目标消息的 `extra.memory_table_snapshot`（供手动触发与回复后异步调用共用）。
pub async fn extract_and_persist(
    state: Arc<AppState>,
    session_id: String,
    target_message_id: Option<i64>,
) -> Result<(i64, MemoryTableSnapshot, usize), (StatusCode, String)> {
    extract_and_persist_with_mode(state, session_id, target_message_id, false).await
}

pub async fn extract_and_persist_with_mode(
    state: Arc<AppState>,
    session_id: String,
    target_message_id: Option<i64>,
    full_scan: bool,
) -> Result<(i64, MemoryTableSnapshot, usize), (StatusCode, String)> {
    let cfg = state
        .memory_tables
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get();

    let sessions = state.sessions.clone();
    let sid_q = session_id.clone();
    let msgs = state
        .db_call(move || {
            sessions.get(&sid_q)?;
            Some(sessions.get_messages(&sid_q))
        })
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取会话失败: {e}"),
            )
        })?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "会话不存在".to_string()))?;

    let target_msg = if let Some(mid) = target_message_id {
        msgs.iter().find(|m| m.id == mid).cloned()
    } else {
        msgs.iter()
            .rev()
            .find(|m| m.role == "assistant")
            .or_else(|| msgs.last())
            .cloned()
    }
    .ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "当前会话尚无消息可抽取".to_string(),
        )
    })?;

    // 增量模式取目标楼层之前的最近快照作为基底；全会话回扫从空表重建（保留最近 32 条剧情）
    let base_snap = if full_scan {
        MemoryTableSnapshot::new()
    } else {
        let prev_limit = msgs
            .iter()
            .take_while(|m| m.id < target_msg.id)
            .last()
            .map(|m| m.id);
        match prev_limit {
            Some(prev_id) => resolve_session_snapshot(&msgs, Some(prev_id)).snapshot,
            None => MemoryTableSnapshot::new(),
        }
    };

    let turn_limit = if full_scan { 32 } else { 4 };
    let upto_msgs: Vec<&crate::models::types::MessageRecord> = msgs
        .iter()
        .filter(|m| m.id <= target_msg.id && (m.role == "user" || m.role == "assistant"))
        .collect();
    let scripts = crate::services::background_llm::load_enabled_prompt_regex(Some(&state.regex));
    let recent_turns: Vec<(String, String)> = upto_msgs
        .iter()
        .rev()
        .take(turn_limit)
        .rev()
        .enumerate()
        .map(|(i, m)| {
            let depth = turn_limit.saturating_sub(i + 1) as u32;
            let text = crate::services::background_llm::apply_prompt_regex_for_background(
                &m.role, &m.content, depth, &scripts, "", "用户",
            );
            (m.role.clone(), text)
        })
        .collect();

    let (sys_prompt, user_prompt) = build_delta_prompt(&cfg, &base_snap, &recent_turns);
    let conn = resolve_memory_table_connector(&state, &cfg)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    let sw = crate::services::background_llm::resolve_background_framing(
        &state.config.data_dir,
        &state.prompt_inject,
        "",
        "用户",
    );
    let llm_msgs = crate::services::background_llm::build_background_sandwich(
        &sw,
        &sys_prompt,
        &user_prompt,
        "仅输出严格合法的 JSON 对象，严禁输出任何思考标签、选项标签或非 JSON 文本。",
    );

    let (_abort_tx, abort_rx) = tokio::sync::watch::channel(false);
    let params = GenerationParams {
        temperature: 0.2,
        top_p: 0.95,
        max_tokens: if full_scan { 2048 } else { 1024 },
        stop: None,
        tools: Vec::new(),
        max_tool_rounds: None,
        tool_choice: crate::models::types::ToolChoice::None,
        connection_id: None,
        parallel_tool_calls: None,
        step_budget: None,
        semantic_guard: None,
        response_format: Some(crate::models::types::ResponseFormat::Json),
        focused_action: false,
        reasoning_effort: None,
    };
    let chunks = conn
        .generate(&llm_msgs, params, abort_rx)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("副 API 抽取失败: {e}")))?;

    let mut content = String::new();
    for ch in chunks {
        if let LlmStreamChunk::Token(t) = ch {
            content.push_str(&t);
        }
    }
    if let Some(reason) = crate::services::background_llm::detect_upstream_refusal(&content) {
        return Err((StatusCode::BAD_GATEWAY, reason.to_string()));
    }
    let content = crate::services::background_llm::sanitize_background_output(&content);

    let (merged, applied) = parse_and_apply_delta(&cfg, &base_snap, &content)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    let sessions2 = state.sessions.clone();
    let sid_w = session_id.clone();
    let mid = target_msg.id;
    let snap_val = json!({ SNAPSHOT_EXTRA_KEY: &merged });
    state
        .db_call(move || sessions2.merge_message_extra(&sid_w, mid, snap_val))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("保存快照失败: {e}"),
            )
        })?;

    Ok((mid, merged, applied))
}

/// GET /api/memory-tables/config
pub async fn get_config(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state
        .memory_tables
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get();
    Json(json!({ "ok": true, "config": cfg })).into_response()
}

/// PUT /api/memory-tables/config
pub async fn update_config(
    State(state): State<Arc<AppState>>,
    JsonBody(incoming): JsonBody<MemoryTableConfig>,
) -> Response {
    let saved = state
        .memory_tables
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(incoming);
    match saved {
        Ok(cfg) => Json(json!({ "ok": true, "config": cfg })).into_response(),
        Err(e) => internal(e),
    }
}

/// GET /api/memory-tables/session/{session_id}
pub async fn get_session_snapshot(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    Query(q): Query<SessionSnapshotQuery>,
) -> Response {
    let sessions = state.sessions.clone();
    let sid = session_id.clone();
    let msgs = match state
        .db_call(move || {
            sessions.get(&sid)?;
            Some(sessions.get_messages(&sid))
        })
        .await
    {
        Err(e) => return db_err(&e),
        Ok(None) => return not_found("会话不存在"),
        Ok(Some(m)) => m,
    };
    let resolved = resolve_session_snapshot(&msgs, q.upto_message_id);
    let snapshot_floors: Vec<serde_json::Value> = msgs
        .iter()
        .enumerate()
        .filter(|(_, m)| m.extra.get(SNAPSHOT_EXTRA_KEY).is_some())
        .map(|(idx, m)| {
            let preview: String = m
                .content
                .replace(['\r', '\n'], " ")
                .chars()
                .take(26)
                .collect();
            json!({
                "message_id": m.id,
                "floor_index": idx + 1,
                "preview": preview,
            })
        })
        .collect();
    Json(json!({
        "ok": true,
        "session_id": session_id,
        "snapshot": resolved.snapshot,
        "source_message_id": resolved.source_message_id,
        "floor_index": resolved.floor_index,
        "total_floors": msgs.len(),
        "snapshot_floors": snapshot_floors,
    }))
    .into_response()
}

/// PUT /api/memory-tables/session/{session_id}
pub async fn save_session_snapshot(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<SaveSnapshotBody>,
) -> Response {
    let cfg = state
        .memory_tables
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get();
    let clean = sanitize_snapshot(&cfg, &body.snapshot);
    let sessions = state.sessions.clone();
    let sid = session_id.clone();
    let target_id_req = body.message_id;
    let res = state
        .db_call(move || {
            sessions.get(&sid)?;
            let msgs = sessions.get_messages(&sid);
            let target = if let Some(mid) = target_id_req {
                msgs.iter().find(|m| m.id == mid)
            } else {
                msgs.last()
            };
            let Some(m) = target else {
                return Some(Err(
                    "当前会话还没有任何消息，请先发送一条消息后再保存表格快照",
                ));
            };
            let patch = json!({ SNAPSHOT_EXTRA_KEY: &clean });
            sessions.merge_message_extra(&sid, m.id, patch);
            Some(Ok((m.id, clean)))
        })
        .await;
    match res {
        Err(e) => db_err(&e),
        Ok(None) => not_found("会话不存在"),
        Ok(Some(Err(msg))) => validation(msg),
        Ok(Some(Ok((mid, saved)))) => Json(json!({
            "ok": true,
            "message_id": mid,
            "snapshot": saved,
        }))
        .into_response(),
    }
}

/// POST /api/memory-tables/session/{session_id}/extract
pub async fn extract_session_snapshot(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    JsonBody(body): JsonBody<ExtractBody>,
) -> Response {
    let full_scan = body
        .mode
        .as_deref()
        .map(|m| m.eq_ignore_ascii_case("full"))
        .unwrap_or(false);
    match extract_and_persist_with_mode(state, session_id, body.message_id, full_scan).await {
        Ok((mid, snapshot, applied)) => Json(json!({
            "ok": true,
            "message_id": mid,
            "applied_ops": applied,
            "snapshot": snapshot,
        }))
        .into_response(),
        Err((status, msg)) => err_status(msg, status),
    }
}
