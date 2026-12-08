//! 原生 Kedai 整库数据探测、只读扫描与完整迁入服务（支持本机目录 / 备份 ZIP / 单个 kedai.db）。
//!
//! 设计要点：
//! 1. **100% 保留累计数据**：除角色卡/会话/消息/世界书/记忆/任务/技能/脚本外，完整迁移
//!    `global_usage`、`session_usage`、`task_usage`、`task_llm_calls`、`llm_requests` 等全部累计统计；
//! 2. **零版本漂移风险**：所有表拷贝均通过 `PRAGMA table_info` 动态取源库与目标库公共列交集，
//!    兼容任意历史版本 Kedai（0.3.x / 0.4.x）而不会因缺列/多列报错；
//! 3. **源库绝对只读 + 写前自动备份**：读取本地目录时先把 `kedai.db`（及同级 `-wal`/`-shm`）
//!    拷贝到临时暂存目录再打开，绝不锁死或修改原 Kedai；落库前先对当前 MoriTavern 库做 SQLite 快照备份。

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

mod import;
mod source;
#[cfg(test)]
mod tests;

pub use import::execute_kedai_import;
pub use source::{
    detect_local_kedai_installs, open_local_kedai_source, open_uploaded_kedai_source,
    scan_kedai_source,
};

/// 允许直接拷贝的 JSON / Markdown 配置文件（不含 settings.json，后者由 `include_settings` 单独控制）
const CONFIG_FILES: &[&str] = &[
    "prompt_floors.json",
    "author_notes.json",
    "user_persona.json",
    "regex_scripts.json",
    "audio.json",
    "agent_flows.json",
    "task_executors.json",
    "route_guard.json",
    "memory_tables.json",
    "tts.json",
    "branch_meta.json",
    "character_playtime.json",
    "group_chats.json",
    "image_gen.json",
    "sync.json",
    "AGENTS_RUNTIME.md",
    "AGENTS_RUNTIME.task.md",
];

/// 允许递归拷贝的配套媒体/扩展目录（绝不拷贝 backups / web-patches）
const ASSET_DIRS: &[&str] = &[
    "avatars",
    "images",
    "presets",
    "plugins",
    "extensions",
    "imports",
    "tts_cache",
    "gallery",
    "task_attachments",
];

/// 具稳定主键的实体/配置表（按外键依赖拓扑序）
const ENTITY_TABLES: &[&str] = &[
    "characters",
    "sessions",
    "world_books",
    "skills",
    "tasks",
    "task_subtasks",
    "agent_sessions",
    "agent_subtasks",
    "quick_replies",
    "user_scripts",
    "memory_entries",
    "memory_vec_meta",
    "session_vars",
    "session_assistant_vars",
    "scope_variables",
    "session_compactions",
    "kaleido_state",
    "undo_snapshots",
    "script_authorizations",
    "task_attachments",
    "task_context_packs",
    "task_scan_marks",
];

/// 带自增 ID 的明细/日志表（合并模式下按归属 session/task 智能去重，避免重复导入翻倍）
const SESSION_LOG_TABLES: &[&str] = &["messages", "llm_requests", "tool_calls"];
const TASK_LOG_TABLES: &[&str] = &[
    "task_messages",
    "task_llm_calls",
    "task_file_changes",
    "task_events",
    "task_trace",
];
const AUDIT_LOG_TABLES: &[&str] = &[
    "contract_changelog",
    "kaleido_changelog",
    "exec_audit",
    "cu_audit",
];

#[derive(Debug, Clone, Serialize)]
pub struct DetectedKedaiInstall {
    pub label: String,
    pub path: String,
    pub characters: i64,
    pub sessions: i64,
    pub messages: i64,
    pub global_total_tokens: i64,
    pub db_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct KedaiScanReport {
    pub source_label: String,
    pub source_kind: String,
    pub characters: i64,
    pub sessions: i64,
    pub messages: i64,
    pub world_books: i64,
    pub memory_entries: i64,
    pub skills: i64,
    pub tasks: i64,
    pub quick_replies: i64,
    pub user_scripts: i64,
    pub global_prompt_tokens: i64,
    pub global_completion_tokens: i64,
    pub global_total_tokens: i64,
    pub session_usage_rows: i64,
    pub session_usage_total_tokens: i64,
    pub task_usage_rows: i64,
    pub task_usage_total_tokens: i64,
    pub llm_requests_count: i64,
    pub has_settings_json: bool,
    pub config_files: Vec<String>,
    pub asset_file_count: usize,
    pub asset_total_bytes: u64,
    pub db_size_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KedaiImportOptions {
    /// "merge"（默认：智能合并并累加累计 Token） | "replace"（整库完全覆盖，原样克隆旧 Kedai）
    #[serde(default = "default_mode")]
    pub mode: String,
    /// 包含全部累计用量与调用日志（global_usage / session_usage / task_usage / llm_requests）
    #[serde(default = "default_true")]
    pub include_usage: bool,
    /// 包含配套配置（预设、面具、正则、群聊、记忆表、TTS、执行流程等）
    #[serde(default = "default_true")]
    pub include_configs: bool,
    /// 包含 settings.json（API 连接与模型配置；默认 false 防止误覆盖当前配置）
    #[serde(default)]
    pub include_settings: bool,
    /// 包含头像、图片、画廊、插件与预设目录文件
    #[serde(default = "default_true")]
    pub include_files: bool,
}

fn default_mode() -> String {
    "merge".to_string()
}
fn default_true() -> bool {
    true
}

impl Default for KedaiImportOptions {
    fn default() -> Self {
        Self {
            mode: "merge".to_string(),
            include_usage: true,
            include_configs: true,
            include_settings: false,
            include_files: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct KedaiImportReport {
    pub mode: String,
    pub backup_path: Option<String>,
    pub tables_imported: usize,
    pub rows_imported: usize,
    pub global_prompt_tokens_after: i64,
    pub global_completion_tokens_after: i64,
    pub global_total_tokens_after: i64,
    pub configs_copied: Vec<String>,
    pub files_copied: usize,
    pub restart_recommended: bool,
    pub warnings: Vec<String>,
}

/// 暂存解压/复制出来的只读源（Drop 时自动清理临时目录）
pub struct StagedKedaiSource {
    pub label: String,
    pub kind: String,
    pub db_path: PathBuf,
    /// 源 data 目录（包含 JSON 配置与 avatars/ 等）；单 .db 文件上传时为 None
    pub data_dir: Option<PathBuf>,
    /// 源数据根（若含 outputs/images）；单 .db 或裸 data 目录时为 None
    pub root_dir: Option<PathBuf>,
    temp_dir: Option<PathBuf>,
}

impl Drop for StagedKedaiSource {
    fn drop(&mut self) {
        if let Some(dir) = self.temp_dir.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

