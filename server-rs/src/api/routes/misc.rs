// (自 api/mod.rs build_router 迁入)
use crate::api::app_state::AppState;
use crate::api::{
    app_update, audio, aux_api, characters, data_location, group_chat, import_export, imports,
    kedai_migrate, macros, phone_sim, resource, slash_commands, sync, tts, user_scripts,
};
use axum::routing::{delete, get, post, put};
use axum::Router;
use std::sync::Arc;

pub(crate) fn misc_routes() -> Router<Arc<AppState>> {
    Router::new()
        // 应用内手动更新：状态查询 / 流式下载校验 / 双端覆盖应用 / 重置 + 轻量化前端热补丁
        .route("/api/app-update/status", get(app_update::status))
        .route("/api/app-update/start", post(app_update::start))
        .route("/api/app-update/apply", post(app_update::apply))
        .route("/api/app-update/reset", post(app_update::reset))
        .route(
            "/api/app-update/web-patch/status",
            get(app_update::web_patch_status),
        )
        .route(
            "/api/app-update/web-patch/apply",
            post(app_update::web_patch_apply),
        )
        .route(
            "/api/app-update/web-patch/rollback",
            post(app_update::web_patch_rollback),
        )
        // 数据位置(盘符选择):状态查询 + 选择/迁移(2026-11)
        .route(
            "/api/data-location",
            get(data_location::get).put(data_location::put),
        )
        // 多端增量同步(Phase 2.2: 零知识自建云账号 E2EE + 局域网直连配对 + 自动发现 + 标准/加密 WebDAV)
        .route(
            "/api/sync/config",
            get(sync::get_config).put(sync::update_config),
        )
        .route("/api/sync/cloud/info", get(sync::cloud_info))
        .route("/api/sync/cloud/register", post(sync::cloud_register))
        .route("/api/sync/cloud/login", post(sync::cloud_login))
        .route("/api/sync/cloud/recover", post(sync::cloud_recover))
        .route("/api/sync/cloud/logout", post(sync::cloud_logout))
        .route("/api/sync/cloud/meta", get(sync::cloud_meta))
        .route("/api/sync/cloud/run", post(sync::cloud_run))
        .route("/api/sync/cloud/media", delete(sync::cloud_clear_media))
        .route("/api/sync/webdav/test", post(sync::test_webdav))
        .route("/api/sync/webdav/run", post(sync::run_webdav))
        .route("/api/sync/lan/start", post(sync::start_lan_host))
        .route("/api/sync/lan/stop", post(sync::stop_lan_host))
        .route("/api/sync/lan/discover", get(sync::discover_lan))
        .route("/api/sync/lan/sync", post(sync::run_lan_sync))
        // 电脑操作治理(CU-1):急停开关 + 操作审计(当前消费方 = screenshot 读屏通道)
        // 角色卡
        .route("/api/characters", get(characters::list))
        .route("/api/characters/bookshelf", get(characters::bookshelf))
        .route("/api/characters/upload", post(characters::upload))
        .route(
            "/api/characters/{id}",
            get(characters::get)
                .put(characters::update)
                .delete(characters::delete),
        )
        .route("/api/characters/{id}/export", get(characters::export_png))
        .route("/api/characters/{id}/overview", get(characters::overview))
        .route(
            "/api/characters/{id}/playtime",
            post(characters::record_playtime),
        )
        .route(
            "/api/characters/{id}/duplicate",
            post(characters::duplicate),
        )
        .route(
            "/api/characters/{id}/extract-candidates",
            get(characters::extract_candidates),
        )
        .route(
            "/api/characters/{id}/extract-single",
            post(characters::extract_single),
        )
        // 导入导出
        .route("/api/export/chat", get(import_export::export_chat))
        .route(
            "/api/export/chat/clean",
            get(import_export::export_chat_clean),
        )
        .route("/api/import/chat", post(import_export::import_chat))
        .route(
            "/api/export/chat/jsonl",
            get(import_export::export_chat_jsonl),
        )
        .route(
            "/api/import/chat/jsonl",
            post(import_export::import_chat_jsonl),
        )
        .route("/api/kedai-migrate/detect", get(kedai_migrate::detect))
        .route("/api/kedai-migrate/scan", post(kedai_migrate::scan_local))
        .route(
            "/api/kedai-migrate/import",
            post(kedai_migrate::import_local),
        )
        // 综合导出(IMPHUB bundle v1):一次取回当前模式可用的全部段(下载件 = 综合导入的输入)
        .route("/api/export/bundle", get(import_export::export_bundle))
        .route(
            "/api/export/rescue-bundle",
            get(import_export::export_rescue_bundle),
        )
        // Android 端统一文本/二进制原生落盘通道（写入 Download/MoriTavern 或系统分享）
        .route(
            "/api/export/native-save",
            post(import_export::export_native_save),
        )
        // 综合导入原始文件归档(<root>/imports/;前端解析成功后回调,留档不参与解析)
        .route("/api/imports/archive", post(imports::archive))
        // 角色卡远程资源界面代理(https + SSRF 防护)
        .route("/api/resource/proxy", get(resource::proxy))
        // 音频播放器(bgm/ambient 双通道):读取 / 设置 / 播放列表
        .route("/api/audio", get(audio::get))
        .route("/api/audio/settings", put(audio::update_settings))
        .route("/api/audio/playlist", put(audio::update_playlist))
        // 多角色 TTS 语音朗读（Phase 3.2）
        .route(
            "/api/tts/config",
            get(tts::get_config).put(tts::update_config),
        )
        .route("/api/tts/synthesize", post(tts::synthesize))
        .route("/api/tts/cache/{filename}", get(tts::get_cached_audio))
        .route("/api/tts/cache", delete(tts::clear_cache))
        // 多角色群聊（Phase 4.1）
        .route(
            "/api/group-chat",
            get(group_chat::list_groups).post(group_chat::create_group),
        )
        .route(
            "/api/group-chat/{session_id}",
            get(group_chat::get_group)
                .put(group_chat::update_group)
                .delete(group_chat::delete_group),
        )
        .route(
            "/api/group-chat/{session_id}/next",
            post(group_chat::set_next_speaker),
        )
        // 全局默认副 API（记忆表 / 会话压缩 / 小手机 / 生图提词共用）与备用镜像地址容灾
        .route(
            "/api/settings/aux-api",
            get(aux_api::get_config).put(aux_api::put_config),
        )
        .route(
            "/api/settings/connection-fallbacks",
            get(aux_api::get_fallbacks).put(aux_api::put_fallbacks),
        )
        // 剧情联动小手机（Phase 4.2：朋友圈 / 角色日记 / 小剧场）
        .route(
            "/api/phone-sim/config",
            get(phone_sim::get_config).put(phone_sim::update_config),
        )
        .route(
            "/api/phone-sim/session/{session_id}",
            get(phone_sim::get_session_phone),
        )
        .route(
            "/api/phone-sim/session/{session_id}/moment",
            post(phone_sim::generate_moment),
        )
        .route(
            "/api/phone-sim/session/{session_id}/moment/{moment_id}/like",
            post(phone_sim::toggle_like_moment),
        )
        .route(
            "/api/phone-sim/session/{session_id}/moment/{moment_id}/comment",
            post(phone_sim::comment_moment),
        )
        .route(
            "/api/phone-sim/session/{session_id}/diary",
            post(phone_sim::generate_diary),
        )
        .route(
            "/api/phone-sim/session/{session_id}/theater",
            post(phone_sim::generate_theater),
        )
        .route(
            "/api/phone-sim/session/{session_id}/item/{kind}/{item_id}",
            delete(phone_sim::delete_item),
        )
        // 用户脚本(ScriptTree,阶段三):global / character 两级脚本树全量读写
        .route(
            "/api/scripts/tree",
            get(user_scripts::get_tree).put(user_scripts::save_tree),
        )
        // 角色卡脚本授权台账(2026-09-14,known-limitations L12 后端授权门)
        // GET 查询授权态(含后端实时计算的 current_hash)/ PUT 授权 / DELETE 撤销
        .route(
            "/api/script-authorizations",
            get(user_scripts::get_authorization)
                .put(user_scripts::grant_authorization)
                .delete(user_scripts::revoke_authorization),
        )
        // slash 命令清单(阶段四 4a):前端输入框联想
        .route("/api/slash/commands", get(slash_commands::list_commands))
        // 宏调试(阶段六 6b):纯扁平 vars 展开,供前端「宏调试」面板验证模板结果
        .route("/api/macros/expand", post(macros::expand))
}
