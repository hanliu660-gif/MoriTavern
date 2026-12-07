//! 原生 Kedai 整库数据探测、只读扫描与完整迁入服务（支持本机目录 / 备份 ZIP / 单个 kedai.db）。
//!
//! 设计要点：
//! 1. **100% 保留累计数据**：除角色卡/会话/消息/世界书/记忆/任务/技能/脚本外，完整迁移
//!    `global_usage`、`session_usage`、`task_usage`、`task_llm_calls`、`llm_requests` 等全部累计统计；
//! 2. **零版本漂移风险**：所有表拷贝均通过 `PRAGMA table_info` 动态取源库与目标库公共列交集，
//!    兼容任意历史版本 Kedai（0.3.x / 0.4.x）而不会因缺列/多列报错；
//! 3. **源库绝对只读 + 写前自动备份**：读取本地目录时先把 `kedai.db`（及同级 `-wal`/`-shm`）
//!    拷贝到临时暂存目录再打开，绝不锁死或修改原 Kedai；落库前先对当前 MoriTavern 库做 SQLite 快照备份。

use crate::config::AppConfig;
use crate::migration::snapshot_database;
use crate::models::db::Db;
use crate::parsing::card_containers::read_zip_entries_filtered;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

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

fn make_temp_stage_dir(prefix: &str, fallback_parent: Option<&Path>) -> Result<PathBuf, String> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let leaf = format!("mori-kedai-{prefix}-{}-{ts}", std::process::id());
    let primary = std::env::temp_dir().join(&leaf);
    match fs::create_dir_all(&primary) {
        Ok(()) => Ok(primary),
        Err(first_err) => {
            if let Some(parent) = fallback_parent {
                let fallback = parent.join(".tmp-kedai-migrate").join(&leaf);
                fs::create_dir_all(&fallback)
                    .map_err(|e| format!("创建临时暂存目录失败: {e}（主路径亦失败: {first_err}）"))?;
                return Ok(fallback);
            }
            Err(format!("创建临时暂存目录失败: {first_err}"))
        }
    }
}

fn same_canonical_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

/// 探测本机原生 Kedai 安装目录（跳过当前 MoriTavern 自身的数据目录）
pub fn detect_local_kedai_installs(current_data_dir: &Path) -> Vec<DetectedKedaiInstall> {
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();

    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            let kedai_app = PathBuf::from(&appdata).join("com.kedai.app");
            // 1) 原生 Kedai 的自定义数据根指针（如 D:\Kedai-Data）
            let pointer_file = kedai_app.join("data-location.json");
            if let Ok(raw) = fs::read_to_string(&pointer_file) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(root) = v.get("root").and_then(|r| r.as_str()) {
                        let data = PathBuf::from(root).join("data");
                        if data.join("kedai.db").is_file() {
                            candidates.push(("原生 Kedai 数据根（自定义盘符）".into(), data));
                        }
                    }
                }
            }
            // 2) 原生 Kedai 默认 AppData 目录
            let default_data = kedai_app.join("data");
            if default_data.join("kedai.db").is_file() {
                candidates.push(("原生 Kedai 默认数据目录（AppData）".into(), default_data));
            }
        }
        // 3) 常见盘符下的 Kedai-Data\data
        for letter in crate::data_location::available_drives() {
            let data = PathBuf::from(format!("{letter}:\\Kedai-Data\\data"));
            if data.join("kedai.db").is_file() {
                candidates.push((format!("本机 {letter}:\\Kedai-Data"), data));
            }
        }
    }

    #[cfg(target_os = "android")]
    {
        for (label, rel) in [
            ("原生 Kedai 公共目录（Download/Kedai-Data）", "/storage/emulated/0/Download/Kedai-Data/data"),
            ("原生 Kedai 公共目录（Download/Kedai-Data）", "/storage/emulated/0/Download/Kedai-Data"),
            ("原生 Kedai 文档目录（Documents/Kedai-Data）", "/storage/emulated/0/Documents/Kedai-Data/data"),
            ("原生 Kedai 根目录（Kedai-Data）", "/storage/emulated/0/Kedai-Data/data"),
        ] {
            let p = PathBuf::from(rel);
            if p.join("kedai.db").is_file() {
                candidates.push((label.into(), p));
            }
        }
    }

    // 去重并过滤当前 MoriTavern 自身目录
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    for (label, data_dir) in candidates {
        if same_canonical_dir(&data_dir, current_data_dir) {
            continue;
        }
        if seen.iter().any(|p| same_canonical_dir(p, &data_dir)) {
            continue;
        }
        seen.push(data_dir.clone());
        if let Ok(staged) = open_local_kedai_source(&data_dir.to_string_lossy(), current_data_dir) {
            if let Ok(scan) = scan_kedai_source(&staged) {
                out.push(DetectedKedaiInstall {
                    label,
                    path: data_dir.to_string_lossy().to_string(),
                    characters: scan.characters,
                    sessions: scan.sessions,
                    messages: scan.messages,
                    global_total_tokens: scan.global_total_tokens,
                    db_size_bytes: scan.db_size_bytes,
                });
            }
        }
    }
    out
}

/// 打开本机原生 Kedai 目录（支持直接指 `data/` 或其上级 `Kedai-Data/` 根目录）
pub fn open_local_kedai_source(
    raw_path: &str,
    current_data_dir: &Path,
) -> Result<StagedKedaiSource, String> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("请填写原生 Kedai 数据目录路径".into());
    }
    let input = PathBuf::from(trimmed);
    if !input.exists() {
        return Err(format!("路径不存在：{trimmed}"));
    }

    // 允许直接传 kedai.db 文件路径、data/ 目录或上级根目录
    let (data_dir, root_dir) = if input.is_file() {
        let parent = input
            .parent()
            .ok_or_else(|| "无法解析文件所在目录".to_string())?
            .to_path_buf();
        let root = parent
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| n.eq_ignore_ascii_case("data"))
            .and_then(|_| parent.parent().map(|p| p.to_path_buf()));
        (parent, root)
    } else if input.join("kedai.db").is_file() {
        let root = input
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| n.eq_ignore_ascii_case("data"))
            .and_then(|_| input.parent().map(|p| p.to_path_buf()));
        (input.clone(), root)
    } else if input.join("data").join("kedai.db").is_file() {
        (input.join("data"), Some(input.clone()))
    } else {
        return Err(format!(
            "在「{}」及其 data/ 子目录中未找到 kedai.db",
            input.display()
        ));
    };

    if same_canonical_dir(&data_dir, current_data_dir) {
        return Err("所选目录就是当前 MoriTavern 正在使用的数据目录，无需重复导入".into());
    }

    let src_db = data_dir.join("kedai.db");
    let stage = make_temp_stage_dir("local", Some(current_data_dir))?;
    let staged_db = stage.join("kedai.db");
    fs::copy(&src_db, &staged_db).map_err(|e| format!("读取源 kedai.db 失败: {e}"))?;
    // 同步拷贝同级 WAL / SHM，保证捕获未 checkpoint 的最新累计数据与消息
    for suffix in ["-wal", "-shm"] {
        let side = data_dir.join(format!("kedai.db{suffix}"));
        if side.is_file() {
            let _ = fs::copy(&side, stage.join(format!("kedai.db{suffix}")));
        }
    }
    // 验证确实是合法 SQLite 库
    verify_sqlite_file(&staged_db)?;

    Ok(StagedKedaiSource {
        label: data_dir.to_string_lossy().to_string(),
        kind: "local_dir".into(),
        db_path: staged_db,
        data_dir: Some(data_dir),
        root_dir,
        temp_dir: Some(stage),
    })
}

/// 打开上传的原生 Kedai 备份（支持 `.zip` 整包 或 单个 `kedai.db` 文件）
pub fn open_uploaded_kedai_source(
    bytes: &[u8],
    file_name: &str,
) -> Result<StagedKedaiSource, String> {
    if bytes.len() < 16 {
        return Err("上传的文件内容为空或格式不完整".into());
    }

    // 分支 1：直接上传 SQLite kedai.db 文件（魔数 "SQLite format 3\0"）
    if bytes.starts_with(b"SQLite format 3\0") {
        let stage = make_temp_stage_dir("db", None)?;
        let db_path = stage.join("kedai.db");
        fs::write(&db_path, bytes).map_err(|e| format!("写入暂存数据库失败: {e}"))?;
        verify_sqlite_file(&db_path)?;
        return Ok(StagedKedaiSource {
            label: file_name.to_string(),
            kind: "db_file".into(),
            db_path,
            data_dir: None,
            root_dir: None,
            temp_dir: Some(stage),
        });
    }

    // 分支 2：上传 Kedai 数据目录打包的 .zip（魔数 PK\x03\x04）
    if !bytes.starts_with(&[0x50, 0x4b, 0x03, 0x04]) {
        return Err("仅支持上传原生 Kedai 的 kedai.db 文件或数据目录 .zip 压缩包".into());
    }

    const MAX_ENTRY_BYTES: usize = 256 * 1024 * 1024;
    const MAX_TOTAL_BYTES: usize = 1024 * 1024 * 1024;
    let entries = read_zip_entries_filtered(bytes, MAX_ENTRY_BYTES, MAX_TOTAL_BYTES, |name| {
        let norm = name.replace('\\', "/").to_lowercase();
        let trimmed = norm.trim_start_matches('/');
        if trimmed.is_empty() || trimmed.ends_with('/') {
            return false;
        }
        if trimmed.contains("..") {
            return false;
        }
        if trimmed.contains("/backups/")
            || trimmed.starts_with("backups/")
            || trimmed.contains("/web-patches/")
            || trimmed.starts_with("web-patches/")
        {
            return false;
        }
        true
    })
    .map_err(|e| format!("解析 ZIP 压缩包失败: {e}"))?;

    let stage = make_temp_stage_dir("zip", None)?;
    let mut found_db_rel: Option<PathBuf> = None;
    for (raw_name, content) in entries {
        let norm = raw_name.replace('\\', "/");
        let clean = norm.trim_start_matches('/');
        let rel = PathBuf::from(clean);
        if rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_)))
        {
            continue;
        }
        let dest = stage.join(&rel);
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&dest, &content).map_err(|e| format!("写出暂存文件失败: {e}"))?;

        if rel
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("kedai.db"))
            .unwrap_or(false)
        {
            let replace = match &found_db_rel {
                None => true,
                Some(prev) => rel.components().count() < prev.components().count(),
            };
            if replace {
                found_db_rel = Some(rel);
            }
        }
    }

    let db_rel = found_db_rel.ok_or_else(|| {
        "ZIP 压缩包中未找到 kedai.db（若为 SillyTavern / TT 备份请切换到「一键迁入 ST / TT」页签）"
            .to_string()
    })?;
    let db_path = stage.join(&db_rel);
    verify_sqlite_file(&db_path)?;

    let data_dir = db_path.parent().map(|p| p.to_path_buf());
    let root_dir = data_dir
        .as_ref()
        .and_then(|d| {
            d.file_name()
                .and_then(|n| n.to_str())
                .filter(|n| n.eq_ignore_ascii_case("data"))
                .and_then(|_| d.parent().map(|p| p.to_path_buf()))
        });

    Ok(StagedKedaiSource {
        label: file_name.to_string(),
        kind: "zip".into(),
        db_path,
        data_dir,
        root_dir,
        temp_dir: Some(stage),
    })
}

fn verify_sqlite_file(path: &Path) -> Result<(), String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("无法打开源 SQLite 数据库: {e}"))?;
    let has_core_table: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('characters', 'sessions', 'messages', 'global_usage')",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("校验源数据库表结构失败: {e}"))?;
    if has_core_table == 0 {
        return Err("所选 SQLite 文件不是有效的 Kedai 数据库（缺少核心业务表）".into());
    }
    Ok(())
}

fn table_exists(conn: &Connection, schema: &str, table: &str) -> bool {
    let sql = format!(
        "SELECT 1 FROM {schema}.sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1"
    );
    conn.query_row(&sql, [table], |_| Ok(())).is_ok()
}

fn count_table(conn: &Connection, table: &str) -> i64 {
    if !table_exists(conn, "main", table) {
        return 0;
    }
    let sql = format!("SELECT COUNT(*) FROM \"{table}\"");
    conn.query_row(&sql, [], |row| row.get(0)).unwrap_or(0)
}

fn sum_column(conn: &Connection, table: &str, col: &str) -> i64 {
    if !table_exists(conn, "main", table) {
        return 0;
    }
    let sql = format!("SELECT COALESCE(SUM(\"{col}\"), 0) FROM \"{table}\"");
    conn.query_row(&sql, [], |row| row.get(0)).unwrap_or(0)
}

fn collect_asset_stats(data_dir: Option<&Path>, root_dir: Option<&Path>) -> (bool, Vec<String>, usize, u64) {
    let mut has_settings = false;
    let mut configs = Vec::new();
    let mut file_count = 0usize;
    let mut total_bytes = 0u64;

    if let Some(dir) = data_dir {
        if dir.join("settings.json").is_file() {
            has_settings = true;
        }
        for name in CONFIG_FILES {
            if dir.join(name).is_file() {
                configs.push((*name).to_string());
            }
        }
        for sub in ASSET_DIRS {
            let p = dir.join(sub);
            if p.is_dir() {
                walk_dir_stats(&p, &mut file_count, &mut total_bytes);
            }
        }
    }
    if let Some(root) = root_dir {
        let out_imgs = root.join("outputs").join("images");
        if out_imgs.is_dir() {
            walk_dir_stats(&out_imgs, &mut file_count, &mut total_bytes);
        }
    }

    (has_settings, configs, file_count, total_bytes)
}

fn walk_dir_stats(dir: &Path, count: &mut usize, bytes: &mut u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_dir_stats(&p, count, bytes);
        } else if let Ok(meta) = entry.metadata() {
            *count += 1;
            *bytes += meta.len();
        }
    }
}

/// 只读扫描原生 Kedai 数据源，返回完整业务表 + 累计 Token + 配套文件清单
pub fn scan_kedai_source(source: &StagedKedaiSource) -> Result<KedaiScanReport, String> {
    let conn = Connection::open_with_flags(&source.db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("打开源库只读连接失败: {e}"))?;

    let (gp, gc, gt) = if table_exists(&conn, "main", "global_usage") {
        conn.query_row(
            "SELECT COALESCE(total_prompt, 0), COALESCE(total_completion, 0), COALESCE(total_tokens, 0) FROM global_usage WHERE id = 1",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
        )
        .unwrap_or((0, 0, 0))
    } else {
        (0, 0, 0)
    };

    let (has_settings, config_files, asset_file_count, asset_total_bytes) =
        collect_asset_stats(source.data_dir.as_deref(), source.root_dir.as_deref());
    let db_size_bytes = fs::metadata(&source.db_path).map(|m| m.len()).unwrap_or(0);

    Ok(KedaiScanReport {
        source_label: source.label.clone(),
        source_kind: source.kind.clone(),
        characters: count_table(&conn, "characters"),
        sessions: count_table(&conn, "sessions"),
        messages: count_table(&conn, "messages"),
        world_books: count_table(&conn, "world_books"),
        memory_entries: count_table(&conn, "memory_entries"),
        skills: count_table(&conn, "skills"),
        tasks: count_table(&conn, "tasks"),
        quick_replies: count_table(&conn, "quick_replies"),
        user_scripts: count_table(&conn, "user_scripts"),
        global_prompt_tokens: gp,
        global_completion_tokens: gc,
        global_total_tokens: gt,
        session_usage_rows: count_table(&conn, "session_usage"),
        session_usage_total_tokens: sum_column(&conn, "session_usage", "total_tokens"),
        task_usage_rows: count_table(&conn, "task_usage"),
        task_usage_total_tokens: sum_column(&conn, "task_usage", "total_tokens"),
        llm_requests_count: count_table(&conn, "llm_requests"),
        has_settings_json: has_settings,
        config_files,
        asset_file_count,
        asset_total_bytes,
        db_size_bytes,
    })
}

fn table_columns(conn: &Connection, schema: &str, table: &str) -> Vec<String> {
    let sql = format!("PRAGMA {schema}.table_info(\"{table}\")");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) else {
        return Vec::new();
    };
    rows.flatten().collect()
}

fn common_columns(conn: &Connection, table: &str) -> Vec<String> {
    if !table_exists(conn, "main", table) || !table_exists(conn, "src", table) {
        return Vec::new();
    }
    let main_cols = table_columns(conn, "main", table);
    let src_set: HashSet<String> = table_columns(conn, "src", table).into_iter().collect();
    main_cols
        .into_iter()
        .filter(|c| src_set.contains(c))
        .collect()
}

fn quote_cols(cols: &[String]) -> String {
    cols.iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

fn query_string_set(conn: &Connection, sql: &str) -> HashSet<String> {
    let Ok(mut stmt) = conn.prepare(sql) else {
        return HashSet::new();
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
        return HashSet::new();
    };
    rows.flatten().collect()
}

fn copy_dir_recursive(src: &Path, dst: &Path, overwrite: bool, copied: &mut usize) -> Result<(), String> {
    if !src.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dst).map_err(|e| format!("创建目录 {} 失败: {e}", dst.display()))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取目录 {} 失败: {e}", src.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target, overwrite, copied)?;
        } else if p.is_file() {
            if !overwrite && target.exists() {
                continue;
            }
            fs::copy(&p, &target)
                .map_err(|e| format!("复制文件 {} 失败: {e}", p.display()))?;
            *copied += 1;
        }
    }
    Ok(())
}

/// 执行原生 Kedai 整库迁入（写前自动快照备份，事务化合并/覆盖全部业务表 + 累计用量 + 配置/媒体文件）
pub fn execute_kedai_import(
    source: &StagedKedaiSource,
    db: &Db,
    config: &AppConfig,
    options: &KedaiImportOptions,
) -> Result<KedaiImportReport, String> {
    let is_replace = options.mode.eq_ignore_ascii_case("replace");
    let mode_label = if is_replace { "replace" } else { "merge" };
    let mut warnings = Vec::new();

    // 1. 写前自动快照当前 MoriTavern 数据库（防误操作零丢档）
    let current_db_path = config.data_dir.join("kedai.db");
    let backup_path = if current_db_path.is_file() {
        let backups_dir = config.data_dir.join("backups");
        let _ = fs::create_dir_all(&backups_dir);
        let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let dst = backups_dir.join(format!("pre-kedai-import-{ts}.db"));
        match snapshot_database(&current_db_path, &dst) {
            Ok(()) => Some(dst.to_string_lossy().to_string()),
            Err(e) => {
                warnings.push(format!("写前快照备份失败（已继续导入）：{e}"));
                None
            }
        }
    } else {
        None
    };

    // 2. 在唯一写锁内 ATTACH 源库，事务化拷贝全部业务表 + 累计 Token
    let mut tables_imported = 0usize;
    let mut rows_imported = 0usize;
    let (gp_after, gc_after, gt_after) = {
        let conn = db.write();
        let src_path_str = source.db_path.to_string_lossy().to_string();
        conn.execute("ATTACH DATABASE ?1 AS src", [&src_path_str])
            .map_err(|e| format!("挂载源数据库失败: {e}"))?;

        let tx_res: Result<(i64, i64, i64), String> = (|| {
            conn.execute_batch("PRAGMA foreign_keys = OFF; BEGIN IMMEDIATE;")
                .map_err(|e| format!("开启迁入事务失败: {e}"))?;

            let existing_sessions: HashSet<String> = if is_replace {
                HashSet::new()
            } else {
                query_string_set(&conn, "SELECT id FROM main.sessions")
            };
            let existing_tasks: HashSet<String> = if is_replace {
                HashSet::new()
            } else {
                query_string_set(&conn, "SELECT id FROM main.tasks")
            };

            if is_replace {
                // 清空全部可替换业务表与日志表（保留 backfill_meta）
                for &tbl in ENTITY_TABLES
                    .iter()
                    .chain(SESSION_LOG_TABLES.iter())
                    .chain(TASK_LOG_TABLES.iter())
                    .chain(AUDIT_LOG_TABLES.iter())
                {
                    if table_exists(&conn, "main", tbl) {
                        conn.execute(&format!("DELETE FROM main.\"{tbl}\""), [])
                            .map_err(|e| format!("清空目标表 {tbl} 失败: {e}"))?;
                    }
                }
                if options.include_usage {
                    for tbl in ["session_usage", "task_usage"] {
                        if table_exists(&conn, "main", tbl) {
                            conn.execute(&format!("DELETE FROM main.\"{tbl}\""), [])
                                .map_err(|e| format!("清空用量表 {tbl} 失败: {e}"))?;
                        }
                    }
                }
            }

            // 2a. 具稳定主键的实体表
            let verb = if is_replace {
                "INSERT OR REPLACE"
            } else {
                "INSERT OR IGNORE"
            };
            for &tbl in ENTITY_TABLES {
                let cols = common_columns(&conn, tbl);
                if cols.is_empty() {
                    continue;
                }
                let col_list = quote_cols(&cols);
                let sql = format!(
                    "{verb} INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                );
                let n = conn
                    .execute(&sql, [])
                    .map_err(|e| format!("迁入表 {tbl} 失败: {e}"))?;
                if n > 0 {
                    tables_imported += 1;
                    rows_imported += n;
                }
            }

            // 2b. 会话自增日志表（messages / llm_requests / tool_calls）
            for &tbl in SESSION_LOG_TABLES {
                if tbl == "llm_requests" && !options.include_usage {
                    continue;
                }
                let mut cols = common_columns(&conn, tbl);
                if cols.is_empty() {
                    continue;
                }
                if is_replace {
                    let col_list = quote_cols(&cols);
                    let sql = format!(
                        "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                    );
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("覆盖迁入 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                } else {
                    // 合并模式：仅导入「原本不存在的新会话」下的消息/请求，避免老会话消息翻倍；
                    // 去掉自增 id 列让目标库自动分配不冲突。
                    let has_sid = cols.iter().any(|c| c == "session_id");
                    cols.retain(|c| c != "id");
                    if cols.is_empty() {
                        continue;
                    }
                    let col_list = quote_cols(&cols);
                    let sql = if has_sid && !existing_sessions.is_empty() {
                        // 用 NOT IN 排除目标库原本已有的会话（新会话刚通过 ENTITY_TABLES 插入）
                        let placeholders: Vec<String> = existing_sessions
                            .iter()
                            .map(|s| format!("'{}'", s.replace('\'', "''")))
                            .collect();
                        format!(
                            "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\" WHERE session_id NOT IN ({})",
                            placeholders.join(",")
                        )
                    } else {
                        format!(
                            "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                        )
                    };
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("合并迁入 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }
            }

            // 2c. 任务自增日志表（task_messages / task_llm_calls / task_events / task_trace / task_file_changes）
            for &tbl in TASK_LOG_TABLES {
                if tbl == "task_llm_calls" && !options.include_usage {
                    continue;
                }
                let mut cols = common_columns(&conn, tbl);
                if cols.is_empty() {
                    continue;
                }
                if is_replace {
                    let col_list = quote_cols(&cols);
                    let sql = format!(
                        "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                    );
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("覆盖迁入 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                } else {
                    let has_tid = cols.iter().any(|c| c == "task_id");
                    cols.retain(|c| c != "id");
                    if cols.is_empty() {
                        continue;
                    }
                    let col_list = quote_cols(&cols);
                    let sql = if has_tid && !existing_tasks.is_empty() {
                        let placeholders: Vec<String> = existing_tasks
                            .iter()
                            .map(|s| format!("'{}'", s.replace('\'', "''")))
                            .collect();
                        format!(
                            "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\" WHERE task_id NOT IN ({})",
                            placeholders.join(",")
                        )
                    } else {
                        format!(
                            "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                        )
                    };
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("合并迁入 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }
            }

            // 2d. 审计/变更记录表
            if options.include_usage {
                for &tbl in AUDIT_LOG_TABLES {
                    let mut cols = common_columns(&conn, tbl);
                    if cols.is_empty() {
                        continue;
                    }
                    if !is_replace {
                        cols.retain(|c| c != "id" && c != "seq");
                    }
                    if cols.is_empty() {
                        continue;
                    }
                    let col_list = quote_cols(&cols);
                    let sql = format!(
                        "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                    );
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("迁入审计表 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }
            }

            // 2e. 累计用量核心三表：global_usage / session_usage / task_usage
            if options.include_usage {
                // global_usage (id = 1)
                if table_exists(&conn, "src", "global_usage")
                    && table_exists(&conn, "main", "global_usage")
                {
                    let (sp, sc, st, su) = conn
                        .query_row(
                            "SELECT COALESCE(total_prompt, 0), COALESCE(total_completion, 0), COALESCE(total_tokens, 0), COALESCE(updated_at, '') FROM src.global_usage WHERE id = 1",
                            [],
                            |r| {
                                Ok((
                                    r.get::<_, i64>(0)?,
                                    r.get::<_, i64>(1)?,
                                    r.get::<_, i64>(2)?,
                                    r.get::<_, String>(3)?,
                                ))
                            },
                        )
                        .unwrap_or((0, 0, 0, String::new()));

                    if is_replace {
                        conn.execute(
                            "INSERT INTO main.global_usage (id, total_prompt, total_completion, total_tokens, updated_at) \
                             VALUES (1, ?1, ?2, ?3, ?4) \
                             ON CONFLICT(id) DO UPDATE SET total_prompt = excluded.total_prompt, \
                             total_completion = excluded.total_completion, total_tokens = excluded.total_tokens, updated_at = excluded.updated_at",
                            rusqlite::params![sp, sc, st, su],
                        )
                        .map_err(|e| format!("覆写 global_usage 失败: {e}"))?;
                    } else if sp > 0 || sc > 0 || st > 0 {
                        conn.execute(
                            "INSERT INTO main.global_usage (id, total_prompt, total_completion, total_tokens, updated_at) \
                             VALUES (1, ?1, ?2, ?3, ?4) \
                             ON CONFLICT(id) DO UPDATE SET \
                             total_prompt = main.global_usage.total_prompt + excluded.total_prompt, \
                             total_completion = main.global_usage.total_completion + excluded.total_completion, \
                             total_tokens = main.global_usage.total_tokens + excluded.total_tokens, \
                             updated_at = CASE WHEN excluded.updated_at > main.global_usage.updated_at THEN excluded.updated_at ELSE main.global_usage.updated_at END",
                            rusqlite::params![sp, sc, st, su],
                        )
                        .map_err(|e| format!("合并累加 global_usage 失败: {e}"))?;
                    }
                    tables_imported += 1;
                    rows_imported += 1;
                }

                // session_usage
                let su_cols = common_columns(&conn, "session_usage");
                if !su_cols.is_empty() {
                    let col_list = quote_cols(&su_cols);
                    let sql = if is_replace {
                        format!(
                            "INSERT OR REPLACE INTO main.session_usage ({col_list}) SELECT {col_list} FROM src.session_usage"
                        )
                    } else {
                        format!(
                            "INSERT INTO main.session_usage ({col_list}) SELECT {col_list} FROM src.session_usage WHERE 1 = 1 \
                             ON CONFLICT(session_id) DO UPDATE SET \
                             total_prompt = MAX(main.session_usage.total_prompt, excluded.total_prompt), \
                             total_completion = MAX(main.session_usage.total_completion, excluded.total_completion), \
                             total_tokens = MAX(main.session_usage.total_tokens, excluded.total_tokens)"
                        )
                    };
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("迁入 session_usage 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }

                // task_usage
                let tu_cols = common_columns(&conn, "task_usage");
                if !tu_cols.is_empty() {
                    let col_list = quote_cols(&tu_cols);
                    let verb_tu = if is_replace {
                        "INSERT OR REPLACE"
                    } else {
                        "INSERT OR IGNORE"
                    };
                    let sql = format!(
                        "{verb_tu} INTO main.task_usage ({col_list}) SELECT {col_list} FROM src.task_usage"
                    );
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("迁入 task_usage 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }
            }

            conn.execute_batch("COMMIT; PRAGMA foreign_keys = ON;")
                .map_err(|e| format!("提交迁入事务失败: {e}"))?;

            // 重建记忆 FTS 索引（确保导入的记忆立即可检索）
            if table_exists(&conn, "main", "memory_entries_fts") {
                let _ = conn.execute(
                    "INSERT INTO main.memory_entries_fts(memory_entries_fts) VALUES('rebuild')",
                    [],
                );
            }

            let totals = conn
                .query_row(
                    "SELECT COALESCE(total_prompt, 0), COALESCE(total_completion, 0), COALESCE(total_tokens, 0) FROM main.global_usage WHERE id = 1",
                    [],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
                )
                .unwrap_or((0, 0, 0));
            Ok(totals)
        })();

        if tx_res.is_err() {
            let _ = conn.execute_batch("ROLLBACK; PRAGMA foreign_keys = ON;");
        }
        let _ = conn.execute("DETACH DATABASE src", []);
        tx_res?
    };

    // 3. 复制配套配置文件与媒体/插件文件
    let mut configs_copied = Vec::new();
    let mut files_copied = 0usize;

    if let Some(src_data) = source.data_dir.as_deref() {
        if options.include_configs {
            for name in CONFIG_FILES {
                let src_file = src_data.join(name);
                if src_file.is_file() {
                    let dst_file = config.data_dir.join(name);
                    if is_replace || !dst_file.exists() || *name != "sync.json" {
                        if let Err(e) = fs::copy(&src_file, &dst_file) {
                            warnings.push(format!("复制配置文件 {name} 失败: {e}"));
                        } else {
                            configs_copied.push((*name).to_string());
                        }
                    }
                }
            }
        }
        if options.include_settings {
            let src_settings = src_data.join("settings.json");
            if src_settings.is_file() {
                let dst_settings = config.data_dir.join("settings.json");
                if let Err(e) = fs::copy(&src_settings, &dst_settings) {
                    warnings.push(format!("复制 settings.json 失败: {e}"));
                } else {
                    configs_copied.push("settings.json".to_string());
                }
            }
        }
        if options.include_files {
            for sub in ASSET_DIRS {
                let src_sub = src_data.join(sub);
                if !src_sub.is_dir() {
                    continue;
                }
                let dst_sub = if *sub == "images" {
                    config.images_dir.clone()
                } else if *sub == "imports" {
                    config.imports_dir.clone()
                } else {
                    config.data_dir.join(sub)
                };
                if let Err(e) = copy_dir_recursive(&src_sub, &dst_sub, is_replace, &mut files_copied)
                {
                    warnings.push(e);
                }
            }
        }
    }
    // 若源为数据根布局（<root>/outputs/images），同步把图像产物搬入目标 images_dir
    if options.include_files {
        if let Some(src_root) = source.root_dir.as_deref() {
            let out_imgs = src_root.join("outputs").join("images");
            if out_imgs.is_dir() {
                if let Err(e) =
                    copy_dir_recursive(&out_imgs, &config.images_dir, is_replace, &mut files_copied)
                {
                    warnings.push(e);
                }
            }
        }
    }

    let restart_recommended = !configs_copied.is_empty();

    Ok(KedaiImportReport {
        mode: mode_label.into(),
        backup_path,
        tables_imported,
        rows_imported,
        global_prompt_tokens_after: gp_after,
        global_completion_tokens_after: gc_after,
        global_total_tokens_after: gt_after,
        configs_copied,
        files_copied,
        restart_recommended,
        warnings,
    })
}

/// 辅助函数：把扫描报告序列化摘要供日志使用（仅内部调试）
#[allow(dead_code)]
pub fn summarize_table_counts(report: &KedaiScanReport) -> HashMap<&'static str, i64> {
    HashMap::from([
        ("characters", report.characters),
        ("sessions", report.sessions),
        ("messages", report.messages),
        ("global_total_tokens", report.global_total_tokens),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn test_config(dir: &Path) -> AppConfig {
        let mut cfg = AppConfig::from_env();
        cfg.data_dir = dir.to_path_buf();
        cfg.images_dir = dir.join("images");
        cfg.imports_dir = dir.join("imports");
        cfg
    }

    fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in entries {
            let offset = buf.len() as u32;
            let name_bytes = name.as_bytes();
            let crc = crc32_ieee(data);
            let len = data.len() as u32;
            buf.write_all(&0x04034b50u32.to_le_bytes()).unwrap();
            buf.write_all(&20u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(&crc.to_le_bytes()).unwrap();
            buf.write_all(&len.to_le_bytes()).unwrap();
            buf.write_all(&len.to_le_bytes()).unwrap();
            buf.write_all(&(name_bytes.len() as u16).to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(name_bytes).unwrap();
            buf.write_all(data).unwrap();

            cd.write_all(&0x02014b50u32.to_le_bytes()).unwrap();
            cd.write_all(&20u16.to_le_bytes()).unwrap();
            cd.write_all(&20u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&crc.to_le_bytes()).unwrap();
            cd.write_all(&len.to_le_bytes()).unwrap();
            cd.write_all(&len.to_le_bytes()).unwrap();
            cd.write_all(&(name_bytes.len() as u16).to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u32.to_le_bytes()).unwrap();
            cd.write_all(&offset.to_le_bytes()).unwrap();
            cd.write_all(name_bytes).unwrap();
        }
        let cd_offset = buf.len() as u32;
        let cd_size = cd.len() as u32;
        let count = entries.len() as u16;
        buf.write_all(&cd).unwrap();
        buf.write_all(&0x06054b50u32.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&count.to_le_bytes()).unwrap();
        buf.write_all(&count.to_le_bytes()).unwrap();
        buf.write_all(&cd_size.to_le_bytes()).unwrap();
        buf.write_all(&cd_offset.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf
    }

    fn crc32_ieee(bytes: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn make_temp_dir(name: &str) -> PathBuf {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("kedai-mig-test-{name}-{ts}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seed_db(dir: &Path, char_id: &str, sess_id: &str, msg: &str, tokens: i64) -> Db {
        let db_path = dir.join("kedai.db");
        let db = Db::open(&db_path, dir).unwrap();
        {
            let conn = db.write();
            conn.execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at) \
                 VALUES (?1, ?2, ?2, '', '', NULL, '{}', '2026-01-01')",
                rusqlite::params![char_id, format!("角色-{char_id}")],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at) \
                 VALUES (?1, ?2, '测试会话', '2026-01-01', '2026-01-01')",
                rusqlite::params![sess_id, char_id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO messages (session_id, role, content, created_at) VALUES (?1, 'assistant', ?2, '2026-01-01')",
                rusqlite::params![sess_id, msg],
            )
            .unwrap();
            conn.execute(
                "UPDATE global_usage SET total_prompt = ?1, total_completion = ?2, total_tokens = ?3, updated_at = '2026-06-01' WHERE id = 1",
                rusqlite::params![tokens / 2, tokens / 2, tokens],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO session_usage (session_id, total_prompt, total_completion, total_tokens, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, '2026-06-01')",
                rusqlite::params![sess_id, tokens / 2, tokens / 2, tokens],
            )
            .unwrap();
        }
        db
    }

    #[test]
    fn merge_imports_characters_messages_and_sums_global_usage() {
        let src_dir = make_temp_dir("src");
        let dst_dir = make_temp_dir("dst");
        let _src_db = seed_db(&src_dir, "c-old", "s-old", "来自原生Kedai的消息", 120_000);
        fs::write(src_dir.join("user_persona.json"), r#"{"name":"千夏"}"#).unwrap();
        fs::create_dir_all(src_dir.join("avatars")).unwrap();
        fs::write(src_dir.join("avatars").join("c-old.png"), b"PNGDATA").unwrap();

        let dst_db = seed_db(&dst_dir, "c-new", "s-new", "森屿现有消息", 30_000);
        let cfg = test_config(&dst_dir);

        let staged = open_local_kedai_source(&src_dir.to_string_lossy(), &dst_dir).unwrap();
        let scan = scan_kedai_source(&staged).unwrap();
        assert_eq!(scan.characters, 1);
        assert_eq!(scan.global_total_tokens, 120_000);
        assert_eq!(scan.asset_file_count, 1);

        let report = execute_kedai_import(&staged, &dst_db, &cfg, &KedaiImportOptions::default()).unwrap();
        assert_eq!(report.mode, "merge");
        assert_eq!(report.global_total_tokens_after, 150_000);
        assert!(report.backup_path.is_some());
        assert!(report.configs_copied.contains(&"user_persona.json".to_string()));
        assert_eq!(report.files_copied, 1);
        assert!(dst_dir.join("avatars").join("c-old.png").is_file());

        let conn = dst_db.read().unwrap();
        let chars: i64 = conn.query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0)).unwrap();
        let msgs: i64 = conn.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)).unwrap();
        assert_eq!(chars, 2);
        assert_eq!(msgs, 2);

        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn zip_upload_replace_mode_clones_exact_cumulative_usage() {
        let src_dir = make_temp_dir("zip-src");
        let dst_dir = make_temp_dir("zip-dst");
        let src_db = seed_db(&src_dir, "c-zip", "s-zip", "ZIP里的消息", 555_000);
        {
            let conn = src_db.write();
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
        drop(src_db);

        let db_bytes = fs::read(src_dir.join("kedai.db")).unwrap();
        let zip_bytes = build_stored_zip(&[("data/kedai.db", &db_bytes)]);
        let staged = open_uploaded_kedai_source(&zip_bytes, "kedai-backup.zip").unwrap();
        let scan = scan_kedai_source(&staged).unwrap();
        assert_eq!(scan.source_kind, "zip");
        assert_eq!(scan.global_total_tokens, 555_000);

        let dst_db = seed_db(&dst_dir, "c-existing", "s-existing", "旧占位", 10_000);
        let cfg = test_config(&dst_dir);
        let opts = KedaiImportOptions {
            mode: "replace".into(),
            ..Default::default()
        };
        let report = execute_kedai_import(&staged, &dst_db, &cfg, &opts).unwrap();
        assert_eq!(report.global_total_tokens_after, 555_000);

        let conn = dst_db.read().unwrap();
        let chars: i64 = conn.query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0)).unwrap();
        assert_eq!(chars, 1);

        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dst_dir);
    }
}
