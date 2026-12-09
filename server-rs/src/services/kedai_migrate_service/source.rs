// Kedai 源数据探测、暂存与只读扫描。
use super::{DetectedKedaiInstall, KedaiScanReport, StagedKedaiSource, ASSET_DIRS, CONFIG_FILES};
use crate::parsing::card_containers::read_zip_entries_filtered;
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};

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
                fs::create_dir_all(&fallback).map_err(|e| {
                    format!("创建临时暂存目录失败: {e}（主路径亦失败: {first_err}）")
                })?;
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
            (
                "原生 Kedai 公共目录（Download/Kedai-Data）",
                "/storage/emulated/0/Download/Kedai-Data/data",
            ),
            (
                "原生 Kedai 公共目录（Download/Kedai-Data）",
                "/storage/emulated/0/Download/Kedai-Data",
            ),
            (
                "原生 Kedai 文档目录（Documents/Kedai-Data）",
                "/storage/emulated/0/Documents/Kedai-Data/data",
            ),
            (
                "原生 Kedai 根目录（Kedai-Data）",
                "/storage/emulated/0/Kedai-Data/data",
            ),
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
        if rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        }) {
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
    let root_dir = data_dir.as_ref().and_then(|d| {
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

pub(super) fn table_exists(conn: &Connection, schema: &str, table: &str) -> bool {
    let sql =
        format!("SELECT 1 FROM {schema}.sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1");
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

fn collect_asset_stats(
    data_dir: Option<&Path>,
    root_dir: Option<&Path>,
) -> (bool, Vec<String>, usize, u64) {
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
