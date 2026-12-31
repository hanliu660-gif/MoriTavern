//! Auth、Origin 与维护租约由总路由统一设置。本模块内只传递受限 JSON。
use crate::api::{app_state::AppState, err_status};
use crate::mori_plugin::{handle, Operation};
use axum::{
    body::to_bytes,
    extract::{DefaultBodyLimit, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use std::sync::Arc;
use tokio::sync::Semaphore;

const LIMIT: usize = 12 * 1024 * 1024;
static JOBS: Semaphore = Semaphore::const_new(6);

pub(super) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/mori/v1/library", get(library))
        .route("/api/mori/v1/inspect", post(inspect))
        .route("/api/mori/v1/pack", post(pack))
        .route("/api/mori/v1/install", post(install))
        .route("/api/mori/v1/source", post(source))
        .route("/api/mori/v1/enable", post(enable))
        .route("/api/mori/v1/disable", post(disable))
        .route("/api/mori/v1/rollback", post(rollback))
        .route("/api/mori/v1/uninstall", post(uninstall))
        .route("/api/mori/v1/settings", post(settings))
        .route("/api/mori/v1/safe-mode", post(safe_mode))
        .route("/api/mori/v1/export-data", post(export_data))
        .route("/api/mori/v1/preview", post(preview))
        .route("/api/mori/v1/run", post(run))
        .layer(DefaultBodyLimit::max(LIMIT))
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
}

macro_rules! endpoints{
    ($($name:ident=>$kind:ident),+ $(,)?)=>{
        $(async fn $name(State(state):State<Arc<AppState>>,req:Request)->Response {
            dispatch(state,req,Operation::$kind).await
        })+
    }
}
endpoints!(library=>Library,inspect=>Inspect,pack=>Pack,install=>Install,source=>Source,
    enable=>Enable,disable=>Disable,rollback=>Rollback,uninstall=>Uninstall,settings=>Settings,
    safe_mode=>SafeMode,export_data=>ExportData,preview=>Preview,run=>Run);

async fn dispatch(state: Arc<AppState>, req: Request, op: Operation) -> Response {
    // 在收取大包前限制并发。客户端中止也要由实际任务持有 permit 与资料库租约直至退出。
    let Ok(permit) = JOBS.try_acquire() else {
        return err_status("插件请求繁忙，请稍后重试。", StatusCode::TOO_MANY_REQUESTS);
    };
    let max = match op {
        Operation::Inspect | Operation::Pack | Operation::Install | Operation::Preview => LIMIT,
        Operation::Run => 3 * 1024 * 1024,
        Operation::Settings => 512 * 1024,
        _ => 16 * 1024,
    };
    let Ok(bytes) = to_bytes(req.into_body(), max).await else {
        return err_status(
            "插件请求过大或未能完整读取。",
            StatusCode::PAYLOAD_TOO_LARGE,
        );
    };
    let result = crate::models::data_activity::spawn_blocking(move || {
        let _permit = permit;
        let root = if op.offline() {
            None
        } else {
            state.config.extension_private_dir().ok()
        };
        handle(op, root.as_deref(), &bytes)
    })
    .await;
    match result {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => err_status(error.message, error.status),
        Err(_) => err_status(
            "插件操作未完成，请刷新插件状态。",
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    }
}
