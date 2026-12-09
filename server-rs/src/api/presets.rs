// 多预设库 API + ST 完整 messages[] 装配预览 + 会话级作者注(Author's Note) API:
// - GET    /api/presets                  列出多预设库与当前激活 ID
// - POST   /api/presets/import           导入 ST 原生预设 JSON(支持 multipart 或 application/json)
// - GET    /api/presets/preview          预览当前激活 ST 预设装配后的完整 messages[]
// - GET    /api/presets/{id}             读取单个预设文档与采样参数
// - PUT    /api/presets/{id}             重命名或更新预设文档(若已激活同步写回 prompt_inject)
// - DELETE /api/presets/{id}             删除预设
// - POST   /api/presets/{id}/activate    一键切换激活预设(绝不静默覆写采样参数)
// - POST   /api/presets/{id}/apply-sampling 按需一键同步采样参数到用户设置
// - GET    /api/chat/sessions/{id}/author-note 读取会话级作者注
// - PUT    /api/chat/sessions/{id}/author-note 保存会话级作者注
use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::agents::engine::messages::st_assemble::StAssembleInput;
use crate::api::app_state::AppState;
use crate::api::characters::{parse_boundary, parse_multipart};
use crate::api::json_body::JsonBody;
use crate::api::{err_with_code, not_found, validation, ErrorCode};
use crate::parsing::macros::MacroCtx;
use crate::parsing::preset::extract_st_preset_regex_scripts;
use crate::parsing::st_preset::{
    export_st_preset_native, parse_st_preset_native, AuthorNoteConfig, StPresetDocument,
};
use crate::services::prompt_inject_service::InjectMode;

const MAX_PRESET_BYTES: usize = 30 * 1024 * 1024;

/// GET /api/presets
pub async fn list_presets(State(state): State<Arc<AppState>>) -> Response {
    let lib = state
        .preset_library
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    Json(json!({
        "ok": true,
        "active_id": lib.active_id(),
        "presets": lib.list(),
        "character_bindings": lib.character_bindings(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct BindCharacterPresetBody {
    #[serde(default)]
    pub preset_id: Option<String>,
}

/// PUT /api/presets/character-binding/{character_id} — 为单张角色卡绑定或解除专属 ST 预设（不改全局激活预设）
pub async fn bind_character_preset(
    State(state): State<Arc<AppState>>,
    AxumPath(character_id): AxumPath<String>,
    JsonBody(body): JsonBody<BindCharacterPresetBody>,
) -> Response {
    let mut lib = state
        .preset_library
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    match lib.bind_character(&character_id, body.preset_id.as_deref()) {
        Ok(()) => Json(json!({
            "ok": true,
            "character_id": character_id,
            "preset_id": lib.bound_preset_id(&character_id),
            "character_bindings": lib.character_bindings(),
        }))
        .into_response(),
        Err(e) => validation(e),
    }
}

/// GET /api/presets/{id}
pub async fn get_preset(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let lib = state
        .preset_library
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    match lib.get(&id) {
        Ok(entry) => Json(json!({ "ok": true, "preset": entry })).into_response(),
        Err(e) => not_found(e),
    }
}

/// GET /api/presets/{id}/export — 导出 SillyTavern 原生 Chat Completion 预设 JSON(可直接放回 OpenAI Settings/)
pub async fn export_preset(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let entry = {
        let lib = state
            .preset_library
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match lib.get(&id) {
            Ok(e) => e,
            Err(err) => return not_found(err),
        }
    };
    let exported = export_st_preset_native(&entry.document);
    let body = serde_json::to_vec_pretty(&exported).unwrap_or_else(|_| b"{}".to_vec());
    let ascii_name: String = entry
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = ascii_name.trim_matches('_');
    let file_name = if stem.is_empty() {
        format!("preset-{id}.json")
    } else {
        format!("{stem}.json")
    };
    (
        StatusCode::OK,
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/json; charset=utf-8".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{file_name}\""),
            ),
        ],
        body,
    )
        .into_response()
}

/// POST /api/presets/import:支持 multipart/form-data(file/name/activate/import_regex)或 application/json
pub async fn import_preset(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if body.len() > MAX_PRESET_BYTES {
        return validation("预设文件超过 30MB 上限");
    }
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let (json_text, fallback_name, activate, import_regex) =
        if let Some(boundary) = parse_boundary(content_type) {
            let parts = match parse_multipart(&body, &boundary) {
                Ok(p) => p,
                Err(e) => return validation(e),
            };
            let Some(file_part) = parts.iter().find(|p| p.field == "file") else {
                return validation("缺少文件字段(file)");
            };
            let text = String::from_utf8_lossy(&file_part.content).to_string();
            let fname = parts
                .iter()
                .find(|p| p.field == "name")
                .map(|p| String::from_utf8_lossy(&p.content).trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    file_part
                        .filename
                        .as_deref()
                        .map(|f| f.trim_end_matches(".json").to_string())
                });
            let act = parts
                .iter()
                .find(|p| p.field == "activate")
                .map(|p| {
                    let v = String::from_utf8_lossy(&p.content).trim().to_lowercase();
                    !matches!(v.as_str(), "0" | "false" | "no" | "off")
                })
                .unwrap_or(true);
            let reg = parts
                .iter()
                .find(|p| p.field == "import_regex")
                .map(|p| String::from_utf8_lossy(&p.content).trim().to_lowercase())
                .unwrap_or_default();
            (text, fname, act, reg)
        } else {
            let text = String::from_utf8_lossy(&body).to_string();
            (text, None, true, String::new())
        };

    let doc = match parse_st_preset_native(&json_text, fallback_name.as_deref()) {
        Ok(d) => d,
        Err(e) => return validation(e),
    };
    let preset_regex = if matches!(import_regex.as_str(), "replace" | "append" | "1" | "true") {
        extract_st_preset_regex_scripts(&json_text).unwrap_or_default()
    } else {
        Vec::new()
    };

    let lib_arc = state.preset_library.clone();
    let pi_arc = state.prompt_inject.clone();
    let regex_arc = state.regex.clone();
    let result = state
        .db_call(move || {
            let mut lib = lib_arc.lock().unwrap_or_else(|e| e.into_inner());
            let entry = lib.create(doc)?;
            if activate {
                lib.set_active(Some(entry.id.clone()))?;
            }
            let active_id = lib.active_id().map(str::to_string);
            let presets = lib.list();
            drop(lib);

            let config = if activate {
                let mut pi = pi_arc.lock().unwrap_or_else(|e| e.into_inner());
                let mut cfg = pi.get().clone();
                cfg.mode = InjectMode::StPreset;
                cfg.st_preset = Some(entry.document.clone());
                cfg.active_preset_id = Some(entry.id.clone());
                pi.set(cfg)?;
                Some(pi.get().clone())
            } else {
                None
            };

            let imported_regex = if preset_regex.is_empty() {
                0
            } else {
                let mut rsvc = regex_arc.lock().unwrap_or_else(|e| e.into_inner());
                if import_regex == "replace" {
                    rsvc.set_scripts(preset_regex)?
                } else {
                    rsvc.append_scripts(preset_regex)?
                }
            };
            Ok::<_, String>((entry, active_id, presets, imported_regex, config))
        })
        .await;

    match result {
        Ok(Ok((entry, active_id, presets, imported_regex, config))) => Json(json!({
            "ok": true,
            "preset": entry,
            "active_id": active_id,
            "presets": presets,
            "imported_regex": imported_regex,
            "config": config,
        }))
        .into_response(),
        Ok(Err(e)) | Err(e) => {
            tracing::error!(error = %e, "导入原生 ST 预设失败");
            err_with_code(
                ErrorCode::Internal,
                "导入预设失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdatePresetBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub document: Option<StPresetDocument>,
}

/// PUT /api/presets/{id}
pub async fn update_preset(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    JsonBody(body): JsonBody<UpdatePresetBody>,
) -> Response {
    let lib_arc = state.preset_library.clone();
    let pi_arc = state.prompt_inject.clone();
    let result = state
        .db_call(move || {
            let mut lib = lib_arc.lock().unwrap_or_else(|e| e.into_inner());
            let entry = lib.update(&id, body.name, body.document)?;
            let is_active = lib.active_id() == Some(id.as_str());
            let presets = lib.list();
            drop(lib);

            let config = if is_active {
                let mut pi = pi_arc.lock().unwrap_or_else(|e| e.into_inner());
                let mut cfg = pi.get().clone();
                cfg.st_preset = Some(entry.document.clone());
                pi.set(cfg)?;
                Some(pi.get().clone())
            } else {
                None
            };
            Ok::<_, String>((entry, presets, config))
        })
        .await;

    match result {
        Ok(Ok((entry, presets, config))) => Json(json!({
            "ok": true,
            "preset": entry,
            "presets": presets,
            "config": config,
        }))
        .into_response(),
        Ok(Err(e)) if e.contains("不存在") => not_found(e),
        Ok(Err(e)) | Err(e) => {
            tracing::error!(error = %e, "更新预设失败");
            err_with_code(
                ErrorCode::Internal,
                "更新预设失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// DELETE /api/presets/{id}
pub async fn delete_preset(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let lib_arc = state.preset_library.clone();
    let pi_arc = state.prompt_inject.clone();
    let result = state
        .db_call(move || {
            let mut lib = lib_arc.lock().unwrap_or_else(|e| e.into_inner());
            let was_active = lib.active_id() == Some(id.as_str());
            let deleted = lib.delete(&id)?;
            let active_id = lib.active_id().map(str::to_string);
            let presets = lib.list();
            drop(lib);

            if deleted && was_active {
                let mut pi = pi_arc.lock().unwrap_or_else(|e| e.into_inner());
                let mut cfg = pi.get().clone();
                cfg.active_preset_id = None;
                cfg.st_preset = None;
                if cfg.mode == InjectMode::StPreset {
                    cfg.mode = InjectMode::Simple;
                }
                let _ = pi.set(cfg);
            }
            Ok::<_, String>((deleted, active_id, presets))
        })
        .await;

    match result {
        Ok(Ok((false, _, _))) => not_found("预设不存在"),
        Ok(Ok((true, active_id, presets))) => Json(json!({
            "ok": true,
            "active_id": active_id,
            "presets": presets,
        }))
        .into_response(),
        Ok(Err(e)) | Err(e) => {
            tracing::error!(error = %e, "删除预设失败");
            err_with_code(
                ErrorCode::Internal,
                "删除预设失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// POST /api/presets/{id}/activate:一键切换激活预设(绝不覆写用户采样参数!)
pub async fn activate_preset(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let lib_arc = state.preset_library.clone();
    let pi_arc = state.prompt_inject.clone();
    let result = state
        .db_call(move || {
            let mut lib = lib_arc.lock().unwrap_or_else(|e| e.into_inner());
            let entry = lib.get(&id)?;
            lib.set_active(Some(id.clone()))?;
            let presets = lib.list();
            drop(lib);

            let mut pi = pi_arc.lock().unwrap_or_else(|e| e.into_inner());
            let mut cfg = pi.get().clone();
            cfg.mode = InjectMode::StPreset;
            cfg.st_preset = Some(entry.document.clone());
            cfg.active_preset_id = Some(id);
            pi.set(cfg)?;
            let config = pi.get().clone();
            Ok::<_, String>((entry, presets, config))
        })
        .await;

    match result {
        Ok(Ok((entry, presets, config))) => Json(json!({
            "ok": true,
            "preset": entry,
            "presets": presets,
            "config": config,
        }))
        .into_response(),
        Ok(Err(e)) if e.contains("不存在") => not_found(e),
        Ok(Err(e)) | Err(e) => {
            tracing::error!(error = %e, "激活预设失败");
            err_with_code(
                ErrorCode::Internal,
                "激活预设失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// POST /api/presets/{id}/apply-sampling:按需一键同步预设采样参数到 RuntimeSettings
pub async fn apply_preset_sampling(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let entry = {
        let lib = state
            .preset_library
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match lib.get(&id) {
            Ok(e) => e,
            Err(err) => return not_found(err),
        }
    };
    let s = entry.document.sampling;
    let _guard = state.guards.settings_update.lock().await;
    let settings_arc = state.settings.clone();
    let data_dir = state.config.data_dir.clone();
    let result = state
        .db_call(move || {
            let mut guard = settings_arc.lock().unwrap_or_else(|e| e.into_inner());
            let mut applied: Vec<&'static str> = Vec::new();
            if let Some(t) = s.temperature.filter(|v| v.is_finite()) {
                guard.default_temperature = t.clamp(0.0, 2.0);
                applied.push("temperature");
            }
            if let Some(p) = s.top_p.filter(|v| v.is_finite()) {
                guard.default_top_p = p.clamp(0.0, 1.0);
                applied.push("top_p");
            }
            if let Some(mt) = s.openai_max_tokens.filter(|v| *v > 0) {
                guard.default_max_tokens = mt.clamp(16, 131072);
                applied.push("max_tokens");
            }
            if let Some(mc) = s.openai_max_context.filter(|v| *v > 0) {
                guard.max_context_tokens = mc.clamp(1024, 2_000_000);
                applied.push("max_context_tokens");
            }
            guard.save(&data_dir)?;
            Ok::<_, String>((
                applied,
                guard.default_temperature,
                guard.default_top_p,
                guard.default_max_tokens,
                guard.max_context_tokens,
            ))
        })
        .await;

    match result {
        Ok(Ok((applied, temperature, top_p, max_tokens, max_context_tokens))) => Json(json!({
            "ok": true,
            "applied": applied,
            "settings": {
                "default_temperature": temperature,
                "default_top_p": top_p,
                "default_max_tokens": max_tokens,
                "max_context_tokens": max_context_tokens,
            },
        }))
        .into_response(),
        Ok(Err(e)) | Err(e) => {
            tracing::error!(error = %e, "同步预设采样参数失败");
            err_with_code(
                ErrorCode::Internal,
                "同步采样参数失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ActiveRegexQuery {
    #[serde(default)]
    pub character_id: Option<String>,
}

/// GET /api/presets/active-regex：返回当前生效 ST 预设（优先单卡专属绑定，其次全局 ST 预设）的专属正则脚本，
/// 供前端显示层自动随预设切换（零污染全局正则库）。
pub async fn active_preset_regex_scripts(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ActiveRegexQuery>,
) -> Response {
    let mut cfg = state
        .prompt_inject
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .clone();
    if let Some(cid) = q.character_id.as_deref().filter(|s| !s.trim().is_empty()) {
        crate::services::preset_library_service::PresetLibraryService::apply_character_binding(
            &state.config.data_dir,
            cid,
            &mut cfg,
        );
    }
    let (preset_name, scripts) =
        if cfg.mode == InjectMode::StPreset {
            match cfg.st_preset.as_ref() {
                Some(doc) => (Some(doc.name.clone()), doc.extract_regex_scripts()),
                None => (None, Vec::new()),
            }
        } else {
            (None, Vec::new())
        };
    Json(json!({
        "ok": true,
        "preset_name": preset_name,
        "scripts": scripts,
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
pub struct PreviewQuery {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub character_id: Option<String>,
    #[serde(default)]
    pub preset_id: Option<String>,
}

/// GET /api/presets/preview:返回当前(或指定)ST 原生预设装配后的完整 messages[] 预览
pub async fn preview_assembled_messages(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PreviewQuery>,
) -> Response {
    let doc = if let Some(ref pid) = q.preset_id {
        let lib = state
            .preset_library
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match lib.get(pid) {
            Ok(e) => e.document,
            Err(e) => return not_found(e),
        }
    } else {
        let pi = state
            .prompt_inject
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        pi.get().st_preset.clone().unwrap_or_default()
    };

    let character = q
        .character_id
        .as_deref()
        .and_then(|cid| state.characters.get(cid));
    let chara_name = character
        .as_ref()
        .map(|c| {
            if !c.chara_name.trim().is_empty() {
                c.chara_name.clone()
            } else {
                c.name.clone()
            }
        })
        .unwrap_or_else(|| "角色".to_string());
    let chara_desc = character
        .as_ref()
        .map(|c| c.description.clone())
        .unwrap_or_default();
    let pick_raw = |k: &str| {
        character
            .as_ref()
            .and_then(|c| c.data_raw.as_ref())
            .and_then(|raw| {
                raw.get(k)
                    .or_else(|| raw.get("data").and_then(|d| d.get(k)))
            })
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let personality = pick_raw("personality");
    let scenario = pick_raw("scenario");
    let mes_example = pick_raw("mes_example");
    let card_sys = pick_raw("system_prompt");
    let card_phi = pick_raw("post_history_instructions");

    let (user_name, user_desc) = {
        let up = state.user_persona.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = up.get();
        if cfg.enabled {
            (
                if cfg.name.trim().is_empty() {
                    "用户".to_string()
                } else {
                    cfg.name.clone()
                },
                cfg.description.clone(),
            )
        } else {
            ("用户".to_string(), String::new())
        }
    };

    let msg_records = q
        .session_id
        .as_deref()
        .map(|sid| state.sessions.get_messages(sid))
        .unwrap_or_default();
    let history: Vec<(String, String)> = msg_records
        .iter()
        .map(|m| (m.role.clone(), m.content.clone()))
        .collect();
    let mut vars: HashMap<String, String> = q
        .session_id
        .as_deref()
        .map(|sid| state.sessions.load_session_vars(sid))
        .unwrap_or_default();
    let author_note = q.session_id.as_deref().map(|sid| {
        state
            .preset_library
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_author_note(sid)
    });
    // 收集角色内嵌 + 绑定/全局世界书,注入全部 ST 八档位置桶与 {{outlet::name}}
    let mut wb_entries = Vec::new();
    let cb_recursive = character
        .as_ref()
        .and_then(|c| c.data_raw.as_ref())
        .and_then(crate::parsing::world_book::character_book_recursive_scanning);
    if let Some(raw) = character.as_ref().and_then(|c| c.data_raw.as_ref()) {
        wb_entries.extend(crate::parsing::world_book::character_book_entries(raw));
    }
    if let Some(cid) = q.character_id.as_deref() {
        wb_entries.extend(state.world_books.collect_entries_for_character(cid));
    }
    let mut avars = crate::parsing::assistant::collect_init_vars(&wb_entries);
    if let Some(sid) = q.session_id.as_deref() {
        let saved = state.sessions.load_assistant_vars(sid);
        if !saved.is_empty() {
            avars = saved;
        }
    }
    let mut rctx = crate::parsing::assistant::RenderCtx::new(&mut avars);
    let (_gen_entries, normal_entries) =
        crate::parsing::assistant::collect_generate_entries_with(&wb_entries, &mut rctx);
    let filtered_wb: Vec<_> = normal_entries
        .into_iter()
        .filter(|e| !crate::agents::engine::messages::is_inject_insertion_comment(&e.comment))
        .collect();
    let cg = crate::services::cache_guard::load(&state.config.data_dir);
    let max_ctx = state.settings_snapshot().max_context_tokens;
    let max_triggered_chars = Some((((max_ctx.max(4096) / 4).max(4096)) as usize) * 3);
    let max_recursion_depth =
        crate::agents::engine::worldbook::effective_recursion_depth(cb_recursive, &filtered_wb);
    let mut world_buckets = crate::agents::engine::worldbook::collect_world_text_grouped_with_opts(
        &filtered_wb,
        &msg_records,
        &mut rctx,
        crate::agents::engine::worldbook::WorldScanOptions {
            max_recursion_depth,
            max_triggered_chars,
            route_triggered_wb_to_tail: cg.enabled && cg.route_triggered_wb_to_tail,
            stabilize_at_depth: cg.enabled && cg.stabilize_at_depth,
            ..Default::default()
        },
    )
    .st_buckets;
    crate::agents::engine::worldbook::inject_st_mvu_protocol_if_missing(
        &mut world_buckets,
        &avars,
        None,
    );
    let banned = state
        .prompt_inject
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .simple
        .banned_words_hint();
    let model = state
        .model
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();

    let mut mctx = MacroCtx {
        character_name: &chara_name,
        character_description: &chara_desc,
        user_name: &user_name,
        user_description: &user_desc,
        user_input: "",
        personality: &personality,
        scenario: &scenario,
        mes_example: &mes_example,
        history: &history,
        vars: &mut vars,
        assistant_vars: Some(&mut avars),
        scopes: None,
        user_avatar_path: "",
        char_avatar_path: "",
        last_swipe_id: None,
        current_swipe_id: None,
    };
    let input = StAssembleInput {
        doc: &doc,
        card: crate::agents::engine::messages::CardTexts {
            description: &chara_desc,
            personality: &personality,
            scenario: &scenario,
            mes_example: &mes_example,
        },
        card_system_prompt: Some(&card_sys),
        card_post_history: Some(&card_phi),
        persona: crate::agents::engine::messages::PersonaTexts {
            user_name: &user_name,
            user_description: &user_desc,
            block: None,
        },
        world_before: &world_buckets.before_char,
        world_after: &world_buckets.after_char,
        world_em_top: &world_buckets.em_top,
        world_em_bottom: &world_buckets.em_bottom,
        world_an_top: &world_buckets.an_top,
        world_an_bottom: &world_buckets.an_bottom,
        world_at_depth: &world_buckets.at_depth,
        world_outlets: if world_buckets.outlets.is_empty() {
            None
        } else {
            Some(&world_buckets.outlets)
        },
        author_note: author_note.as_ref(),
        history: &history,
        history_images: &[],
        chat_id: q.session_id.as_deref(),
        model: Some(&model),
        banned_hint: if banned.is_empty() {
            None
        } else {
            Some(&banned)
        },
        control_prompts: &[],
    };
    let (mut msgs, mut previews) =
        crate::agents::engine::messages::st_assemble::assemble_st_preset_with_opts(
            &input,
            &mut mctx,
            cg.enabled && cg.stabilize_at_depth,
        );
    if cg.enabled && cg.hoist_static_post_rules {
        crate::agents::engine::messages::st_assemble::apply_static_post_hoist(
            &mut msgs,
            &mut previews,
            &doc,
        );
    }
    Json(json!({
        "ok": true,
        "preset_name": doc.name,
        "count": previews.len(),
        "messages": previews,
    }))
    .into_response()
}

// ===================== 会话级作者注 API =====================

/// GET /api/chat/sessions/{id}/author-note
pub async fn get_author_note(
    State(state): State<Arc<AppState>>,
    AxumPath(session_id): AxumPath<String>,
) -> Response {
    let note = state
        .preset_library
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_author_note(&session_id);
    Json(json!({ "ok": true, "author_note": note })).into_response()
}

#[derive(Debug, Deserialize)]
pub struct UpdateAuthorNoteBody {
    pub author_note: AuthorNoteConfig,
}

/// PUT /api/chat/sessions/{id}/author-note
pub async fn update_author_note(
    State(state): State<Arc<AppState>>,
    AxumPath(session_id): AxumPath<String>,
    JsonBody(body): JsonBody<UpdateAuthorNoteBody>,
) -> Response {
    let lib_arc = state.preset_library.clone();
    let result = state
        .db_call(move || {
            let mut lib = lib_arc.lock().unwrap_or_else(|e| e.into_inner());
            lib.set_author_note(&session_id, body.author_note)
        })
        .await;
    match result {
        Ok(Ok(note)) => Json(json!({ "ok": true, "author_note": note })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "保存作者注失败");
            err_with_code(
                ErrorCode::Internal,
                "保存作者注失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}
