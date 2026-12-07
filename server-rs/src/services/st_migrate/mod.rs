// SillyTavern 一键扫描与 7 类有序迁入服务(L2 骨干层 · services):
// - 100% 只读访问源目录或官方备份 ZIP(default-user-*.zip),绝不修改源目录,硬拦截绝不读取 secrets.json;
// - 自动跳过 backups/、thumbnails/、.git/、node_modules/;
// - 按依赖顺序迁入:角色卡 → 世界书(还原 charLore/globalSelect 绑定) → 聊天记录 .jsonl(按文件名/角色名两级归属)
//   → ST 预设(OpenAI Settings,过滤非 Chat Completion) → 全局正则 → 快速回复 QR → 人设面具 Persona(含角色锁)。
pub mod importer;
pub mod source;

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::services::character_service::CharacterService;
use crate::services::preset_library_service::PresetLibraryService;
use crate::services::quick_reply_service::QuickReplyService;
use crate::services::regex_service::RegexScriptService;
use crate::services::session_service::SessionService;
use crate::services::user_persona_service::UserPersonaService;
use crate::services::world_book_service::WorldBookService;

pub use importer::{execute_st_import, scan_st_source};
pub use source::{
    detect_local_st_installs, is_blocked_or_noise_path, open_local_st_source,
    open_zip_file_st_source, open_zip_st_source, StSource, MAX_ST_ZIP_ENTRY_BYTES,
    MAX_ST_ZIP_TOTAL_BYTES,
};

/// 自动探测到的本机 SillyTavern 安装条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedStInstall {
    pub root_path: String,
    pub data_root: String,
    pub users: Vec<String>,
    pub default_user: String,
    pub layout: String,
}

/// 扫描结果里的单类摘要
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanCategorySummary {
    pub count: usize,
    pub conflicts: usize,
    pub items: Vec<String>,
}

/// 只读扫描预览报告
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StScanReport {
    pub source_label: String,
    pub resolved_user_dir: String,
    pub users: Vec<String>,
    pub active_user: String,
    pub characters: ScanCategorySummary,
    pub chats: ScanCategorySummary,
    pub worldbooks: ScanCategorySummary,
    pub presets: ScanCategorySummary,
    pub regex_scripts: ScanCategorySummary,
    pub quick_replies: ScanCategorySummary,
    pub personas: ScanCategorySummary,
    pub unmatched_chats: Vec<String>,
    pub warnings: Vec<String>,
    pub skipped_secrets: bool,
    pub skipped_backups: usize,
}

/// 迁入选项（默认全部启用、同名冲突默认 skip）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StMigrateOptions {
    #[serde(default = "default_true")]
    pub characters: bool,
    #[serde(default = "default_true")]
    pub chats: bool,
    #[serde(default = "default_true")]
    pub worldbooks: bool,
    #[serde(default = "default_true")]
    pub presets: bool,
    #[serde(default = "default_true")]
    pub regex_scripts: bool,
    #[serde(default = "default_true")]
    pub quick_replies: bool,
    #[serde(default = "default_true")]
    pub personas: bool,
    /// 同名冲突策略: "skip"(默认防重复) 或 "copy"(新增副本)
    #[serde(default = "default_conflict")]
    pub conflict: String,
}

impl Default for StMigrateOptions {
    fn default() -> Self {
        Self {
            characters: true,
            chats: true,
            worldbooks: true,
            presets: true,
            regex_scripts: true,
            quick_replies: true,
            personas: true,
            conflict: "skip".into(),
        }
    }
}

fn default_true() -> bool {
    true
}
fn default_conflict() -> String {
    "skip".into()
}

/// 单类迁入执行回执
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MigrateCategoryReceipt {
    pub imported: usize,
    pub skipped: usize,
    pub failed: usize,
    pub details: Vec<String>,
}

/// 整批迁入执行回执
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StMigrateReport {
    pub ok: bool,
    pub characters: MigrateCategoryReceipt,
    pub worldbooks: MigrateCategoryReceipt,
    pub chats: MigrateCategoryReceipt,
    pub presets: MigrateCategoryReceipt,
    pub regex_scripts: MigrateCategoryReceipt,
    pub quick_replies: MigrateCategoryReceipt,
    pub personas: MigrateCategoryReceipt,
    pub warnings: Vec<String>,
}

/// 注入现有 L2 服务的轻量句柄集合(避免反向依赖 api::AppState)
pub struct StMigrateServices<'a> {
    pub characters: &'a Arc<CharacterService>,
    pub sessions: &'a Arc<SessionService>,
    pub world_books: &'a Arc<WorldBookService>,
    pub preset_library: &'a Arc<Mutex<PresetLibraryService>>,
    pub regex: &'a Arc<Mutex<RegexScriptService>>,
    pub quick_replies: &'a Arc<QuickReplyService>,
    pub user_persona: &'a Arc<Mutex<UserPersonaService>>,
}
