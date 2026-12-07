//! 原生 Kedai 整库迁入 HTTP 路由：
//! - GET  /api/kedai-migrate/detect       自动探测本机原生 Kedai 目录
//! - POST /api/kedai-migrate/scan         只读扫描本机目录（含累计 Token 统计）
//! - POST /api/kedai-migrate/scan-file    只读扫描上传的 .zip 或 kedai.db（1 GB 限流）
//! - POST /api/kedai-migrate/import       执行本机目录整库合并/覆盖迁入
//! - POST /api/kedai-migrate/import-file  执行上传 .zip 或 kedai.db 整库合并/覆盖迁入

use crate::api::app_state::AppState;
use crate::api::characters::{parse_boundary, parse_multipart};
use crate::api::json_body::JsonBody;
use crate::api::{err_with_code, validation, ErrorCode};
use crate::services::kedai_migrate_service::{
    detect_local_kedai_installs, execute_kedai_import, open_local_kedai_source,
    open_uploaded_kedai_source, scan_kedai_source, KedaiImportOptions,
};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

const MAX_UPLOAD_BYTES: usize = 1024 * 1024 * 1024;

/// GET /api/kedai-migrate/detect
pub async fn detect(State(state): State<Arc<AppState>>) -> Response {
    let cur_dir = state.config.data_dir.clone();
    match state
        .db_call(move || detect_local_kedai_installs(&cur_dir))
        .await
    {
        Ok(installs) => Json(json!({ "ok": true, "installs": installs })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "探测本地原生 Kedai 失败");
            err_with_code(
                ErrorCode::Internal,
                "探测失败，详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ScanLocalBody {
    pub path: String,
}

/// POST /api/kedai-migrate/scan
pub async fn scan_local(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ScanLocalBody>,
) -> Response {
    let cur_dir = state.config.data_dir.clone();
    let res = state
        .db_call(move || {
            let source = open_local_kedai_source(&body.path, &cur_dir)?;
            scan_kedai_source(&source)
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "scan": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "扫描原生 Kedai 目录失败");
            err_with_code(
                ErrorCode::Internal,
                "扫描失败，详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// POST /api/kedai-migrate/scan-file
pub async fn scan_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if body.len() > MAX_UPLOAD_BYTES {
        return validation("上传文件超过 1GB 上限");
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
    let fname = file.filename.unwrap_or_else(|| "kedai-backup.zip".into());
    let bytes = file.content;
    let res = state
        .db_call(move || {
            let source = open_uploaded_kedai_source(&bytes, &fname)?;
            scan_kedai_source(&source)
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "scan": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "扫描上传的原生 Kedai 数据包失败");
            err_with_code(
                ErrorCode::Internal,
                "扫描数据包失败，详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ImportLocalBody {
    pub path: String,
    #[serde(default)]
    pub options: KedaiImportOptions,
}

/// POST /api/kedai-migrate/import
pub async fn import_local(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ImportLocalBody>,
) -> Response {
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_local_kedai_source(&body.path, &st.config.data_dir)?;
            execute_kedai_import(&source, &st.db, &st.config, &body.options)
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "report": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "执行原生 Kedai 整库迁入失败");
            err_with_code(
                ErrorCode::Internal,
                "迁入失败，详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

/// POST /api/kedai-migrate/import-file
pub async fn import_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if body.len() > MAX_UPLOAD_BYTES {
        return validation("上传文件超过 1GB 上限");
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
    let mut file_bytes: Option<(String, Vec<u8>)> = None;
    let mut options = KedaiImportOptions::default();
    for p in parts {
        if let Some(fname) = p.filename {
            file_bytes = Some((fname, p.content));
        } else if p.field == "options" {
            if let Ok(s) = std::str::from_utf8(&p.content) {
                if let Ok(parsed) = serde_json::from_str::<KedaiImportOptions>(s) {
                    options = parsed;
                }
            }
        }
    }
    let Some((fname, bytes)) = file_bytes else {
        return validation("缺少文件字段(file)");
    };
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_uploaded_kedai_source(&bytes, &fname)?;
            execute_kedai_import(&source, &st.db, &st.config, &options)
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "report": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "执行上传原生 Kedai 数据包迁入失败");
            err_with_code(
                ErrorCode::Internal,
                "迁入失败，详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}
