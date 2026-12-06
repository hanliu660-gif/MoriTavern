// 用户设定 API(USERPERSONA-1):角色扮演专属的全局用户角色配置。
// GET/PUT /api/user-persona;配置独立落 DATA_DIR/user_persona.json。
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{err_with_code, validation, ErrorCode};
use crate::parsing::st_persona::{export_st_personas_json, parse_st_personas_json};
use crate::services::user_persona_service::{
    UserPersonaConfig, UserPersonaItem, MAX_DESCRIPTION_CHARS, MAX_NAME_CHARS, MAX_PERSONAS,
};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

/// 响应线格式:`{ ok, config }`。GET 即使 enabled=false 也返回已存文本,
/// 便于用户切换开关不丢内容。
#[derive(Serialize)]
pub struct UserPersonaResponse {
    pub ok: bool,
    pub config: UserPersonaConfig,
}

/// GET /api/user-persona:读取用户设定(总是返回当前落盘/内存值)
pub async fn get(State(state): State<Arc<AppState>>) -> Response {
    let config = state
        .user_persona
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .clone();
    Json(UserPersonaResponse { ok: true, config }).into_response()
}

/// PUT body:全量配置
#[derive(Debug, Deserialize)]
pub struct UpdateUserPersonaBody {
    pub config: UserPersonaConfig,
}

/// PUT /api/user-persona:归一化 + 校验(name ≤64 / description ≤4000)→ 原子落盘。
pub async fn update(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<UpdateUserPersonaBody>,
) -> Response {
    let svc = state.user_persona.clone();
    let result = state
        .db_call(move || {
            let mut svc = svc.lock().unwrap_or_else(|e| e.into_inner());
            svc.set(body.config).map(|()| svc.get().clone())
        })
        .await;
    match result {
        Ok(Ok(config)) => Json(UserPersonaResponse { ok: true, config }).into_response(),
        // 校验失败文案含字段名,便于用户定位;写盘错误原文(可能含路径)只进日志。
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "保存用户设定失败");
            err_with_code(
                ErrorCode::Internal,
                "保存失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// PUT /api/user-persona/binding 请求体：按角色绑定或解绑专属面具。
#[derive(Debug, Deserialize)]
pub struct UpdatePersonaBindingBody {
    pub character_id: String,
    #[serde(default)]
    pub persona_id: Option<String>,
}

/// PUT /api/user-persona/binding：快捷切换指定角色卡绑定的面具。
pub async fn update_binding(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<UpdatePersonaBindingBody>,
) -> Response {
    let svc = state.user_persona.clone();
    let result = state
        .db_call(move || {
            let mut svc = svc.lock().unwrap_or_else(|e| e.into_inner());
            svc.set_character_binding(&body.character_id, body.persona_id.as_deref())
                .map(|()| svc.get().clone())
        })
        .await;
    match result {
        Ok(Ok(config)) => Json(UserPersonaResponse { ok: true, config }).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "更新角色面具绑定失败");
            err_with_code(
                ErrorCode::Internal,
                "保存失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// GET /api/user-persona/export — 导出 SillyTavern Persona Management 可直接 Restore 的 JSON
pub async fn export_st(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state
        .user_persona
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .clone();
    let items: Vec<(String, String, String)> = if cfg.personas.is_empty() {
        if !cfg.name.trim().is_empty() || !cfg.description.trim().is_empty() {
            vec![(
                "default".to_string(),
                cfg.name.clone(),
                cfg.description.clone(),
            )]
        } else {
            Vec::new()
        }
    } else {
        cfg.personas
            .iter()
            .map(|p| (p.id.clone(), p.name.clone(), p.description.clone()))
            .collect()
    };
    let exported = export_st_personas_json(&items, &cfg.default_persona_id);
    let body = serde_json::to_vec_pretty(&exported).unwrap_or_else(|_| b"{}".to_vec());
    (
        StatusCode::OK,
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/json; charset=utf-8".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                "attachment; filename=\"kedai-personas.json\"".to_string(),
            ),
        ],
        body,
    )
        .into_response()
}

/// POST /api/user-persona/import — 导入 SillyTavern Persona JSON(`personas_*.json` 或 `settings.json`)
pub async fn import_st(
    State(state): State<Arc<AppState>>,
    JsonBody(raw): JsonBody<serde_json::Value>,
) -> Response {
    let parsed = match parse_st_personas_json(&raw) {
        Ok(p) => p,
        Err(e) => return validation(e),
    };
    if parsed.items.is_empty() {
        return validation("未解析到任何有效人设面具");
    }
    let svc = state.user_persona.clone();
    let result = state
        .db_call(move || {
            let mut guard = svc.lock().unwrap_or_else(|e| e.into_inner());
            let mut next = guard.get().clone();
            let mut imported = 0usize;
            let mut skipped = 0usize;
            let mut default_id: Option<String> = None;
            for item in &parsed.items {
                if next.personas.len() >= MAX_PERSONAS {
                    skipped += 1;
                    continue;
                }
                let clean_name: String = item.name.trim().chars().take(MAX_NAME_CHARS).collect();
                let clean_desc: String = item
                    .description
                    .trim()
                    .chars()
                    .take(MAX_DESCRIPTION_CHARS)
                    .collect();
                if let Some(existing) = next
                    .personas
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(&clean_name))
                {
                    if parsed.default_avatar.as_deref() == Some(item.avatar_key.as_str()) {
                        default_id = Some(existing.id.clone());
                    }
                    skipped += 1;
                    continue;
                }
                let id = format!("st-{}", next.personas.len() + 1);
                if parsed.default_avatar.as_deref() == Some(item.avatar_key.as_str()) {
                    default_id = Some(id.clone());
                }
                next.personas.push(UserPersonaItem {
                    id,
                    name: clean_name,
                    description: clean_desc,
                    visual_tags: String::new(),
                });
                imported += 1;
            }
            if imported > 0 {
                next.enabled = true;
                if let Some(did) = default_id {
                    next.default_persona_id = did;
                }
                guard.set(next)?;
            }
            Ok::<_, String>((imported, skipped, guard.get().clone()))
        })
        .await;
    match result {
        Ok(Ok((imported, skipped, config))) => Json(json!({
            "ok": true,
            "imported": imported,
            "skipped": skipped,
            "config": config,
        }))
        .into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "导入 ST 人设面具失败");
            err_with_code(
                ErrorCode::Internal,
                "导入人设失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}
