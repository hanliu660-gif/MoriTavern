// 角色卡路由:/api/characters(列表/上传/详情/更新/删除)
// services 同步 DB 调用均经 state.db_call 挪进阻塞线程池(DB 并发改造)
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{db_err, err_status, WithStatus};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct UpdateBody {
    #[serde(default)]
    pub chara_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub first_mes: Option<String>,
    /// 备用开场列表(空数组 = 清空)
    #[serde(default)]
    pub alternate_greetings: Option<Vec<String>>,
    /// 角色卡标签列表（空数组 = 清空）
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct PlaytimeBody {
    #[serde(default)]
    pub session_id: Option<String>,
    pub delta_seconds: u64,
}

pub async fn list(State(state): State<Arc<AppState>>) -> Response {
    let svc = state.characters.clone();
    // 阻塞任务失败(线程池 JoinError 等)返回 500,不 expect panic——
    // panic 会杀掉连接,前端只能看到「网络错误」,列表永远空白且无任何可读原因
    match state.db_call(move || svc.try_list()).await {
        Ok(Ok(chars)) => Json(json!({ "characters": chars })).into_response(),
        Ok(Err(e)) | Err(e) => db_err(&e),
    }
}

/// GET /api/characters/bookshelf（Phase 3.3：角色书架聚合统计：会话数/消息数/总字数/标签）
pub async fn bookshelf(State(state): State<Arc<AppState>>) -> Response {
    let db = state.db.clone();
    match state
        .db_call(move || crate::services::branch_meta_service::compute_bookshelf_stats(&db))
        .await
    {
        Ok(Ok(stats)) => Json(json!({ "ok": true, "stats": stats })).into_response(),
        Ok(Err(e)) | Err(e) => db_err(&e),
    }
}

const MAX_UPLOAD: usize = 30 * 1024 * 1024;

/// 手动解析 multipart(完整字节在内存中):字段名 file,限制 30MB。
/// 不依赖 multer 流式解析(其在测试 one-shot 流下会挂起)。
pub async fn upload(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Some(boundary) = parse_boundary(content_type) else {
        return err_status("缺少文件字段(file)", StatusCode::BAD_REQUEST);
    };
    let file = match parse_multipart_file(&body, &boundary) {
        Ok(v) => v,
        // 解析器报的只有「分隔符冲突」:内容里出现了与 boundary 相同的字节序列,
        // 边界不可判别。这是用户可以重试/换文件解决的问题,故 400 而不是 500。
        Err(e) => return err_status(e, StatusCode::BAD_REQUEST),
    };
    let Some((file_name, file_bytes)) = file else {
        return err_status("缺少文件字段(file)", StatusCode::BAD_REQUEST);
    };
    if file_bytes.len() > MAX_UPLOAD {
        return err_status("文件超过 30MB 上限", StatusCode::BAD_REQUEST);
    }
    let svc = state.characters.clone();
    let upload_result = state
        .db_call(move || svc.upload(&file_bytes, &file_name))
        .await;
    match upload_result {
        Err(e) => db_err(&e),
        Ok(Ok(c)) => {
            // 契约缓存失效:上传即覆盖同名片,data_raw(契约来源)可能变化
            state.invalidate_contracts_for_character(&c.id);
            Json(c).into_response().with_status(StatusCode::CREATED)
        }
        Ok(Err(e)) => err_status(e, StatusCode::BAD_REQUEST),
    }
}

/// 从 Content-Type 提取 boundary(值保留原大小写;字节级 ASCII 大小写无关匹配,避免 'İ' 等多字节大小写膨胀导致越界切片)
pub(crate) fn parse_boundary(content_type: &str) -> Option<String> {
    const KEY: &[u8] = b"boundary=";
    let bytes = content_type.as_bytes();
    let idx = bytes
        .windows(KEY.len())
        .position(|w| w.eq_ignore_ascii_case(KEY))?;
    let rest = &content_type[idx + KEY.len()..];
    let rest = rest.trim();
    let val = if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"').unwrap_or(stripped.len());
        &stripped[..end]
    } else {
        let end = rest.find(';').unwrap_or(rest.len());
        rest[..end].trim()
    };
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

/// 在完整 multipart 字节中查找 file 字段,返回 (filename, content)
fn parse_multipart_file(
    body: &[u8],
    boundary: &str,
) -> Result<Option<(String, Vec<u8>)>, MultipartError> {
    Ok(parse_multipart(body, boundary)?
        .into_iter()
        .find_map(|p| p.filename.map(|f| (f, p.content))))
}

/// 通用 multipart 解析:返回全部 part(字段名 / 可选文件名 / 内容),供 world_books 复用
pub(crate) struct MultipartPart {
    pub field: String,
    pub filename: Option<String>,
    pub content: Vec<u8>,
}

/// multipart 解析失败原因(中文,直接上屏)。
pub(crate) type MultipartError = String;

/// 解析 multipart 请求体。
///
/// **内容边界必须带 boundary**(ATTFIX-1,2026-11-04):此前只匹配 `\r\n--`,内容自身
/// 出现该字节序列就被静默截断——CRLF 换行的 Markdown 首行 `---` 之后即中招(实测
/// 28 字节被截成 13)。写入的 `size` 也是截断后的值,三层自洽、无人报错,用户只看到
/// 「附件内容对不上」。
///
/// 解析器是 2026 年早期为角色卡上传而写的,当时内容只可能是 UTF-8 JSON(几乎不含
/// `\r\n--`);ATTACH-1 首次把它用于**任意文件**,旧假设才暴露。详见 `docs/经验.md` E149。
pub(crate) fn parse_multipart(
    body: &[u8],
    boundary: &str,
) -> Result<Vec<MultipartPart>, MultipartError> {
    let mut parts = Vec::new();
    if boundary.is_empty() {
        return Ok(parts);
    }
    let delim = format!("--{boundary}");
    let delim_bytes = delim.as_bytes();
    // 内容终止符带 boundary:只认「本请求的分隔符」,不认任何 `\r\n--`
    let terminator = format!("\r\n--{boundary}");
    let terminator_bytes = terminator.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = find_subsequence(&body[search_from..], delim_bytes) {
        let after_delim = search_from + rel + delim_bytes.len();
        // 尾边界 `--boundary--` 或截断报文不足 2 字节 CRLF 时安全结束,防止越界 panic
        let Some(tail) = body.get(after_delim..after_delim + 2) else {
            break;
        };
        if tail == b"--" {
            break;
        }
        let part_start = if tail == b"\r\n" {
            after_delim + 2
        } else if body.get(after_delim) == Some(&b'\n') {
            after_delim + 1
        } else {
            break;
        };
        let Some(hdr_end_rel) = find_subsequence(&body[part_start..], b"\r\n\r\n") else {
            break;
        };
        let headers_block = &body[part_start..part_start + hdr_end_rel];
        let content_start = part_start + hdr_end_rel + 4;
        let rest = &body[content_start..];
        // 内容到下一个 "\r\n--{boundary}" 为止
        let Some(next_rel) = find_subsequence(rest, terminator_bytes) else {
            break;
        };
        // 协议上分隔符之后只能跟 CRLF(还有下一个 part)或 `--`(整体结束)。两者都不是,
        // 说明内容里出现了与 boundary 相同的字节序列,边界不可判别——报错而不是静默
        // 截断:截断产出的是一份「尺寸自洽、内容残缺」的附件,用户无从察觉。
        let after = &rest[next_rel + terminator_bytes.len()..];
        if !after.starts_with(b"\r\n") && !after.starts_with(b"--") {
            return Err("请求内容与 multipart 分隔符冲突,上传已中止".to_string());
        }
        let content = &rest[..next_rel];
        let headers_text = String::from_utf8_lossy(headers_block);
        let mut field = String::new();
        let mut filename: Option<String> = None;
        for line in headers_text.lines() {
            let l = line.trim_start();
            if l.to_lowercase().starts_with("content-disposition") {
                let s = l.to_string();
                if let Some(i) = s.find("name=") {
                    let rest = &s[i + "name=".len()..];
                    let rest = rest.trim_start().trim_start_matches('"');
                    let end = rest.find('"').unwrap_or(rest.len());
                    field = rest[..end].to_string();
                }
                if let Some(i) = s.find("filename=") {
                    let rest = &s[i + "filename=".len()..];
                    let rest = rest.trim_start().trim_start_matches('"');
                    let end = rest.find('"').unwrap_or(rest.len());
                    filename = Some(rest[..end].to_string());
                }
            }
        }
        if !field.is_empty() {
            parts.push(MultipartPart {
                field,
                filename,
                content: content.to_vec(),
            });
        }
        // 下一个 boundary 起点:指向 "\r\n--" 处(不 +4,让 find_subsequence 重新定位 "--BOUND")
        search_from = content_start + next_rel;
    }
    Ok(parts)
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub async fn get(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    #[derive(serde::Serialize)]
    struct Detail {
        #[serde(flatten)]
        character: crate::models::types::CharacterRecord,
        script_authorization_generation: String,
    }
    let svc = state.characters.clone();
    let found = state
        .db_call(move || svc.get_with_script_generation(&id))
        .await;
    match found {
        Err(e) | Ok(Err(e)) => db_err(&e),
        Ok(Ok(Some((mut c, script_authorization_generation)))) => {
            // 角色卡内嵌插件检测(酒馆助手等):基于 data_raw 的 character_book
            if let Some(raw) = c.data_raw.as_ref() {
                let plugins = crate::parsing::assistant::detect_card_plugins(raw);
                c.card_plugins = if plugins.is_empty() {
                    None
                } else {
                    Some(plugins)
                };
            }
            Json(Detail {
                character: c,
                script_authorization_generation,
            })
            .into_response()
        }
        Ok(Ok(None)) => err_status("角色卡不存在", StatusCode::NOT_FOUND),
    }
}

/// GET /api/characters/{id}/overview — 单角色档案聚合统计（游玩时长/角色与用户字数占比/全部存档摘录与体积/标签）
pub async fn overview(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let db = state.db.clone();
    let playtime_entry = state
        .character_playtime
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id);
    let branch_meta_ref = state.branch_meta.clone();
    let res = state
        .db_call(move || {
            let guard = branch_meta_ref.lock().unwrap_or_else(|e| e.into_inner());
            crate::services::character_stats_service::compute_character_overview(
                &db,
                &id,
                &playtime_entry,
                &guard,
            )
        })
        .await;
    match res {
        Ok(Some(ov)) => Json(json!({ "ok": true, "overview": ov })).into_response(),
        Ok(None) => err_status("角色卡不存在", StatusCode::NOT_FOUND),
        Err(e) => db_err(&e),
    }
}

/// POST /api/characters/{id}/playtime — 上报前台活跃游玩心跳增量（单次封顶 180 秒，零 SQLite 写锁）
pub async fn record_playtime(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<PlaytimeBody>,
) -> Response {
    let svc = state.characters.clone();
    let id_check = id.clone();
    match state.db_call(move || svc.get(&id_check).is_some()).await {
        Ok(true) => {}
        Ok(false) => return err_status("角色卡不存在", StatusCode::NOT_FOUND),
        Err(e) => return db_err(&e),
    }
    let pt_ref = state.character_playtime.clone();
    let sid = body.session_id.clone();
    let delta = body.delta_seconds;
    let res = state
        .db_call(move || {
            let mut guard = pt_ref.lock().unwrap_or_else(|e| e.into_inner());
            guard.record(&id, sid.as_deref(), delta)
        })
        .await;
    match res {
        Ok(Ok(entry)) => Json(json!({
            "ok": true,
            "tracked_seconds": entry.tracked_seconds,
            "updated_at": entry.updated_at,
        }))
        .into_response(),
        Ok(Err(e)) => err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
        Err(e) => db_err(&e),
    }
}

/// POST /api/characters/{id}/duplicate — 复制角色卡（含头像与完整设定）
pub async fn duplicate(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.characters.clone();
    match state.db_call(move || svc.duplicate(&id)).await {
        Err(e) => db_err(&e),
        Ok(None) => err_status("角色卡不存在", StatusCode::NOT_FOUND),
        Ok(Some(Err(e))) => err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
        Ok(Some(Ok(c))) => (StatusCode::CREATED, Json(c)).into_response(),
    }
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<UpdateBody>,
) -> Response {
    let svc = state.characters.clone();
    let updated = state
        .db_call(move || {
            svc.update_with_tags(
                &id,
                body.chara_name.as_deref(),
                body.description.as_deref(),
                body.first_mes.as_deref(),
                body.alternate_greetings.as_deref(),
                body.tags.as_deref(),
            )
        })
        .await;
    match updated {
        Err(e) => db_err(&e),
        Ok(Some(c)) => {
            state.invalidate_contracts_for_character(&c.id);
            Json(c).into_response()
        }
        Ok(None) => err_status("角色卡不存在", StatusCode::NOT_FOUND),
    }
}

pub async fn delete(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.characters.clone();
    let del_id = id.clone();
    match state.db_call(move || svc.delete(&del_id)).await {
        Err(e) => db_err(&e),
        Ok(true) => {
            state.invalidate_contracts_for_character(&id);
            let pt_ref = state.character_playtime.clone();
            let pt_id = id.clone();
            let _ = state
                .db_call(move || {
                    pt_ref
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove_character(&pt_id);
                })
                .await;
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => err_status("角色卡不存在", StatusCode::NOT_FOUND),
    }
}

/// GET /api/characters/{id}/export — 导出 SillyTavern 兼容 V2/V3 双写 PNG(`chara` + `ccv3` tEXt 块)
pub async fn export_png(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.characters.clone();
    match state.db_call(move || svc.export_png(&id)).await {
        Err(e) => db_err(&e),
        Ok(None) => err_status("角色卡不存在", StatusCode::NOT_FOUND),
        Ok(Some(Err(e))) => err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
        Ok(Some(Ok((file_name, bytes)))) => {
            let disp = crate::api::content_disposition_attachment(&file_name);
            (
                StatusCode::OK,
                [
                    (axum::http::header::CONTENT_TYPE, "image/png".to_string()),
                    (axum::http::header::CONTENT_DISPOSITION, disp),
                ],
                bytes,
            )
                .into_response()
        }
    }
}

#[derive(Deserialize)]
pub struct ExtractSingleBody {
    pub target_name: String,
    #[serde(default = "default_true_extract")]
    pub inherit_avatar: bool,
}

fn default_true_extract() -> bool {
    true
}

/// GET /api/characters/{id}/extract-candidates — 零开销扫描重型/多角色卡内可提取的人物候选清单
pub async fn extract_candidates(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let svc = state.characters.clone();
    let found = match state.db_call(move || svc.get(&id)).await {
        Ok(v) => v,
        Err(e) => return db_err(&e),
    };
    let Some(ch) = found else {
        return err_status("角色卡不存在", StatusCode::NOT_FOUND);
    };
    let candidates = crate::services::character_extract::scan_character_candidates(&ch);
    Json(json!({
        "ok": true,
        "source_name": ch.chara_name,
        "candidates": candidates,
    }))
    .into_response()
}

/// POST /api/characters/{id}/extract-single — 从重型/多角色卡提取一位干净独立的单人角色卡
pub async fn extract_single(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<ExtractSingleBody>,
) -> Response {
    let target_name = body.target_name.trim().to_string();
    if target_name.is_empty() || target_name.chars().count() > 24 {
        return err_status("请填写 1~24 字的目标角色名", StatusCode::BAD_REQUEST);
    }
    let svc = state.characters.clone();
    let source = match state.db_call(move || svc.get(&id)).await {
        Ok(Some(c)) => c,
        Ok(None) => return err_status("源角色卡不存在", StatusCode::NOT_FOUND),
        Err(e) => return db_err(&e),
    };

    let (sys_prompt, user_prompt) =
        crate::services::character_extract::build_extract_character_prompt(&source, &target_name);
    let sw = crate::services::background_llm::resolve_background_framing(
        &state.config.data_dir,
        &state.prompt_inject,
        &target_name,
        "用户",
    );
    let msgs = crate::services::background_llm::build_background_sandwich(
        &sw,
        &sys_prompt,
        &user_prompt,
        "严格只输出一个合法 JSON 对象，包含 name/description/personality/scenario/first_mes，不要输出思考标签或任何额外说明。",
    );

    // 优先走全局副 API（若已配置），否则复用当前主连接
    let (cid_owned, m_ov_owned) =
        crate::services::aux_api_service::effective_aux_target(&state.config.data_dir, "", "");
    let conn = {
        let profile = {
            let s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
            if !cid_owned.is_empty() {
                s.connections.iter().find(|c| c.id == cid_owned).cloned()
            } else if !m_ov_owned.is_empty() {
                let active_id = s.active_connection_id.as_deref().unwrap_or("");
                s.connections
                    .iter()
                    .find(|c| c.id == active_id)
                    .or_else(|| s.connections.iter().find(|c| c.enabled))
                    .cloned()
            } else {
                None
            }
        };
        if let Some(mut p) = profile {
            if !m_ov_owned.is_empty() {
                p.id = format!("{}::extract::{}", p.id, m_ov_owned);
                p.model = m_ov_owned;
            }
            state.engine.connector_pool.connector_for(&p)
        } else {
            state.engine.connector.read().await.clone()
        }
    };
    if conn.type_name() != "mock" && conn.model().trim().is_empty() {
        return err_status(
            "未配置可用模型，请先在连接设置中配置模型",
            StatusCode::BAD_REQUEST,
        );
    }

    let (_abort_tx, abort_rx) = tokio::sync::watch::channel(false);
    let params = crate::models::types::GenerationParams {
        temperature: 0.4,
        top_p: 0.9,
        max_tokens: 2048,
        stop: None,
        tools: Vec::new(),
        max_tool_rounds: None,
        tool_choice: crate::models::types::ToolChoice::None,
        connection_id: None,
        parallel_tool_calls: None,
        response_format: None,
        reasoning_effort: None,
    };
    let chunks = match conn.generate(&msgs, params, abort_rx).await {
        Ok(c) => c,
        Err(e) => return err_status(format!("提取单人角色失败: {e}"), StatusCode::BAD_GATEWAY),
    };
    let mut raw_text = String::new();
    for ch in chunks {
        if let crate::models::types::LlmStreamChunk::Token(t) = ch {
            raw_text.push_str(&t);
        }
    }
    if let Some(reason) = crate::services::background_llm::detect_upstream_refusal(&raw_text) {
        return err_status(reason, StatusCode::BAD_GATEWAY);
    }
    let cleaned = crate::services::background_llm::sanitize_background_output(&raw_text);
    let spec =
        match crate::services::character_extract::parse_extracted_spec(&cleaned, &target_name) {
            Ok(s) => s,
            Err(e) => return err_status(e, StatusCode::BAD_GATEWAY),
        };
    let card_json =
        crate::services::character_extract::build_clean_v2_card_json(&spec, &source.chara_name);
    let src_avatar = if body.inherit_avatar {
        source.avatar_path.clone()
    } else {
        None
    };
    let chars_svc = state.characters.clone();
    match state
        .db_call(move || chars_svc.create_clean_card(&card_json, src_avatar.as_deref()))
        .await
    {
        Ok(Ok(created)) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "character": created })),
        )
            .into_response(),
        Ok(Err(e)) => err_status(e, StatusCode::INTERNAL_SERVER_ERROR),
        Err(e) => db_err(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_boundary, parse_multipart};

    #[test]
    fn parse_boundary_handles_unicode_expansion_without_panic() {
        let ct = "multipart/form-data; name=\"İİİ\"; BOUNDARY=\"----KedaiBound123\"";
        assert_eq!(parse_boundary(ct).as_deref(), Some("----KedaiBound123"));
    }

    #[test]
    fn parse_multipart_handles_truncated_or_closing_boundary_without_panic() {
        assert!(parse_multipart(b"----B", "--B").unwrap().is_empty());
        assert!(parse_multipart(b"----B--", "--B").unwrap().is_empty());
        let body = b"----B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.json\"\r\n\r\n{}\r\n----B--";
        let parts = parse_multipart(body, "--B").unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].filename.as_deref(), Some("a.json"));
        assert_eq!(parts[0].content, b"{}");
    }
}
