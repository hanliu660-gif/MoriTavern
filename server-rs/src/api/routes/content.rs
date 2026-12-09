// 世界书 / 契约 / 契约历史 / 变量引擎 / 提示词注入 / 全局正则 / 快速回复路由(自 api/mod.rs build_router 迁入)
use crate::api::app_state::AppState;
use crate::api::{
    contract_history, contracts, image_gen, kaleido, memory_tables, presets, prompt_inject,
    quick_replies, regex_scripts, route_guard, st_migrate, user_persona, world_books,
};
use axum::routing::{get, patch, post, put};
use axum::Router;
use std::sync::Arc;

pub(crate) fn content_routes() -> Router<Arc<AppState>> {
    Router::new()
        // 世界书
        .route("/api/world-books", get(world_books::list))
        .route("/api/world-books/upload", post(world_books::upload))
        .route(
            "/api/world-books/auto-assign-check",
            get(world_books::auto_assign_check),
        )
        .route(
            "/api/world-books/{id}",
            put(world_books::update).delete(world_books::delete),
        )
        .route(
            "/api/world-books/{id}/export",
            get(world_books::export_world_book),
        )
        .route(
            "/api/world-books/{id}/entries",
            get(world_books::entries)
                .put(world_books::save_entries)
                .post(world_books::add_entry),
        )
        // 角色卡内嵌世界书(character_book)条目编辑
        .route(
            "/api/characters/{id}/world-entries",
            get(world_books::character_entries).put(world_books::save_character_entries),
        )
        // 契约编辑(P6 面板):读/写/移除角色卡内嵌契约(extensions.nlkaleido)
        .route(
            "/api/characters/{id}/contract",
            get(contracts::get)
                .put(contracts::put)
                .delete(contracts::delete),
        )
        // 契约变更历史与回滚(阶段 C):历史列表(最新在前)+ 按 seq 回滚
        .route(
            "/api/characters/{id}/contract/history",
            get(contract_history::list),
        )
        .route(
            "/api/characters/{id}/contract/rollback",
            post(contract_history::rollback),
        )
        // 契约引擎 HTTP 出口(P7 方案 A):外部工具与 ST 前端调用同一引擎,
        // 与多步工具 apply_patch 共用 VariableApplyService(单库无分叉)
        .route("/api/variable/update", post(kaleido::update))
        .route("/api/variable/state", get(kaleido::get_state))
        .route("/api/variable/changelog", get(kaleido::changelog))
        // 提示词注入(简单模式 + 楼层系统 + 酒馆预设导入)
        .route(
            "/api/prompt-inject",
            get(prompt_inject::get_prompt_inject).put(prompt_inject::update_prompt_inject),
        )
        .route("/api/prompt-inject/import", post(prompt_inject::import))
        // ST 多预设库 CRUD + 一键切换 + 按需同步采样参数 + 完整 messages[] 装配预览
        .route("/api/presets", get(presets::list_presets))
        .route(
            "/api/presets/character-binding/{character_id}",
            put(presets::bind_character_preset),
        )
        .route("/api/presets/import", post(presets::import_preset))
        .route(
            "/api/presets/active-regex",
            get(presets::active_preset_regex_scripts),
        )
        .route(
            "/api/presets/preview",
            get(presets::preview_assembled_messages),
        )
        .route(
            "/api/presets/{id}",
            get(presets::get_preset)
                .put(presets::update_preset)
                .delete(presets::delete_preset),
        )
        .route("/api/presets/{id}/export", get(presets::export_preset))
        .route("/api/presets/{id}/activate", post(presets::activate_preset))
        .route(
            "/api/presets/{id}/apply-sampling",
            post(presets::apply_preset_sampling),
        )
        // 用户设定(USERPERSONA-1 / Phase 2 多面具人设库与按角色绑定)
        .route(
            "/api/user-persona",
            get(user_persona::get).put(user_persona::update),
        )
        .route(
            "/api/user-persona/binding",
            put(user_persona::update_binding),
        )
        .route("/api/user-persona/export", get(user_persona::export_st))
        .route("/api/user-persona/import", post(user_persona::import_st))
        // 路由体检与保缓存反指纹微扰配置
        .route(
            "/api/route-guard/config",
            get(route_guard::get_config).put(route_guard::update_config),
        )
        // 全局正则库(IMPHUB ⑥):跨角色的显示层正则,整体读写(导入/启停/删除都走 PUT)
        .route(
            "/api/regex-scripts",
            get(regex_scripts::get_regex_scripts).put(regex_scripts::update_regex_scripts),
        )
        .route(
            "/api/regex-scripts/export",
            get(regex_scripts::export_regex_scripts),
        )
        // 快速回复(Quick Replies):getqr 的渲染数据源 + 管理 CRUD + ST v2 原生导出
        .route(
            "/api/quick-replies",
            get(quick_replies::list).post(quick_replies::create),
        )
        .route("/api/quick-replies/export", get(quick_replies::export_st))
        // SillyTavern 一键扫描与迁入(本地目录/本地 ZIP 扫描迁入 + 分片流式上传/扫描/迁入；兼容旧单请求 ZIP 路由仍在 api/mod.rs 保留)
        .route("/api/st-migrate/detect", get(st_migrate::detect))
        .route("/api/st-migrate/scan", post(st_migrate::scan_local))
        .route("/api/st-migrate/import", post(st_migrate::import_local))
        .route("/api/st-migrate/upload/init", post(st_migrate::upload_init))
        .route(
            "/api/st-migrate/upload/{upload_id}/chunk",
            post(st_migrate::upload_chunk),
        )
        .route(
            "/api/st-migrate/upload/{upload_id}",
            axum::routing::delete(st_migrate::upload_cleanup),
        )
        .route(
            "/api/st-migrate/scan-uploaded",
            post(st_migrate::scan_uploaded),
        )
        .route(
            "/api/st-migrate/import-uploaded",
            post(st_migrate::import_uploaded),
        )
        .route(
            "/api/quick-replies/{id}",
            put(quick_replies::update).delete(quick_replies::delete),
        )
        // 全栈生图系统(A+B+C:5大引擎/双轨提词/社区标签/DNA/分流/画廊/Inpaint)
        .route(
            "/api/image-gen/config",
            get(image_gen::get_config).put(image_gen::update_config),
        )
        .route("/api/image-gen/probe", post(image_gen::probe))
        .route("/api/image-gen/test", post(image_gen::generate_direct))
        .route(
            "/api/image-gen/generate",
            post(image_gen::generate_for_message),
        )
        .route(
            "/api/image-gen/cancel/{job_id}",
            post(image_gen::cancel_job),
        )
        .route(
            "/api/image-gen/messages/{session_id}/{message_id}/slot",
            patch(image_gen::mutate_slot),
        )
        .route(
            "/api/image-gen/rewrite",
            post(image_gen::rewrite_and_regenerate),
        )
        .route("/api/image-gen/extract-dna", post(image_gen::extract_dna))
        .route(
            "/api/image-gen/default-styles",
            get(image_gen::default_styles),
        )
        .route("/api/image-gen/absorb-style", post(image_gen::absorb_style))
        .route("/api/image-gen/gallery", get(image_gen::gallery))
        .route(
            "/api/image-gen/export/{session_id}",
            get(image_gen::export_session_html),
        )
        .route(
            "/api/image-gen/comfy/analyze",
            post(image_gen::analyze_comfy),
        )
        .route(
            "/api/image-gen/nai/parse-vibe",
            post(image_gen::parse_nai_vibe),
        )
        .route(
            "/api/image-gen/nai/upload-reference",
            post(image_gen::upload_nai_reference),
        )
        .route("/api/image-gen/inpaint", post(image_gen::inpaint))
        // 结构化记忆表格（Phase 3.1）
        .route(
            "/api/memory-tables/config",
            get(memory_tables::get_config).put(memory_tables::update_config),
        )
        .route(
            "/api/memory-tables/session/{session_id}",
            get(memory_tables::get_session_snapshot).put(memory_tables::save_session_snapshot),
        )
        .route(
            "/api/memory-tables/session/{session_id}/extract",
            post(memory_tables::extract_session_snapshot),
        )
}
