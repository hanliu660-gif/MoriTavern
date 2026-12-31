pub mod agent_session_service;
// 应用内手动触发的下载校验与双端覆盖升级服务
pub mod app_update_service;
// 轻量化前端热补丁（Web Patch）校验、激活与回滚服务
pub mod audio_service;
pub mod aux_api_service;
pub mod background_llm;
pub mod web_patch_service;
pub use mori_media::branch_meta_service;
pub mod cache_diagnostics;
pub mod cache_guard;
// characters.data_raw 读改写单一入口(防丢更新):世界书/脚本/契约三处共用
pub(crate) mod character_data;
pub mod character_extract;
pub mod character_service;
pub mod character_stats_service;
pub mod compaction_prefs;
pub mod connection_fallback_service;
// 数据位置(盘符选择,2026-11):状态汇总/目录创建/旧数据迁移/指针写入
pub mod data_location_service;
// 向量化服务(Phase 3):OpenAI 兼容 /embeddings 客户端 + 余弦/归一化工具
pub mod embedding_service;
pub mod group_chat_service;
// 图像通道落盘/校验/data URL 组装(2026-10-02 视觉能力包 D2；已拆至独立 crate mori-media)
pub use mori_media::image_service;
// 全栈生图服务(A+B+C:5大后端/双轨提词/社区标签/DNA/分流/画廊/Inpaint)
pub mod image_gen;
// 原生 Kedai 整库探测、只读扫描与完整迁入（含全部累计 Token 用量、配置与媒体目录）
pub mod kaleido_state_service;
pub mod kedai_migrate_service;
// Android Keystore 桥接(JNI)与共享 JNI 桥基础设施(已拆至独立 crate mori-secrets)
#[cfg(target_os = "android")]
pub use mori_secrets::jni_bridge;
#[cfg(target_os = "android")]
pub use mori_secrets::keystore_android;
pub mod memory_service;
// Android 原生能力桥接(外链/分享/前台服务保活),仅 android 目标编译
#[cfg(target_os = "android")]
pub mod native_bridge_android;
pub mod phone_sim_service;
pub mod pov;
pub mod preset_library_service;
pub mod prompt_inject_service;
pub mod prompt_kit;
pub mod quick_reply_service;
// 全局正则库(IMPHUB ⑥；已拆至独立 crate mori-media)
pub use mori_media::regex_service;
pub mod memory_table_service;
pub mod route_guard_service;
// 多端增量同步引擎(LAN/WebDAV/E2EE Cloud；已拆至独立 crate mori-sync)
pub use mori_sync::sync_service;
// 平台凭据加密存储(DPAPI/Keystore；已拆至独立 crate mori-secrets)
pub use mori_secrets::secret_store;
pub mod session_fork;
pub mod session_mvu;
pub mod session_service;
pub mod settings_service;
// SillyTavern 一键扫描与迁入(只读扫描本地目录/官方备份 ZIP + 7 类有序落库)
pub mod st_migrate;
pub mod token_service;
pub use mori_media::tts_service;
// 角色卡脚本授权台账(2026-09-14):后端脚本执行门(fail-closed),补 known-limitations L12
pub mod script_authorization_service;
// 回退快照(批次 6.1「undo」):写工具执行前逆操作负载落 undo_snapshots 表
pub mod undo_service;
pub mod user_persona_service;
pub mod user_script_service;
pub mod variable_apply;
pub mod world_book_service;

/// DB 列表查询失败兜底(2026-08 裸 unwrap 审计):记 warn 并回退空列表。
/// 列表函数本就按 filter_map 丢弃坏行的 best-effort 语义工作,prepare/参数绑定失败
/// (schema 级异常)同样不回传 panic——阻塞线程 panic 会经 JoinError 放大为 500。
pub(crate) fn log_query_failure<T>(op: &str, e: rusqlite::Error) -> Vec<T> {
    tracing::warn!(op = op, error = e.to_string(), "DB 列表查询失败,回退空列表");
    Vec::new()
}

/// 取只读连接失败(连接池耗尽等)时的兜底:记 warn 并回退空列表。
/// 与 `log_query_failure` 同属「best-effort 列表语义」——此类函数本就丢弃坏行、
/// 对 schema 级异常回退空集;阻塞线程 panic 会经 JoinError 放大为 500,故不 panic。
pub(crate) fn log_read_pool_failure<T>(op: &str, e: String) -> Vec<T> {
    tracing::warn!(op = op, error = e, "获取只读连接失败,回退空列表");
    Vec::new()
}
