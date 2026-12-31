// API 路由组装 + health + 头像静态服务 + SPA 回退
//
// 代际: L2(中层·干 / Orchestration)——HTTP 面编排层。
// 判据: 路由 handler 薄、委托 services;承担鉴权与 SSE 流装配。
// 纪律: 本层的 `app_state.rs` 是**组合根装配点**(把各层拼装成可运行系统),
//       故允许依赖各层(含 L3 的 mcp/plugins)——这是分层架构对组合根的通用豁免,
//       已在 arch-layers.json 登记为 class=wiring。
// 详见 docs/契约-架构与数据.md §2.2、§3(entry 与组合根说明)。
// 路由表按域拆至 routes/ 子模块;静态文档与 SPA 回退在 static_files.rs;
// 响应工具(WithStatus/db_err/sse_response)在 util.rs;
// 结构化错误码(ErrorCode/err_with_code)在 errors.rs,经下方再导出保持 crate::api::* 路径不变。
pub mod agent;
pub mod app_state;
pub mod app_update;
pub mod audio;
pub mod aux_api;
pub mod characters;
pub mod chat;
pub mod chat_outbound;
pub mod chat_raw;
pub mod compat_diag;
mod data_activity;
pub mod data_location;
pub mod diagnostics;
pub mod group_chat;
pub mod image_gen;
pub mod import_export;
pub mod imports;
pub mod kaleido;
pub mod kedai_migrate;
pub(crate) mod library_backup;
pub mod macros;
pub mod memory;
pub mod memory_tables;
pub(crate) mod mori_plugin;
pub(crate) mod mvu_retry;
pub mod phone_sim;
pub mod presets;
pub mod prompt_inject;
pub mod quick_replies;
pub mod regex_scripts;
pub(crate) mod rescue_restore;
pub mod resource;
pub mod route_guard;
pub mod security;
pub mod sessions;
pub mod settings;
pub mod slash_commands;
pub mod slash_eval;
pub mod st_migrate;
pub(crate) mod storage_usage;
pub mod sync;
pub mod tokens;
pub mod tool_permissions;
pub mod tts;
pub mod undo;
pub mod user_persona;
pub mod user_scripts;
pub mod variables;
pub mod world_books;

mod errors;
pub(crate) mod json_body;
pub(crate) mod request_id;
pub(crate) mod routes;
pub(crate) mod static_files;
mod util;

// 统一错误出口(api/errors.rs):handler 一律用这些构造器,勿再就地拼 Json。
// code_for_status 仅供 errors.rs 内部由 err_status 使用,不再对外导出。
pub(crate) use errors::{
    conflict, err_status, err_with_code, internal, not_found, upstream, validation, ErrorCode,
};
pub use util::WithStatus;
pub(crate) use util::{
    content_disposition_attachment, db_err, sanitize_export_filename, sse_response,
};

use crate::api::app_state::AppState;
use axum::extract::{DefaultBodyLimit, Query};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

/// /api/health 查询参数:仅 `deep=1`(或 `deep=true`)触发整库 `PRAGMA quick_check`
#[derive(Deserialize)]
struct HealthQuery {
    #[serde(default)]
    deep: Option<String>,
}

/// health 的 DB 依赖探活:返回 "ok" / "error"(不 panic,不改变 liveness 语义)。
///
/// - 默认只跑 `SELECT 1`(廉价,每次请求可跑,验证连接池可取连接且库可读);
/// - `deep` 为真时改跑 `PRAGMA quick_check`(整库一致性校验,大库代价高,仅显式 ?deep=1 触发)。
///
/// 取连接失败或 SQL 出错一律记 "error"——依赖降级要可见,但不影响 `ok` 字段(见 handler 注释)。
fn probe_db(db: &crate::models::db::Db, deep: bool) -> &'static str {
    let Ok(conn) = db.read() else {
        return "error";
    };
    let healthy = if deep {
        conn.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
            .map(|value| value == "ok")
            .unwrap_or(false)
    } else {
        conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            .map(|value| value == 1)
            .unwrap_or(false)
    };
    if healthy {
        "ok"
    } else {
        "error"
    }
}

/// 方法不允许的统一响应(批次 1):405 + `{error, code: VALIDATION}`。
/// 供 `Router::method_not_allowed_fallback` 使用——此前是 405 空 body,前端只能
/// 显示「请求失败 405」;补 code 后与 errors.rs 的错误契约一致,可程序化分支。
async fn method_not_allowed_json() -> Response {
    err_with_code(
        ErrorCode::Validation,
        "请求方法不被该接口支持",
        StatusCode::METHOD_NOT_ALLOWED,
    )
}

/// 组装全部路由(API + 头像 + 前端静态)
pub fn build_router(state: Arc<AppState>) -> Router {
    // 健康检查暴露数据目录:桌面壳/启动器复用已运行实例前据此校验指向同一数据目录,
    // 防止静默挂到另一套库(双数据目录分叉期间「聊天记录丢失」的隐形放大器)
    let health_data_dir = state.config.data_dir.to_string_lossy().to_string();
    // health 的依赖探测句柄(Arc 克隆,使 handler 闭包不持有整个 AppState)
    let health_db = state.db.clone();
    // 大体积迁移 ZIP 路由独立限流（最大 1GB）：
    // Axum 的 DefaultBodyLimit 外层会用 Limited(35MB) 包装请求体，内层子路由无法放大外层上限；
    // 因此必须把常规路由（35MB）与迁移 ZIP 路由（1GB）分别挂好限流后再 merge，再统一套鉴权/CORS/request_id。
    let zip_migrate_routes = Router::new()
        .route("/api/st-migrate/scan-zip", post(st_migrate::scan_zip))
        .route("/api/st-migrate/import-zip", post(st_migrate::import_zip))
        .route(
            "/api/kedai-migrate/scan-file",
            post(kedai_migrate::scan_file),
        )
        .route(
            "/api/kedai-migrate/import-file",
            post(kedai_migrate::import_file),
        )
        .layer(DefaultBodyLimit::max(1024 * 1024 * 1024));

    let regular_routes = Router::new()
        // 健康检查:顺带暴露构建指纹(version/build_id/build_time,均由 build.rs 在
        // 编译期注入),测试版与便携版是否同步可经此端点直接比对,见 MAINTENANCE.md。
        .route(
            "/api/health",
            get(move |Query(query): Query<HealthQuery>| {
                let data_dir = health_data_dir.clone();
                let db = health_db.clone();
                async move {
                    // deep=1/true 才跑整库 quick_check(见 probe_db);放 spawn_blocking,
                    // 避免大库全量校验阻塞 tokio worker。
                    let deep = query
                        .deep
                        .as_deref()
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                    let db_status = if deep {
                        let db = db.clone();
                        crate::models::data_activity::spawn_blocking(move || probe_db(&db, true))
                            .await
                            .unwrap_or("error")
                    } else {
                        probe_db(&db, false)
                    };
                    let web_patch_ver = crate::services::web_patch_service::load_compatible_meta(
                        std::path::Path::new(&data_dir),
                    )
                    .map(|m| m.patch_version);
                    Json(json!({
                        // 冻结点:恒 true(liveness)。src-tauri 的 health_ok() 以此字段
                        // 判定「已有实例在运行」,用于单实例复用/端口竞态,不得改为依赖态。
                        "ok": true,
                        "ts": chrono::Utc::now().timestamp_millis(),
                        "version": env!("CARGO_PKG_VERSION"),
                        "web_patch_version": web_patch_ver,
                        "build_id": crate::assets_dist_hash(),
                        "build_time": crate::assets_build_time(),
                        "data_dir": data_dir,
                        // 依赖态:db 不可用时置 "error",但 ok 仍为 true(依赖降级 ≠ 进程不活)
                        "dependencies": { "db": db_status },
                    }))
                }
            }),
        )
        // 同源页面仅在 loopback Host/Origin 下引导内存 token;响应禁止缓存。
        .route("/api/bootstrap", get(static_files::bootstrap))
        // 头像静态服务
        .route("/api/avatars/{file}", get(static_files::avatar_file))
        // 图像静态服务(聊天贴图与工具图像;视觉能力包 D2;免 Bearer 理由见 security.rs)
        .route("/api/images/{file}", get(static_files::image_file))
        // 角色卡脚本沙箱文档(独立 CSP,绕过全站 script-src 'self' 对内联脚本的限制)
        .route("/sandbox.html", get(static_files::sandbox_document))
        // 角色卡远程资源界面宿主文档(独立 CSP:允许作者页面脚本/网络,断掉与宿主的一切共享)
        .route(
            "/resource-frame.html",
            get(static_files::resource_frame_document),
        )
        // 消息渲染面板宿主文档(TH-render 等价物:独立 CSP,断掉一切网络出口)
        .route(
            "/render-frame.html",
            get(static_files::render_frame_document),
        )
        // 分域 API 路由(实现见 routes/ 子模块;merge 后统一 with_state,与原单链语义一致)
        .merge(routes::chat::chat_routes())
        .merge(routes::settings::settings_routes())
        .merge(routes::content::content_routes())
        .merge(routes::misc::misc_routes())
        .route("/api/storage/usage", get(storage_usage::usage))
        .route("/api/storage/cleanup", post(storage_usage::cleanup))
        // 常规上传 body 限制:axum 默认 2MB,角色卡/世界书/预设 30MB 上限放行到 35MB
        .layer(DefaultBodyLimit::max(35 * 1024 * 1024));

    regular_routes
        .merge(zip_migrate_routes)
        .merge(library_backup::router())
        .merge(mori_plugin::router())
        .merge(
            Router::new()
                .route("/api/import/rescue-bundle", post(rescue_restore::restore))
                .layer(DefaultBodyLimit::max(65 * 1024 * 1024)),
        )
        // 前端静态(生产:磁盘 dist 或内嵌);SPA 回退
        .fallback(static_files::spa_fallback)
        // 方法不允许(如 DELETE /api/health / GET /api/chat/send):axum 默认回 405
        // **空 body**,前端 request() 解析不出 error/code,只能显示「请求失败 405」。
        // 批次 1 统一为 JSON + code(与 errors.rs 的错误契约一致)。
        .method_not_allowed_fallback(method_not_allowed_json)
        .with_state(state.clone())
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            data_activity::guard,
        ))
        .layer(axum::middleware::from_fn_with_state(state, security::guard))
        // CORS:仅放行本机来源(浏览器同源页面本不需要 CORS;此限制用于挡住恶意网页
        // 跨域读取/触发本地服务,同时兼容开发模式 Vite(5173)与桌面窗口)。
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::AllowOrigin::predicate(|origin, _| {
                    let host = origin.to_str().ok().and_then(|o| {
                        o.trim_start_matches("http://")
                            .trim_start_matches("https://")
                            .split('/')
                            .next()
                            .and_then(|h| h.split(':').next())
                    });
                    matches!(host, Some("127.0.0.1") | Some("localhost"))
                }))
                .allow_methods(tower_http::cors::Any)
                .allow_headers(tower_http::cors::Any),
        )
        // 请求关联 ID + 访问日志:必须放在**链尾**,成为最外层。
        // axum 的 `.layer()` 是「后加者在外层」,故从外到内为
        // request_id → CORS → DefaultBodyLimit → security::guard → handler。
        // security::guard 的 401/403 早退响应因此也在本层之内,响应头同样带上
        // X-Request-Id(早退路径的可定位性是本批次的关键验收点)。
        .layer(axum::middleware::from_fn(request_id::attach))
}
