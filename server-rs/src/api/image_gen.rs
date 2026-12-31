// 全栈生图 HTTP 端点（/api/image-gen/*）：
// 薄路由层，全部委托 services/image_gen；副 API / DNA 提炼 / AI 改图 / ComfyUI 节点识别
// 统一复用 state.engine.connector_pool 与现有连接配置，零重复 LLM 配置。
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::watch;

use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{err_status, not_found, validation};
use crate::connectors::Connector;

pub(super) mod review;
mod submission;
use submission::ImageSubmission;
type ApiResult = Response;

fn ok_json(v: Value) -> Response {
    (StatusCode::OK, Json(v)).into_response()
}

fn conflict_json(v: Value) -> Response {
    (StatusCode::CONFLICT, Json(v)).into_response()
}

/// 将生图引擎与副 API 的上游/配置错误记入日志，同时把对用户可读的脱敏原因直接透传给前端提示条。
fn image_gen_error(detail: String) -> Response {
    tracing::error!(error = %detail, "生图或副 API 调用失败");
    let lower = detail.to_ascii_lowercase();
    if lower.contains("model is not specified")
        || lower.contains("未指定文字模型")
        || lower.contains("model 字段为空")
    {
        return validation(
            "副 API 未指定文字模型：请先在聊天底部「— 模型 —」或「生图工作台 → 2. 提词与标签 → 副 API 专用模型」选定可用模型",
        );
    }
    // 单行压缩并截断，避免整段 HTML/JSON 堆叠撑爆 toast，且不泄漏本地文件路径
    let compact: String = detail
        .replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = compact.chars().take(220).collect();
    err_status(
        if clean.is_empty() {
            "生图请求失败，请检查生图引擎或副 API 配置".to_string()
        } else {
            clean
        },
        StatusCode::BAD_GATEWAY,
    )
}
use crate::services::image_gen::config::{
    default_style_presets, ImageGenConfig, ImageProviderKind,
};
use crate::services::image_gen::nai_advanced::parse_naiv4vibe_json;
use crate::services::image_gen::prompt_director;
use crate::services::image_gen::zip_extract::extract_png_prompt_metadata;
use crate::services::image_gen::{
    DirectGenerateInput, GenerateMessageInput, GenerationError, InpaintInput,
};

/// 按生图导演配置从现有连接池解析副 API 连接器；支持按 `model_override` 覆盖模型及按需开启视觉识图。
async fn resolve_director_connector(
    state: &AppState,
    connection_id: &str,
    model_override: &str,
) -> Result<Connector, String> {
    resolve_director_connector_ex(state, connection_id, model_override, false).await
}

async fn resolve_director_connector_ex(
    state: &AppState,
    connection_id: &str,
    model_override: &str,
    force_vision: bool,
) -> Result<Connector, String> {
    let (cid_owned, m_ov_owned) = crate::services::aux_api_service::checked_aux_target(
        &state.config.data_dir,
        connection_id,
        model_override,
    )?;
    let cid = cid_owned.as_str();
    let m_ov = m_ov_owned.as_str();
    let resolved_profile = {
        let s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        if !cid.is_empty() {
            Some(
                s.connections
                    .iter()
                    .find(|c| c.id == cid && c.enabled)
                    .ok_or_else(|| "所选辅助连接已停用或被删除。".to_string())?
                    .clone(),
            )
        } else if !m_ov.is_empty() || force_vision {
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
        if !m_ov.is_empty() || force_vision {
            let suffix = if force_vision { "vision" } else { "dir" };
            p.id = format!("{}::img{}::{}", p.id, suffix, m_ov);
            if !m_ov.is_empty() {
                p.model = m_ov.to_string();
            }
            if force_vision {
                p.supports_vision = true;
            }
        }
        state.engine.connector_pool.connector_for(&p)
    } else {
        state.engine.connector.read().await.clone()
    };

    if conn.type_name() != "mock" && conn.model().trim().is_empty() {
        return Err("副 API 未指定文字模型".to_string());
    }
    Ok(conn)
}

/// GET /api/image-gen/config — 返回脱敏后的完整生图配置。
pub async fn get_config(State(state): State<Arc<AppState>>) -> Json<Value> {
    let view = state.image_gen.get_public_config();
    Json(json!({ "config": view }))
}

/// PUT /api/image-gen/config — 保存生图配置（自动保留脱敏密钥并 DPAPI/Keystore 加密落盘）。
pub async fn update_config(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<Value>,
) -> ApiResult {
    let raw = body.get("config").cloned().unwrap_or(body);
    let incoming: ImageGenConfig = match serde_json::from_value(raw) {
        Ok(c) => c,
        Err(e) => return validation(format!("生图配置格式无效: {e}")),
    };
    match state.image_gen.update_config(incoming) {
        Ok(view) => {
            state.guards.image_reviews.clear();
            ok_json(json!({ "ok": true, "config": view }))
        }
        Err(e) => validation(e),
    }
}

#[derive(Deserialize)]
pub struct ProbeBody {
    #[serde(default)]
    pub profile_id: String,
}

/// POST /api/image-gen/probe — 探测引擎连通性与可用模型/采样器/Anlas。
pub async fn probe(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ProbeBody>,
) -> ApiResult {
    match state.image_gen.probe_profile(&body.profile_id).await {
        Ok(v) => ok_json(v),
        Err(e) => image_gen_error(e),
    }
}

fn generation_response<T: serde::Serialize>(result: Result<T, GenerationError>) -> Response {
    match result {
        Ok(res) => ok_json(json!({ "ok": true, "result": res })),
        Err(GenerationError::Failed(reason)) => image_gen_error(reason),
        Err(GenerationError::ImageConfirmation { id, reason }) => conflict_json(json!({
            "code":"IMAGE_SPEND_CONFIRM_REQUIRED",
            "error":format!("{reason}。将发送提示词和本次选用的参考素材，可能产生费用，以服务商实际计费为准。确认出图？"),
            "reason":reason,
            "confirmation_id":id,
        })),
        Err(GenerationError::Confirmation { id, estimate }) => {
            let cost = estimate.estimated_anlas;
            let reason = estimate.reasons.join("；");
            let message = if cost == 0 {
                format!("{reason}。本机估算未超出免费档范围，但未核实当前套餐，仍可能消耗 Anlas。确认继续生成？")
            } else {
                format!("本机预计消耗约 {cost} Anlas（{reason}），实际扣点以当前套餐为准。确认继续生成？")
            };
            conflict_json(json!({
                "error": message,
                "code": "ANLAS_CONFIRM_REQUIRED",
                "estimated_anlas": cost,
                "reason": reason,
                "confirmation_id": id,
            }))
        }
    }
}

fn decision_response<T: serde::Serialize>(result: Result<Option<T>, String>) -> Response {
    match result {
        Ok(Some(res)) => ok_json(json!({ "ok": true, "result": res })),
        Ok(None) => ok_json(json!({ "ok": true, "cancelled": true })),
        Err(e) => image_gen_error(e),
    }
}

/// POST /api/image-gen/test — 一键试画或 /img 直接生图。
pub async fn generate_direct(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ImageSubmission<DirectGenerateInput>>,
) -> ApiResult {
    match body {
        ImageSubmission::Prepare(input) => {
            generation_response(state.image_gen.generate_direct_for_ui(input).await)
        }
        ImageSubmission::Decision {
            confirmation_id,
            confirmed_spend,
        } => decision_response(
            state
                .image_gen
                .decide_direct(&confirmation_id, confirmed_spend)
                .await,
        ),
    }
}

const APPEARANCE_KEYWORDS: &[&str] = &[
    "外貌",
    "外观",
    "长相",
    "容貌",
    "发型",
    "发色",
    "长发",
    "短发",
    "刘海",
    "双马尾",
    "马尾",
    "瞳",
    "眼睛",
    "眸",
    "身高",
    "体型",
    "身材",
    "肤色",
    "服装",
    "衣着",
    "穿着",
    "服饰",
    "配饰",
    "发饰",
    "耳饰",
    "项链",
    "脚踝",
    "铃铛",
    "特征",
    "立绘",
    "appearance",
    "hair",
    "eye",
    "outfit",
    "dress",
    "wear",
    "body",
    "face",
    "skin",
    "accessory",
];

/// 按「当前剧情命中关键词 > 外貌描述关键词 > 常态条目」智能筛选世界书词条，避免盲截前几条丢掉人物外貌；
/// 若无有效词条返回空串（绝不注入空标题）。
fn select_relevant_worldbook_excerpt(
    entries: &[crate::parsing::world_book::WorldEntry],
    scene_hint: &str,
    max_chars: usize,
) -> String {
    let scene_lower = scene_hint.to_ascii_lowercase();
    let mut scored: Vec<(i32, usize, &crate::parsing::world_book::WorldEntry)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.enabled && !e.content.trim().is_empty())
        .map(|(idx, e)| {
            let mut score = 0i32;
            if !scene_lower.is_empty() {
                let key_hit = e.keys.iter().any(|k| {
                    let kt = k.trim();
                    !kt.is_empty() && scene_lower.contains(&kt.to_ascii_lowercase())
                });
                let comment_t = e.comment.trim();
                let comment_hit =
                    !comment_t.is_empty() && scene_lower.contains(&comment_t.to_ascii_lowercase());
                if key_hit || comment_hit {
                    score += 100;
                }
            }
            let combined_lower = format!("{} {}", e.comment, e.content).to_ascii_lowercase();
            if APPEARANCE_KEYWORDS
                .iter()
                .any(|kw| combined_lower.contains(kw))
            {
                score += 40;
            }
            if e.constant {
                score += 10;
            }
            (score, idx, e)
        })
        .collect();

    if scored.is_empty() {
        return String::new();
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut out = String::new();
    let mut used = 0usize;
    for (_, _, e) in scored {
        let title = e.comment.trim();
        let body = e.content.trim();
        let line = if title.is_empty() {
            body.to_string()
        } else {
            format!("{title}: {body}")
        };
        let remaining = max_chars.saturating_sub(used);
        if remaining < 40 {
            break;
        }
        let piece: String = line.chars().take(remaining).collect();
        if !out.is_empty() {
            out.push('\n');
            used += 1;
        }
        used += piece.chars().count();
        out.push_str(&piece);
    }
    out
}

fn extract_card_extra_field(data_raw: Option<&Value>, key: &str, max_chars: usize) -> String {
    let Some(raw) = data_raw else {
        return String::new();
    };
    let s = raw
        .get(key)
        .and_then(|v| v.as_str())
        .or_else(|| {
            raw.pointer(&format!("/data/{key}"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("")
        .trim();
    if s.is_empty() {
        String::new()
    } else {
        s.chars().take(max_chars).collect()
    }
}

fn load_character_avatar_ref(
    data_dir: &std::path::Path,
    avatar_path: Option<&str>,
    name_hint: &str,
) -> Option<crate::models::types::ImageRef> {
    use std::io::Read;
    const MAX_BYTES: u64 = 10 * 1024 * 1024;
    let path = crate::services::character_service::resolve_existing_file(
        data_dir,
        "avatars",
        avatar_path?.trim(),
    )?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES as usize {
        return None;
    }
    let mime = crate::utils::image_sniff::sniff_image_mime(&bytes)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(crate::models::types::ImageRef {
        id: "chara-avatar-dna".to_string(),
        mime: mime.to_string(),
        name: name_hint.to_string(),
        data_url: format!("data:{mime};base64,{b64}"),
        label: None,
    })
}

/// 从会话关联的角色卡、智能筛选世界书与（仅当启用且非空时）用户人设提取外观设定，自动喂给副 API 导演防止人物跑偏。
fn build_character_context(state: &AppState, session_id: &str, scene_hint: &str) -> Option<String> {
    let session = state.sessions.get(session_id)?;
    let ch = state.characters.get(&session.character_id)?;
    let mut parts = Vec::new();
    let name = if ch.chara_name.trim().is_empty() {
        ch.name.trim()
    } else {
        ch.chara_name.trim()
    };
    if !name.is_empty() {
        parts.push(format!("角色名：{name}"));
    }
    let desc: String = ch.description.trim().chars().take(3500).collect();
    if !desc.is_empty() {
        parts.push(format!("角色设定：{desc}"));
    }
    let personality = extract_card_extra_field(ch.data_raw.as_ref(), "personality", 600);
    if !personality.is_empty() && !desc.contains(&personality) {
        parts.push(format!("气质与补充：{personality}"));
    }
    let scenario = extract_card_extra_field(ch.data_raw.as_ref(), "scenario", 400);
    if !scenario.is_empty() && !desc.contains(&scenario) {
        parts.push(format!("世界背景：{scenario}"));
    }

    let wb_entries = state.world_books.collect_entries_for_character(&ch.id);
    let wb = select_relevant_worldbook_excerpt(&wb_entries, scene_hint, 3000);
    if !wb.trim().is_empty() {
        parts.push(format!("世界书外观与相关设定：\n{wb}"));
    }

    // 用户人设（按当前角色绑定面具解析，仅启用且外貌/设定非空时注入，绝不传空值）
    if let Some(p_block) = state.user_persona.lock().ok().and_then(|svc| {
        svc.get()
            .resolve_for_character(Some(&ch.id))
            .image_context()
    }) {
        parts.push(p_block);
    }

    // 结构化记忆表服装/外貌联动（Phase 3.1：仅启用且「当前服装与外貌」等标记表非空时注入）
    if let Some(mt_cfg) = state.memory_tables.lock().ok().map(|svc| svc.get()) {
        if mt_cfg.enabled {
            let msgs = state.sessions.get_messages(session_id);
            let snap = crate::services::memory_table_service::resolve_session_snapshot(&msgs, None);
            if let Some(mt_img) =
                crate::services::memory_table_service::format_image_context(&mt_cfg, &snap.snapshot)
            {
                parts.push(mt_img);
            }
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

/// POST /api/image-gen/generate — 为消息生成插画（楼层按钮 / 划词 / 自动析图 / 改词重绘）。
pub async fn generate_for_message(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ImageSubmission<GenerateMessageInput>>,
) -> ApiResult {
    if let ImageSubmission::Decision {
        confirmation_id,
        confirmed_spend,
    } = &body
    {
        if !confirmation_id.starts_with("review-") {
            return decision_response(
                state
                    .image_gen
                    .decide_message(confirmation_id, *confirmed_spend)
                    .await,
            );
        }
    }
    // 只有本次辅助模型确认成功才能建立连接。内联提示词直接进入图片确认。
    let director_approved = matches!(&body, ImageSubmission::Decision { .. });
    let (input, cfg, job) = match review::authorize_job(&state, body) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let director_conn = if director_approved && cfg.director.enabled {
        match resolve_director_connector(
            &state,
            &cfg.director.connection_id,
            &cfg.director.model_override,
        )
        .await
        {
            Ok(c) => Some(c),
            Err(e) => return image_gen_error(e),
        }
    } else {
        None
    };

    generation_response(
        state
            .image_gen
            .generate_for_message_at(cfg, input, director_conn, job)
            .await,
    )
}

/// POST /api/image-gen/cancel/{job_id} — 取消进行中的生图任务。
pub async fn cancel_job(
    State(state): State<Arc<AppState>>,
    Path(job_id): Path<String>,
) -> Json<Value> {
    let cancelled =
        state.guards.image_reviews.cancel(&job_id) | state.image_gen.cancel_job(&job_id);
    Json(json!({ "ok": true, "cancelled": cancelled }))
}

#[derive(Deserialize)]
pub struct SlotMutateBody {
    pub slot_id: String,
    /// select | delete_item | delete_slot
    pub action: String,
    #[serde(default)]
    pub index: Option<usize>,
}

/// PATCH /api/image-gen/messages/{session_id}/{message_id}/slot — 切换版本或删除版本/槽位。
pub async fn mutate_slot(
    State(state): State<Arc<AppState>>,
    Path((session_id, message_id)): Path<(String, i64)>,
    JsonBody(body): JsonBody<SlotMutateBody>,
) -> ApiResult {
    match state.image_gen.mutate_slot(
        &session_id,
        message_id,
        &body.slot_id,
        &body.action,
        body.index,
    ) {
        Ok(slots) => ok_json(json!({ "ok": true, "slots": slots })),
        Err(e) => validation(e),
    }
}

#[derive(serde::Serialize, Deserialize)]
pub struct RewriteBody {
    #[serde(default)]
    pub job_id: Option<String>,
    pub session_id: String,
    pub message_id: i64,
    pub slot_id: String,
    pub original_prompt: String,
    #[serde(default)]
    pub original_negative: String,
    pub instruction: String,
    #[serde(default)]
    pub aspect: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
}

/// POST /api/image-gen/rewrite — Milestone B：AI 自然语言微调提示词并直接重绘追加版本。
pub async fn rewrite_and_regenerate(
    State(state): State<Arc<AppState>>,
    JsonBody(request): JsonBody<ImageSubmission<RewriteBody>>,
) -> ApiResult {
    let (body, cfg, job) = match review::authorize_job(&state, request) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    if body.instruction.trim().is_empty() {
        return validation("请描述你希望修改的画面细节");
    }
    let provider_kind = match body.profile_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => match cfg.profiles.iter().find(|p| p.id == id) {
            Some(p) => p.provider.clone(),
            None => return validation("所选生图引擎已不存在，请重新选择。"),
        },
        _ => cfg
            .active_profile()
            .map(|p| p.provider.clone())
            .unwrap_or(ImageProviderKind::OpenaiCompat),
    };
    let conn = match resolve_director_connector(
        &state,
        &cfg.director.connection_id,
        &cfg.director.model_override,
    )
    .await
    {
        Ok(c) => c,
        Err(e) => return image_gen_error(e),
    };
    if let Err(e) = job.check() {
        return image_gen_error(e);
    }
    let rewritten = match prompt_director::rewrite_prompt(
        &conn,
        &body.original_prompt,
        &body.original_negative,
        &body.instruction,
        &provider_kind,
        job.receiver(),
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return image_gen_error(e),
    };

    let gen_input = GenerateMessageInput {
        session_id: body.session_id,
        message_id: body.message_id,
        slot_id: Some(body.slot_id),
        swipe_index: None,
        anchor_text: None,
        prompt_override: Some(rewritten.prompt.clone()),
        negative_override: Some(rewritten.negative_prompt.clone()),
        caption_override: (!rewritten.caption.is_empty()).then_some(rewritten.caption),
        aspect_override: body.aspect,
        profile_id_override: body.profile_id,
        style_id_override: Some("style-none".to_string()), // 原 prompt 已含画风，避免重复叠两次
        seed_override: None,
        position: None,
        confirmed_spend: false,
        job_id: Some(job.id().to_owned()),
        character_context: None,
    };

    generation_response(
        state
            .image_gen
            .generate_for_message_at(cfg, gen_input, None, job)
            .await,
    )
}

#[derive(serde::Serialize, Deserialize)]
pub struct ExtractDnaBody {
    pub character_id: String,
    #[serde(skip)]
    source: Option<DnaSource>,
}

/// 提交时直接使用本轮复核过的内容，不能在复核后再读一次同路径的图片。
#[derive(serde::Serialize)]
struct DnaSource {
    display_name: String,
    card_desc: String,
    wb_excerpt: String,
    avatar_ref: Option<crate::models::types::ImageRef>,
}

/// POST /api/image-gen/extract-dna — Milestone B：从角色卡、世界书与可选立绘（图文双读）一键提炼外貌 DNA。
pub async fn extract_dna(
    State(state): State<Arc<AppState>>,
    JsonBody(request): JsonBody<ImageSubmission<ExtractDnaBody>>,
) -> ApiResult {
    let (body, cfg) = match review::authorize(&state, request) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let Some(DnaSource {
        display_name,
        card_desc,
        wb_excerpt,
        avatar_ref,
    }) = body.source
    else {
        return validation("请重新确认本次角色资料。");
    };
    let conn = match resolve_director_connector_ex(
        &state,
        &cfg.director.connection_id,
        &cfg.director.model_override,
        avatar_ref.is_some(),
    )
    .await
    {
        Ok(c) => c,
        Err(e) => return image_gen_error(e),
    };
    match state
        .image_gen
        .extract_dna(
            &conn,
            &body.character_id,
            &display_name,
            &card_desc,
            &wb_excerpt,
            avatar_ref,
        )
        .await
    {
        Ok(dna) => ok_json(json!({ "ok": true, "dna": dna })),
        Err(e) => image_gen_error(e),
    }
}

#[derive(Deserialize)]
pub struct GalleryQuery {
    #[serde(default)]
    pub local_history: bool,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub character_id: Option<String>,
    #[serde(default)]
    pub rating: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// GET /api/image-gen/gallery — Milestone B：全会话艺术画廊聚合检索。
pub async fn gallery(
    State(state): State<Arc<AppState>>,
    Query(q): Query<GalleryQuery>,
) -> ApiResult {
    if q.local_history {
        if q.session_id.as_deref().is_some_and(|s| !s.is_empty())
            || q.character_id.as_deref().is_some_and(|s| !s.is_empty())
            || q.rating
                .as_deref()
                .is_some_and(|s| !s.is_empty() && s != "all")
        {
            return ok_json(json!({"items":[],"total":0,"local_history":true}));
        }
        return match state
            .image_gen
            .local_history(q.offset, q.limit.unwrap_or(200))
        {
            Ok((items, total)) => {
                ok_json(json!({"items":items,"total":total,"local_history":true}))
            }
            Err(e) => image_gen_error(e),
        };
    }
    let items = state.image_gen.list_gallery(
        q.session_id.as_deref(),
        q.character_id.as_deref(),
        q.rating.as_deref(),
        q.limit.unwrap_or(200),
    );
    ok_json(json!({ "items": items, "total": items.len() }))
}

/// GET /api/image-gen/export/{session_id} — Milestone B：导出纸质书页式自包含图文 HTML。
pub async fn export_session_html(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Response {
    match state.image_gen.export_illustrated_html(&session_id) {
        Ok(html) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"kedai-illustrated-book.html\"",
                ),
            ],
            html,
        )
            .into_response(),
        Err(e) => not_found(e),
    }
}

#[derive(serde::Serialize, Deserialize)]
pub struct AnalyzeComfyBody {
    #[serde(default)]
    pub workflow_json: Option<String>,
    #[serde(default)]
    pub png_base64: Option<String>,
    #[serde(default)]
    pub use_llm: bool,
}

/// POST /api/image-gen/comfy/analyze — Milestone C：拖拽 ComfyUI PNG/JSON 自动节点绑定 + Diff 预览。
pub async fn analyze_comfy(
    State(state): State<Arc<AppState>>,
    JsonBody(request): JsonBody<ImageSubmission<AnalyzeComfyBody>>,
) -> ApiResult {
    let (body, cfg) = match review::authorize(&state, request) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let conn = if body.use_llm {
        match resolve_director_connector(
            &state,
            &cfg.director.connection_id,
            &cfg.director.model_override,
        )
        .await
        {
            Ok(c) => Some(c),
            Err(e) => return image_gen_error(e),
        }
    } else {
        None
    };
    match state
        .image_gen
        .analyze_comfy_workflow(body.workflow_json, body.png_base64, conn)
        .await
    {
        Ok((workflow_json, proposal)) => ok_json(json!({
            "ok": true,
            "workflow_json": workflow_json,
            "proposal": proposal
        })),
        Err(e) => validation(e),
    }
}

#[derive(Deserialize)]
pub struct ParseVibeBody {
    pub raw_json: String,
    #[serde(default)]
    pub fallback_name: String,
}

/// POST /api/image-gen/nai/parse-vibe — Milestone C：解析 .naiv4vibe 文件。
pub async fn parse_nai_vibe(JsonBody(body): JsonBody<ParseVibeBody>) -> ApiResult {
    let fallback = if body.fallback_name.trim().is_empty() {
        "导入 Vibe"
    } else {
        body.fallback_name.trim()
    };
    match parse_naiv4vibe_json(&body.raw_json, fallback) {
        Ok(items) => ok_json(json!({ "ok": true, "items": items })),
        Err(e) => validation(e),
    }
}

#[derive(Deserialize)]
pub struct UploadRefBody {
    pub name: String,
    pub data_url: String,
}

/// POST /api/image-gen/nai/upload-reference — Milestone C：上传 V5 Precise Reference 参考图落盘。
pub async fn upload_nai_reference(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<UploadRefBody>,
) -> ApiResult {
    let (mime, bytes) = match crate::services::image_service::ImageService::decode_data_url(
        &body.name,
        &body.data_url,
    ) {
        Ok(v) => v,
        Err(e) => return validation(e),
    };
    match state.images.save(&body.name, &mime, &bytes) {
        Ok(r) => ok_json(json!({ "ok": true, "image_ref": r })),
        Err(e) => validation(e),
    }
}

/// GET /api/image-gen/default-styles — 返回内置推荐的无冲突画风预设列表。
pub async fn default_styles() -> Json<Value> {
    Json(json!({ "styles": default_style_presets() }))
}

#[derive(serde::Serialize, Deserialize)]
pub struct AbsorbStyleBody {
    #[serde(default)]
    pub prompt_text: String,
    #[serde(default)]
    pub image_data_url: Option<String>,
    #[serde(default)]
    pub name_hint: String,
}

/// POST /api/image-gen/absorb-style — 从别人分享的提示词、PNG 内嵌元数据或任意参考作品图提纯画风预设。
pub async fn absorb_style(
    State(state): State<Arc<AppState>>,
    JsonBody(request): JsonBody<ImageSubmission<AbsorbStyleBody>>,
) -> ApiResult {
    let (body, cfg) = match review::authorize(&state, request) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let mut raw_text = body.prompt_text.trim().to_string();
    let mut extracted_meta = false;
    let mut vision_ref: Option<crate::models::types::ImageRef> = None;

    if let Some(data_url) = body
        .image_data_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match crate::services::image_service::ImageService::decode_data_url("style-ref", data_url) {
            Ok((mime, bytes)) => {
                if let Some(meta) = extract_png_prompt_metadata(&bytes) {
                    extracted_meta = true;
                    if !raw_text.is_empty() {
                        raw_text.push_str("\n\n");
                    }
                    raw_text.push_str(&meta);
                }
                vision_ref = Some(crate::models::types::ImageRef {
                    id: "style-absorb-temp".to_string(),
                    mime,
                    name: body.name_hint.clone(),
                    data_url: data_url.to_string(),
                    label: None,
                });
            }
            Err(e) => return validation(format!("读取参考图失败: {e}")),
        }
    }

    if raw_text.is_empty() && vision_ref.is_none() {
        return validation("请先粘贴提示词/画师串，或上传一张参考作品图");
    }

    let need_vision = vision_ref.is_some();
    let conn = match resolve_director_connector_ex(
        &state,
        &cfg.director.connection_id,
        &cfg.director.model_override,
        need_vision,
    )
    .await
    {
        Ok(c) => c,
        Err(e) => return image_gen_error(e),
    };
    let (_tx, cancel) = watch::channel(false);
    match prompt_director::absorb_style(&conn, &raw_text, vision_ref, &body.name_hint, cancel).await
    {
        Ok(style) => ok_json(json!({
            "ok": true,
            "style": style,
            "extracted_meta": extracted_meta
        })),
        Err(e) => image_gen_error(e),
    }
}

/// POST /api/image-gen/inpaint — Milestone C：SD WebUI / ComfyUI 局部涂抹重绘。
pub async fn inpaint(
    State(state): State<Arc<AppState>>,
    JsonBody(request): JsonBody<ImageSubmission<InpaintInput>>,
) -> ApiResult {
    let (input, cfg, job) = match review::authorize_job(&state, request) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    match state.image_gen.inpaint_slot_at(input, cfg, job).await {
        Ok(res) => ok_json(json!({ "ok": true, "result": res })),
        Err(e) => image_gen_error(e),
    }
}

#[cfg(test)]
mod tests;
