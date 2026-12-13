// 角色卡 / 导入导出 / 插件 / 技能 / 资源代理 / 任务 / 音频 / 脚本 / slash / 宏路由
// (自 api/mod.rs build_router 迁入)
use crate::api::app_state::AppState;
use crate::api::{
    app_update, audio, aux_api, characters, computer_use, data_location, exec, extensions,
    group_chat, import_export, imports, kedai_migrate, macros, mcp, phone_sim, plugins, resource,
    screen, skills, slash_commands, sync, tasks, tts, user_scripts, workspace,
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
        // 命令执行审计与执行器状态(阶段 B/E)
        .route("/api/exec/tier", get(exec::tier))
        .route(
            "/api/exec/audit",
            get(exec::list_audit).delete(exec::clear_audit),
        )
        // 电脑操作治理(CU-1):急停开关 + 操作审计(当前消费方 = screenshot 读屏通道)
        .route("/api/computer-use/stop", post(computer_use::stop))
        .route("/api/computer-use/resume", post(computer_use::resume))
        .route("/api/computer-use/status", get(computer_use::status))
        .route(
            "/api/computer-use/audit",
            get(computer_use::list_audit).delete(computer_use::clear_audit),
        )
        // 截图 / 无障碍状态(移动端视觉能力包 A3):状态查询与系统设置页跳转
        .route("/api/screen/status", get(screen::status))
        .route("/api/screen/settings", post(screen::open_settings))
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
        // 原生 Kedai 整库探测、扫描与完整迁入（含全局/会话/任务累计用量与媒体/配置）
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
        // 开放生态：扩展与皮肤工坊（本地 .zip/.json + 免 Git 仓库链接 + 安全模式）
        .route("/api/extensions", get(extensions::list))
        .route(
            "/api/extensions/install-bytes",
            post(extensions::install_bytes),
        )
        .route("/api/extensions/install-url", post(extensions::install_url))
        .route(
            "/api/extensions/install-starter",
            post(extensions::install_starter),
        )
        .route("/api/extensions/safe-mode", put(extensions::set_safe_mode))
        .route("/api/extensions/{id}/toggle", post(extensions::toggle))
        .route(
            "/api/extensions/{id}/update",
            post(extensions::update_from_source),
        )
        .route("/api/extensions/{id}/entry", get(extensions::get_entry))
        .route("/api/extensions/{id}", delete(extensions::remove))
        // 插件(自定义工具)
        .route("/api/plugins/tools", get(plugins::list_tools))
        .route("/api/plugins/tools/reload", post(plugins::reload_tools))
        .route("/api/plugins/tools/upload", post(plugins::upload_tool))
        // 综合导入⑦ / 导出⑦ / 移动分组(IMPHUB 附件管理,2026-10-09)。
        // 与 `/api/plugins/tools/{name}` 并存不冲突:axum 静态段优先匹配
        .route("/api/plugins/tools/import", post(plugins::import_tools))
        .route("/api/plugins/tools/export", get(plugins::export_tools))
        .route("/api/plugins/tools/move", post(plugins::move_tool))
        .route(
            "/api/plugins/tools/{name}",
            axum::routing::delete(plugins::delete_tool),
        )
        // MCP 管理面(PLGM 3.1):状态查询 + 单台启停/重启
        // (restart/start 读当前扁平设置快照——改配置一键生效;手动动作不受该条 enabled 阻断)
        .route("/api/mcp/servers", get(mcp::list_servers))
        .route("/api/mcp/servers/{name}/restart", post(mcp::restart))
        .route("/api/mcp/servers/{name}/stop", post(mcp::stop))
        .route("/api/mcp/servers/{name}/start", post(mcp::start))
        // 技能库(提示词技能)
        .route("/api/skills", get(skills::list).post(skills::import_skills))
        .route(
            "/api/skills/{id}",
            put(skills::update).delete(skills::delete),
        )
        // 角色卡远程资源界面代理(https + SSRF 防护)
        .route("/api/resource/proxy", get(resource::proxy))
        // 任务模式(task 工作台):列表/新建/详情/执行/停止/删除/全局 token 累计
        .route("/api/tasks", get(tasks::list).post(tasks::create))
        // 静态段优先于 {id} 参数段:全部任务 usage 累计(须在 {id} 之前注册,语义更清晰)
        .route("/api/tasks/usage-total", get(tasks::usage_total))
        // 任务事件 SSE 流(WP4):同为静态段,axum 静态段优先于 {id},不会被通配吃掉
        .route("/api/tasks/events", get(tasks::events))
        // 任务草稿手动回收(PRODCAP-5):同为静态段(先于 {id} 注册,同 usage-total/events)
        .route("/api/tasks/scratch/cleanup", post(tasks::scratch_cleanup))
        .route("/api/tasks/{id}", get(tasks::get).delete(tasks::delete))
        .route("/api/tasks/{id}/run", post(tasks::run))
        .route("/api/tasks/{id}/stop", post(tasks::stop))
        // 计划批准(plan 模式;批次 4.3a):planned 态批准,可携修改后计划,solo 续跑
        .route("/api/tasks/{id}/approve", post(tasks::approve))
        // 终态追加指令(批次 R2a):done/partial/error/ended 可追加,solo 续跑续写成果
        .route("/api/tasks/{id}/followup", post(tasks::followup))
        // 批准环节规划对话(批次 R2b):planned 态按反馈修订计划,保持 planned 待重新批准
        .route("/api/tasks/{id}/plan-chat", post(tasks::plan_chat))
        // 改绑编排(A 批 B3):custom 模式且非进行中,全量替换 flow_id/flow_ids 并重冻结快照
        .route("/api/tasks/{id}/bind", post(tasks::bind))
        // 任务 LLM 调用追踪(批次 3「调用情况」面板全量补拉)
        .route("/api/tasks/{id}/calls", get(tasks::list_calls))
        // 任务事件补拉(PRODCAP-1):`after`/`limit` + `truncated` 标记,与 SSE 帧同形;
        // SSE 端点的 `?task_id=&after=` 回放见 tasks::events
        .route("/api/tasks/{id}/events", get(tasks::list_events))
        // 任务执行轨迹(TMSHOW-1):思考 / 工具入出参 / 节点产出的结构化读取
        // (`after`/`limit` + `truncated`,与事件补拉同形)
        .route("/api/tasks/{id}/trace", get(tasks::list_trace))
        // 任务待确认工具调用快照(2026-11-06 三档授权):断线/刷新后的权威恢复源。
        // 待授权事件是瞬态的(不落库),重放旧请求会让用户对已超时的调用点头,
        // 故补拉走这个内存快照端点。决议仍走 /api/agent/tool-permissions/resolve。
        .route(
            "/api/tasks/{id}/tool-authorizations",
            get(tasks::list_tool_authorizations),
        )
        // 任务文件变更台账(2026-09-30 批次 4,PRODCAP-4「交付可审计」):
        // 清单 / 单文件 diff / 单文件回滚。回滚是 POST(有副作用),diff 与清单只读。
        .route("/api/tasks/{id}/changes", get(tasks::file_changes))
        .route("/api/tasks/{id}/changes/diff", get(tasks::file_change_diff))
        .route(
            "/api/tasks/{id}/changes/rollback",
            post(tasks::file_change_rollback),
        )
        // 整任务回滚 + patch 导出(CODE-2):回滚有副作用走 POST;
        // patch 是只读文本导出(GET,text/plain)。
        .route(
            "/api/tasks/{id}/changes/rollback-all",
            post(tasks::file_change_rollback_all),
        )
        .route(
            "/api/tasks/{id}/changes/patch",
            get(tasks::file_changes_patch),
        )
        // 任务草稿产物(PRODCAP-5):清单 / 单文件下载(只读;回收走上面的静态段
        // `scratch/cleanup`)。路径闸门与 fs_* 工具族同一把(见 tasks::task_artifact_download)
        .route("/api/tasks/{id}/artifacts", get(tasks::task_artifacts))
        .route(
            "/api/tasks/{id}/artifacts/download",
            get(tasks::task_artifact_download),
        )
        // 任务附件(ATTACH-1,2026-11-03):用户随任务提供的任意文件。
        // 上传走 multipart(复用 characters 的解析器,支持多文件);清单只读;删除幂等。
        // 落点在任务 fs 作用域内(`<workspace>/.kedai/attachments/` 或 scratch 子目录),
        // 故模型可直接用 fs_read / view_image 按 rel_path 读取。
        .route(
            "/api/tasks/{id}/attachments",
            get(tasks::attachment_list).post(tasks::attachment_upload),
        )
        .route(
            "/api/tasks/{id}/attachments/{att_id}",
            delete(tasks::attachment_delete),
        )
        // 工作区画像(CODE-4,2026-09-30):创建表单在任务存在之前就要显示「这是什么项目」,
        // 故探测必须有独立只读端点(与任务详情顶层的 workspace_profile 同一把尺)
        .route("/api/workspace/profile", get(workspace::profile))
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
