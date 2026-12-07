// SillyTavern 一键扫描与迁入 HTTP 路由(L2):
// - GET    /api/st-migrate/detect                 自动探测本机 SillyTavern 目录与多用户列表
// - POST   /api/st-migrate/scan                   只读扫描本地目录或本地 .zip 路径并返回 7 类清单与冲突统计
// - POST   /api/st-migrate/import                 执行本地目录或本地 .zip 路径 7 类勾选一键迁入
// - POST   /api/st-migrate/upload/init            初始化分片流式上传会话（零全量进内存，支持 2GB–12GB 大包）
// - POST   /api/st-migrate/upload/{id}/chunk      顺序追加单个二进制分片直接落盘
// - DELETE /api/st-migrate/upload/{id}            清理暂存的上传 ZIP 临时文件
// - POST   /api/st-migrate/scan-uploaded          只读流式扫描已落盘的上传 ZIP（常驻内存约 10–30MB）
// - POST   /api/st-migrate/import-uploaded        流式迁入已落盘的上传 ZIP，并在完成后自动清理临时文件
// - POST   /api/st-migrate/scan-zip               兼容小包直传扫描
// - POST   /api/st-migrate/import-zip             兼容小包直传迁入
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::api::app_state::AppState;
use crate::api::characters::{parse_boundary, parse_multipart};
use crate::api::json_body::JsonBody;
use crate::api::{err_with_code, validation, ErrorCode};
use crate::services::st_migrate::{
    detect_local_st_installs, execute_st_import, open_local_st_source, open_zip_file_st_source,
    open_zip_st_source, scan_st_source, StMigrateOptions, StMigrateServices,
};

const MAX_ZIP_UPLOAD: usize = 1024 * 1024 * 1024;
/// 流式分片落盘上限：12 GiB（满足 2GB–10GB+ SillyDroid / ST 备份包）
const MAX_STREAMED_ZIP_BYTES: u64 = 12 * 1024 * 1024 * 1024;
/// 单个分片体上限：32 MiB（前端默认 8 MiB/片）
const MAX_UPLOAD_CHUNK_BYTES: usize = 32 * 1024 * 1024;
/// 暂存临时 ZIP 的过期自动回收时间（2 小时）
const TEMP_UPLOAD_TTL: Duration = Duration::from_secs(2 * 60 * 60);

fn tmp_migrate_dir(state: &AppState) -> PathBuf {
    state.config.data_dir.join("tmp-migrate")
}

fn is_valid_upload_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[allow(clippy::result_large_err)]
fn staged_zip_path(state: &AppState, upload_id: &str) -> Result<PathBuf, Response> {
    if !is_valid_upload_id(upload_id) {
        return Err(validation("无效的 upload_id"));
    }
    Ok(tmp_migrate_dir(state).join(format!("{upload_id}.zip")))
}

/// 清理超过 TTL 的残留上传 ZIP，防止手机/电脑磁盘被异常中断的上传长期占用
fn cleanup_stale_uploads(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let expired = ent
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|mt| now.duration_since(mt).ok())
            .is_some_and(|age| age > TEMP_UPLOAD_TTL);
        if expired {
            let _ = std::fs::remove_file(&p);
        }
    }
}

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
        return validation("备份 ZIP 超过 1GB 上限");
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
        return validation("备份 ZIP 超过 1GB 上限");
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

#[derive(Debug, Deserialize)]
pub struct UploadInitBody {
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub total_bytes: Option<u64>,
}

/// POST /api/st-migrate/upload/init：创建分片落盘临时文件，不把大包载入内存
pub async fn upload_init(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<UploadInitBody>,
) -> Response {
    if let Some(total) = body.total_bytes {
        if total > MAX_STREAMED_ZIP_BYTES {
            return validation("备份 ZIP 超过 12GB 单包上限");
        }
    }
    let dir = tmp_migrate_dir(&state);
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        tracing::error!(error = %e, "创建 tmp-migrate 临时目录失败");
        return err_with_code(
            ErrorCode::Internal,
            format!("无法创建临时目录（请检查存储空间权限）：{e}"),
            StatusCode::INTERNAL_SERVER_ERROR,
        );
    }
    let dir_for_clean = dir.clone();
    let _ = tokio::task::spawn_blocking(move || cleanup_stale_uploads(&dir_for_clean)).await;

    let upload_id = uuid::Uuid::new_v4().simple().to_string();
    let target = dir.join(format!("{upload_id}.zip"));
    if let Err(e) = tokio::fs::File::create(&target).await {
        tracing::error!(error = %e, path = %target.display(), "创建上传临时文件失败");
        return err_with_code(
            ErrorCode::Internal,
            format!("无法创建临时文件（请确认设备剩余存储空间充足）：{e}"),
            StatusCode::INTERNAL_SERVER_ERROR,
        );
    }
    let _ = body.filename;
    Json(json!({ "ok": true, "upload_id": upload_id })).into_response()
}

/// POST /api/st-migrate/upload/{upload_id}/chunk：追加一个原始二进制分片直接写入磁盘
pub async fn upload_chunk(
    State(state): State<Arc<AppState>>,
    AxumPath(upload_id): AxumPath<String>,
    body: axum::body::Bytes,
) -> Response {
    if body.len() > MAX_UPLOAD_CHUNK_BYTES {
        return validation("单个上传分片超过 32MB 上限");
    }
    let path = match staged_zip_path(&state, &upload_id) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) => m,
        Err(_) => return validation("上传会话不存在或已过期，请重新选择备份 ZIP"),
    };
    let next_total = meta.len().saturating_add(body.len() as u64);
    if next_total > MAX_STREAMED_ZIP_BYTES {
        let _ = tokio::fs::remove_file(&path).await;
        return validation("备份 ZIP 超过 12GB 单包上限");
    }
    let mut file = match tokio::fs::OpenOptions::new()
        .write(true)
        .append(true)
        .open(&path)
        .await
    {
        Ok(f) => f,
        Err(e) => {
            tracing::error!(error = %e, "打开上传临时文件失败");
            return err_with_code(
                ErrorCode::Internal,
                format!("写入临时文件失败：{e}"),
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };
    if let Err(e) = file.write_all(&body).await {
        tracing::error!(error = %e, "追加写入分片失败");
        let _ = tokio::fs::remove_file(&path).await;
        return err_with_code(
            ErrorCode::Internal,
            format!("写入临时备份失败（可能设备剩余存储空间不足）：{e}"),
            StatusCode::INTERNAL_SERVER_ERROR,
        );
    }
    Json(json!({ "ok": true, "written_bytes": next_total })).into_response()
}

/// DELETE /api/st-migrate/upload/{upload_id}：主动删除已暂存的临时 ZIP
pub async fn upload_cleanup(
    State(state): State<Arc<AppState>>,
    AxumPath(upload_id): AxumPath<String>,
) -> Response {
    let path = match staged_zip_path(&state, &upload_id) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let _ = tokio::fs::remove_file(&path).await;
    Json(json!({ "ok": true })).into_response()
}

#[derive(Debug, Deserialize)]
pub struct ScanUploadedBody {
    pub upload_id: String,
    #[serde(default)]
    pub filename: Option<String>,
}

/// POST /api/st-migrate/scan-uploaded：从磁盘按需 Seek 流式扫描大 ZIP（常驻内存约 10–30MB）
pub async fn scan_uploaded(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ScanUploadedBody>,
) -> Response {
    let path = match staged_zip_path(&state, &body.upload_id) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    if !path.is_file() {
        return validation("上传临时文件不存在或已被清理，请重新选择备份 ZIP");
    }
    let fname = body
        .filename
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "backup.zip".into());
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_zip_file_st_source(&path, &fname)?;
            let svcs = make_services(&st);
            Ok::<_, String>(scan_st_source(&source, &svcs))
        })
        .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "scan": report })).into_response(),
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "流式扫描已上传 SillyTavern ZIP 失败");
            err_with_code(
                ErrorCode::Internal,
                "扫描失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ImportUploadedBody {
    pub upload_id: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub options: StMigrateOptions,
}

/// POST /api/st-migrate/import-uploaded：流式逐文件迁入已落盘 ZIP，完成后自动释放临时文件
pub async fn import_uploaded(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ImportUploadedBody>,
) -> Response {
    let path = match staged_zip_path(&state, &body.upload_id) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    if !path.is_file() {
        return validation("上传临时文件不存在或已被清理，请重新选择备份 ZIP");
    }
    let fname = body
        .filename
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "backup.zip".into());
    let cleanup_path = path.clone();
    let st = state.clone();
    let res = state
        .db_call(move || {
            let source = open_zip_file_st_source(&path, &fname)?;
            let svcs = make_services(&st);
            Ok::<_, String>(execute_st_import(&source, &svcs, &body.options))
        })
        .await;
    match res {
        Ok(Ok(report)) => {
            let _ = tokio::fs::remove_file(&cleanup_path).await;
            Json(json!({ "ok": true, "report": report })).into_response()
        }
        Ok(Err(e)) => validation(e),
        Err(e) => {
            tracing::error!(error = %e, "流式迁入已上传 SillyTavern ZIP 失败");
            err_with_code(
                ErrorCode::Internal,
                "迁入失败,详情见服务端日志",
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }
    }
}
