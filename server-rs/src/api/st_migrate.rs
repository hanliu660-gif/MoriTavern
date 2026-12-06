// SillyTavern 一键扫描与迁入 HTTP 路由(L2):
// - GET  /api/st-migrate/detect      自动探测本机 SillyTavern 目录与多用户列表
// - POST /api/st-migrate/scan        只读扫描本地目录并返回 7 类清单与冲突统计
// - POST /api/st-migrate/scan-zip    只读扫描上传的 ST 官方备份 ZIP(default-user-*.zip)
// - POST /api/st-migrate/import      执行本地目录 7 类勾选一键迁入
// - POST /api/st-migrate/import-zip  执行 ZIP 备份包 7 类勾选一键迁入
use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::api::app_state::AppState;
use crate::api::characters::{parse_boundary, parse_multipart};
use crate::api::json_body::JsonBody;
use crate::api::{err_with_code, validation, ErrorCode};
use crate::services::st_migrate::{
    detect_local_st_installs, execute_st_import, open_local_st_source, open_zip_st_source,
    scan_st_source, StMigrateOptions, StMigrateServices,
};

const MAX_ZIP_UPLOAD: usize = 256 * 1024 * 1024;

fn make_services(state: &AppState) -> StMigrateServices<'_> {
    StMigrateServices {
        characters: &state.characters,
        sessions: &state.sessions,
        world_books: &state.world_books,
        preset_library: &state.preset_library,
        regex: &state.regex,
        quick_replies: &state.quick_replies,
        user_persona: &state.user_persona,
    }
}

/// GET /api/st-migrate/detect
pub async fn detect(State(state): State<Arc<AppState>>) -> Response {
    match state.db_call(detect_local_st_installs).await {
        Ok(installs) => Json(json!({ "ok": true, "installs": installs })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "探测本地 SillyTavern 失败");
            err_with_code(
                ErrorCode::Internal,
                "探测失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ScanLocalBody {
    pub path: String,
    #[serde(default)]
    pub user_handle: Option<String>,
}

/// POST /api/st-migrate/scan
pub async fn scan_local(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ScanLocalBody>,
) -> Response {
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_local_st_source(&body.path, body.user_handle.as_deref())?;
            let svcs = make_services(&st);
            Ok::<_, String>(scan_st_source(&source, &svcs))
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "scan": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "扫描本地 SillyTavern 失败");
            err_with_code(
                ErrorCode::Internal,
                "扫描失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// POST /api/st-migrate/scan-zip
pub async fn scan_zip(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if body.len() > MAX_ZIP_UPLOAD {
        return validation("备份 ZIP 超过 256MB 上限");
    }
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Some(boundary) = parse_boundary(content_type) else {
        return validation("缺少 multipart 文件字段(file)");
    };
    let parts = match parse_multipart(&body, &boundary) {
        Ok(p) => p,
        Err(e) => return validation(e),
    };
    let Some(file) = parts.into_iter().find(|p| p.filename.is_some()) else {
        return validation("缺少文件字段(file)");
    };
    let fname = file.filename.unwrap_or_else(|| "backup.zip".into());
    let bytes = file.content;
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_zip_st_source(&bytes, &fname)?;
            let svcs = make_services(&st);
            Ok::<_, String>(scan_st_source(&source, &svcs))
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "scan": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "扫描 SillyTavern ZIP 失败");
            err_with_code(
                ErrorCode::Internal,
                "扫描失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ImportLocalBody {
    pub path: String,
    #[serde(default)]
    pub user_handle: Option<String>,
    #[serde(default)]
    pub options: StMigrateOptions,
}

/// POST /api/st-migrate/import
pub async fn import_local(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ImportLocalBody>,
) -> Response {
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_local_st_source(&body.path, body.user_handle.as_deref())?;
            let svcs = make_services(&st);
            Ok::<_, String>(execute_st_import(&source, &svcs, &body.options))
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "report": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "迁入本地 SillyTavern 失败");
            err_with_code(
                ErrorCode::Internal,
                "迁入失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// POST /api/st-migrate/import-zip
pub async fn import_zip(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if body.len() > MAX_ZIP_UPLOAD {
        return validation("备份 ZIP 超过 256MB 上限");
    }
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Some(boundary) = parse_boundary(content_type) else {
        return validation("缺少 multipart 文件字段(file)");
    };
    let parts = match parse_multipart(&body, &boundary) {
        Ok(p) => p,
        Err(e) => return validation(e),
    };
    let options = parts
        .iter()
        .find(|p| p.field == "options")
        .and_then(|p| serde_json::from_slice::<StMigrateOptions>(&p.content).ok())
        .unwrap_or_default();
    let Some(file) = parts.into_iter().find(|p| p.filename.is_some()) else {
        return validation("缺少文件字段(file)");
    };
    let fname = file.filename.unwrap_or_else(|| "backup.zip".into());
    let bytes = file.content;
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_zip_st_source(&bytes, &fname)?;
            let svcs = make_services(&st);
            Ok::<_, String>(execute_st_import(&source, &svcs, &options))
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "report": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "迁入 SillyTavern ZIP 失败");
            err_with_code(
                ErrorCode::Internal,
                "迁入失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}
