// SillyTavern 只读数据源（本地目录自动探测 / 路径解析 / 官方备份 ZIP 过滤解压）
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::parsing::card_containers::read_zip_entries_filtered;
use crate::parsing::zip_stream::{extract_zip_entry, index_zip_file, ZipStreamEntryMeta};

use super::DetectedStInstall;

/// ST/TT 备份 ZIP 单条目上限(64 MiB)与内存模式累计上限(512 MiB；磁盘流式模式不再受总包大小限制)
pub const MAX_ST_ZIP_ENTRY_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ST_ZIP_TOTAL_BYTES: usize = 512 * 1024 * 1024;

/// 统一只读数据源抽象：本机目录、磁盘流式 ZIP（零全量进内存，支持 2GB–10GB 大包）或小包内存映像
pub enum StSource {
    LocalDir {
        root_label: String,
        user_dir: PathBuf,
        users: Vec<String>,
        active_user: String,
    },
    ZipFileOnDisk {
        label: String,
        zip_path: PathBuf,
        prefix: String,
        entries: Vec<ZipStreamEntryMeta>,
        skipped_secrets: bool,
        skipped_backups: usize,
    },
    ZipFiles {
        label: String,
        prefix: String,
        files: HashMap<String, Vec<u8>>,
        skipped_secrets: bool,
        skipped_backups: usize,
    },
}

/// 安全红线：判断相对路径是否属于必须跳过的敏感/噪音目录或文件
pub fn is_blocked_or_noise_path(rel_path: &str) -> bool {
    let lower = rel_path.replace('\\', "/").to_lowercase();
    let trimmed = lower.trim_start_matches('/');
    if trimmed.ends_with("secrets.json")
        || trimmed.ends_with("/.env")
        || trimmed == ".env"
    {
        return true;
    }
    for seg in trimmed.split('/') {
        if matches!(
            seg,
            "backups" | "thumbnails" | ".git" | "node_modules" | "cache"
        ) {
            return true;
        }
    }
    false
}

/// 过滤 ZIP 解压路径：允许 SillyTavern / TauriTavern(TT) / SillyDroid 资产与 settings，拒绝 secrets/backups/thumbnails
fn is_wanted_st_zip_entry(rel_path: &str) -> bool {
    if is_blocked_or_noise_path(rel_path) {
        return false;
    }
    let norm = rel_path.replace('\\', "/");
    let lower = norm.to_lowercase();
    if lower.ends_with("/settings.json")
        || lower == "settings.json"
        || lower.ends_with("/settings/presets.json")
        || lower == "settings/presets.json"
        || lower.ends_with("/settings/persona-state.json")
        || lower == "settings/persona-state.json"
    {
        return true;
    }
    let wanted_dirs = [
        "characters/",
        "chats/",
        "worlds/",
        "openai settings/",
        "quickreplies/",
    ];
    wanted_dirs
        .iter()
        .any(|d| lower.starts_with(d) || lower.contains(&format!("/{d}")))
}

/// 从 `config.yaml` 提取自定义 `dataRoot:`（轻量只读解析，零新依赖）
fn parse_config_yaml_data_root(root: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(root.join("config.yaml")).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || !trimmed.starts_with("dataRoot:") {
            continue;
        }
        let val = trimmed
            .trim_start_matches("dataRoot:")
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim_matches('\'');
        if val.is_empty() {
            continue;
        }
        let p = PathBuf::from(val);
        return Some(if p.is_absolute() { p } else { root.join(p) });
    }
    None
}

fn looks_like_st_user_dir(dir: &Path) -> bool {
    dir.join("characters").is_dir()
        || dir.join("worlds").is_dir()
        || dir.join("OpenAI Settings").is_dir()
        || dir.join("chats").is_dir()
        || dir.join("settings.json").is_file()
}

/// 解析用户提供的路径（支持 ST 根目录 / `data` 目录 / `data/<user>` 用户目录 / 旧版 `public` 目录）
pub fn open_local_st_source(
    raw_path: &str,
    requested_user: Option<&str>,
) -> Result<StSource, String> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("请填写 SillyTavern 目录路径".into());
    }
    let path = PathBuf::from(trimmed);
    if !path.exists() {
        return Err(format!("路径不存在或无法访问：{trimmed}"));
    }
    // 支持直接在「本机目录」粘贴本地 .zip 备份包路径，零上传直接磁盘流式读取
    if path.is_file() {
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            let label = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("backup.zip")
                .to_string();
            return open_zip_file_st_source(&path, &label);
        }
        return Err(format!("该路径不是目录或 .zip 备份包：{trimmed}"));
    }
    if !path.is_dir() {
        return Err(format!("目录不存在或无法访问：{trimmed}"));
    }

    // 情况 1：用户直接指向 `data/<user>` 或旧版 `public`
    if looks_like_st_user_dir(&path) && !path.join("data").is_dir() {
        let active = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("default-user")
            .to_string();
        return Ok(StSource::LocalDir {
            root_label: path.to_string_lossy().to_string(),
            user_dir: path,
            users: vec![active.clone()],
            active_user: active,
        });
    }

    // 情况 2：ST 根目录(含 config.yaml 或 data/) 或 data/ 目录本身
    let data_root = if let Some(custom) = parse_config_yaml_data_root(&path) {
        if custom.is_dir() {
            custom
        } else {
            path.join("data")
        }
    } else if path.join("data").is_dir() {
        path.join("data")
    } else {
        path.clone()
    };

    let mut users = Vec::new();
    if let Ok(entries) = fs::read_dir(&data_root) {
        for ent in entries.flatten() {
            let p = ent.path();
            if !p.is_dir() {
                continue;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.starts_with('_') {
                continue;
            }
            if looks_like_st_user_dir(&p) {
                users.push(name);
            }
        }
    }
    users.sort();

    if !users.is_empty() {
        let active = requested_user
            .map(str::trim)
            .filter(|u| !u.is_empty() && users.iter().any(|x| x == u))
            .map(ToString::to_string)
            .or_else(|| {
                users
                    .iter()
                    .find(|u| u.as_str() == "default-user")
                    .cloned()
            })
            .unwrap_or_else(|| users[0].clone());
        let user_dir = data_root.join(&active);
        return Ok(StSource::LocalDir {
            root_label: path.to_string_lossy().to_string(),
            user_dir,
            users,
            active_user: active,
        });
    }

    // 情况 3：极旧版 SillyTavern（用户数据在 public/ 下）
    let legacy_public = path.join("public");
    if looks_like_st_user_dir(&legacy_public) {
        return Ok(StSource::LocalDir {
            root_label: path.to_string_lossy().to_string(),
            user_dir: legacy_public,
            users: vec!["public".into()],
            active_user: "public".into(),
        });
    }

    Err("未在该目录下检测到 SillyTavern 用户数据（characters / worlds / chats / OpenAI Settings / settings.json）".into())
}

/// 从磁盘路径以零全量内存方式索引 ST / SillyDroid / TT 备份 ZIP（支持 2GB–10GB 大包与 ZIP64）。
pub fn open_zip_file_st_source(path: &Path, file_name: &str) -> Result<StSource, String> {
    let all_entries = index_zip_file(path)?;
    let mut skipped_secrets = false;
    let mut skipped_backups = 0usize;
    let mut entries = Vec::new();
    for ent in all_entries {
        let lower = ent.path.to_lowercase();
        if lower.ends_with("secrets.json") || lower.ends_with("/.env") || lower == ".env" {
            skipped_secrets = true;
            continue;
        }
        if lower.split('/').any(|s| s == "backups") {
            skipped_backups += 1;
            continue;
        }
        if is_wanted_st_zip_entry(&ent.path) {
            entries.push(ent);
        }
    }
    if entries.is_empty() {
        return Err("ZIP 内未发现可识别的 SillyTavern / SillyDroid 数据文件（characters / worlds / chats / OpenAI Settings / QuickReplies / settings.json）".into());
    }
    let prefix = detect_zip_user_prefix_from_paths(entries.iter().map(|e| e.path.as_str()));
    Ok(StSource::ZipFileOnDisk {
        label: file_name.to_string(),
        zip_path: path.to_path_buf(),
        prefix,
        entries,
        skipped_secrets,
        skipped_backups,
    })
}

/// 打开 ST 官方备份 ZIP（如 `default-user-*.zip`），解压前直接跳过 secrets/backups/thumbnails
pub fn open_zip_st_source(buf: &[u8], file_name: &str) -> Result<StSource, String> {
    let mut skipped_secrets = false;
    let mut skipped_backups = 0usize;
    let files = read_zip_entries_filtered(
        buf,
        MAX_ST_ZIP_ENTRY_BYTES,
        MAX_ST_ZIP_TOTAL_BYTES,
        |path| {
            let lower = path.to_lowercase();
            if lower.ends_with("secrets.json") || lower.ends_with("/.env") || lower == ".env" {
                skipped_secrets = true;
                return false;
            }
            if lower.split('/').any(|s| s == "backups") {
                skipped_backups += 1;
                return false;
            }
            is_wanted_st_zip_entry(path)
        },
    )?;

    if files.is_empty() {
        return Err("ZIP 内未发现可识别的 SillyTavern 数据文件（characters / worlds / chats / OpenAI Settings / QuickReplies / settings.json）".into());
    }

    let prefix = detect_zip_user_prefix_from_paths(files.keys().map(String::as_str));
    Ok(StSource::ZipFiles {
        label: file_name.to_string(),
        prefix,
        files,
        skipped_secrets,
        skipped_backups,
    })
}

/// 确定性打分探测 ZIP 内的用户根目录前缀（兼容官方 ST、TauriTavern `data/default-user/` 与 SillyDroid `config/data/plugins/public` 包）
fn detect_zip_user_prefix_from_paths<'a, I>(paths: I) -> String
where
    I: Iterator<Item = &'a str>,
{
    let anchors = [
        "characters/",
        "chats/",
        "worlds/",
        "openai settings/",
        "quickreplies/",
        "settings.json",
    ];
    let mut scores: HashMap<String, HashSet<usize>> = HashMap::new();
    for path in paths {
        let norm = path.replace('\\', "/");
        let lower = norm.to_lowercase();
        for (idx, a) in anchors.iter().enumerate() {
            if lower == *a || lower.starts_with(a) {
                scores.entry(String::new()).or_default().insert(idx);
                continue;
            }
            let needle = format!("/{a}");
            if let Some(pos) = lower.find(&needle) {
                let prefix = format!("{}/", &norm[..pos]);
                scores.entry(prefix).or_default().insert(idx);
            }
        }
    }
    scores
        .into_iter()
        .max_by(|(pa, sa), (pb, sb)| {
            sa.len()
                .cmp(&sb.len())
                .then_with(|| {
                    let a_def = pa.to_lowercase().ends_with("default-user/");
                    let b_def = pb.to_lowercase().ends_with("default-user/");
                    a_def.cmp(&b_def)
                })
                .then_with(|| pb.len().cmp(&pa.len()))
                .then_with(|| pb.cmp(pa))
        })
        .map(|(p, _)| p)
        .unwrap_or_default()
}

fn is_tavern_dir_name(lower: &str) -> bool {
    if lower == "moritavern" || lower.starts_with("moritavern-") || lower == "kedai-data" {
        return false;
    }
    lower.contains("sillytavern")
        || lower.contains("tauritavern")
        || lower.contains("sillydroid")
        || lower.contains("tavern")
        || lower.contains("酒馆")
        || lower == "st"
        || lower == "tt"
        || lower == "sd"
        || lower == "default-user"
}

fn is_tavern_zip_name(lower: &str) -> bool {
    if !lower.ends_with(".zip") {
        return false;
    }
    if lower.contains("webpatch") || lower.contains("moritavern-win") {
        return false;
    }
    lower.contains("sillydroid")
        || lower.contains("sillytavern")
        || lower.contains("tauritavern")
        || lower.contains("default-user")
        || lower.contains("tavern")
        || lower.contains("酒馆")
        || lower.contains("backup")
        || lower.starts_with("st-")
        || lower.starts_with("sd-")
        || lower.starts_with("tt-")
        || lower.starts_with("tt_")
        || lower.contains("导出")
}

/// 轻量只读扫描一个公共目录：收集命中的酒馆文件夹（含单层套壳解压目录）与本地酒馆备份 ZIP。
fn scan_public_folder_for_candidates(
    dir: &Path,
    out: &mut Vec<PathBuf>,
    budget: &mut usize,
    allow_zip: bool,
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let lower = name.to_lowercase();
        if p.is_dir() {
            if is_tavern_dir_name(&lower) {
                out.push(p.clone());
                // 兼容用户解压时多套了一层目录（例如 Download/ST备份/SillyTavern/data/default-user）
                if !looks_like_st_user_dir(&p) && !p.join("data").is_dir() {
                    if let Ok(sub_rd) = fs::read_dir(&p) {
                        for sub in sub_rd.flatten().take(12) {
                            let sp = sub.path();
                            if sp.is_dir() {
                                out.push(sp);
                            }
                        }
                    }
                }
            }
        } else if allow_zip && p.is_file() && is_tavern_zip_name(&lower) {
            if let Ok(meta) = p.metadata() {
                if meta.len() >= 512 {
                    out.push(p);
                }
            }
        }
    }
}

/// 给定共享存储根目录列表（Android `/storage/emulated/0` 或测试临时根），收集并验证 TT / SD / ST 目录与本地备份 ZIP。
pub(crate) fn detect_st_installs_from_candidates(candidates: Vec<PathBuf>) -> Vec<DetectedStInstall> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cand in candidates {
        let Ok(canon) = fs::canonicalize(&cand) else {
            continue;
        };
        if !seen.insert(canon.clone()) {
            continue;
        }
        match open_local_st_source(&canon.to_string_lossy(), None) {
            Ok(StSource::LocalDir {
                root_label,
                user_dir,
                users,
                active_user,
            }) => {
                let layout = if active_user == "public" {
                    "legacy-public".into()
                } else {
                    "data-user".into()
                };
                let data_root = user_dir
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| root_label.clone());
                out.push(DetectedStInstall {
                    root_path: root_label,
                    data_root,
                    users,
                    default_user: active_user,
                    layout,
                });
            }
            Ok(StSource::ZipFileOnDisk {
                zip_path, prefix, ..
            }) => {
                let user = prefix
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("default-user")
                    .to_string();
                let root_path = zip_path.to_string_lossy().to_string();
                let data_root = zip_path
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| root_path.clone());
                out.push(DetectedStInstall {
                    root_path,
                    data_root,
                    users: vec![user.clone()],
                    default_user: user,
                    layout: "backup-zip".into(),
                });
            }
            _ => {}
        }
    }
    out
}

/// Android 共享存储（`/storage/emulated/0`）TT / SD / ST 目录与备份 ZIP 自动探测核心逻辑（跨平台可单测）。
#[cfg(any(target_os = "android", test))]
pub(crate) fn detect_st_installs_in_mobile_roots(storage_roots: &[PathBuf]) -> Vec<DetectedStInstall> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let fixed_rel_dirs = [
        // TauriTavern (TT) — 兼容公共目录及部分允许访问 Android/data 的机型
        "TauriTavern",
        "Download/TauriTavern",
        "Documents/TauriTavern",
        "TT",
        "Download/TT",
        "Documents/TT",
        "com.tauritavern.client",
        "Download/com.tauritavern.client",
        "Android/data/com.tauritavern.client/files",
        "Android/data/com.tauritavern.client",
        "Android/data/com.tauritavern.app/files",
        "Android/data/com.tauritavern.app",
        // SillyDroid (SD)
        "SillyDroid",
        "Download/SillyDroid",
        "Documents/SillyDroid",
        "SD",
        "Download/SD",
        "Documents/SD",
        "SillyDroidBackup",
        "Download/SillyDroidBackup",
        // SillyTavern (ST / Termux 共享导出目录)
        "SillyTavern",
        "Download/SillyTavern",
        "Documents/SillyTavern",
        "ST",
        "Download/ST",
        "Documents/ST",
        "SillyTavern-Data",
        "Download/SillyTavern-Data",
    ];
    let mut budget = 400usize;
    for root in storage_roots {
        if !root.is_dir() {
            continue;
        }
        for rel in fixed_rel_dirs {
            candidates.push(root.join(rel));
        }
        // 扫描共享存储根、Download、Documents 及常见浏览器/微信/QQ/夸克下载子目录（2GB 大包只读尾部 64KB，毫秒级验证）
        scan_public_folder_for_candidates(root, &mut candidates, &mut budget, true);
        for pub_sub in [
            "Download",
            "Documents",
            "Download/WeiXin",
            "Download/QQ",
            "Download/Quark",
            "Download/Browser",
            "Download/Chrome",
            "Download/Telegram",
            "Download/UC",
            "Tencent/QQfile_recv",
            "Android/data/com.tencent.mm/MicroMsg/Download",
        ] {
            let dir = root.join(pub_sub);
            if dir.is_dir() {
                scan_public_folder_for_candidates(&dir, &mut candidates, &mut budget, true);
            }
        }
    }
    detect_st_installs_from_candidates(candidates)
}

/// 自动探测本机常见的 SillyTavern、TauriTavern（TT）与 SillyDroid（SD）安装目录及备份 ZIP（100% 只读）
pub fn detect_local_st_installs() -> Vec<DetectedStInstall> {
    #[cfg(target_os = "android")]
    {
        let mut roots = vec![PathBuf::from("/storage/emulated/0")];
        if let Ok(ext) = std::env::var("EXTERNAL_STORAGE") {
            let p = PathBuf::from(ext.trim());
            if !ext.trim().is_empty() && !roots.contains(&p) {
                roots.push(p);
            }
        }
        return detect_st_installs_in_mobile_roots(&roots);
    }

    #[cfg(not(target_os = "android"))]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        // TauriTavern (TT) 跨平台标准应用数据目录（identifier: com.tauritavern.client）
        if let Ok(appdata) = std::env::var("APPDATA") {
            let a = PathBuf::from(appdata);
            candidates.push(a.join("com.tauritavern.client"));
            candidates.push(a.join("TauriTavern"));
        }
        if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
            let l = PathBuf::from(local_appdata);
            candidates.push(l.join("com.tauritavern.client"));
            candidates.push(l.join("TauriTavern"));
        }
        let mut budget = 400usize;
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            let h = PathBuf::from(home);
            candidates.push(h.join("SillytavernLauncher").join("SillyTavern"));
            candidates.push(h.join("SillyTavern"));
            candidates.push(h.join("TauriTavern"));
            candidates.push(h.join("SillyDroid"));
            candidates.push(h.join("Library").join("Application Support").join("com.tauritavern.client"));
            candidates.push(h.join(".local").join("share").join("com.tauritavern.client"));
            for sub in ["Desktop", "Documents", "Downloads"] {
                scan_public_folder_for_candidates(&h.join(sub), &mut candidates, &mut budget, true);
            }
        }
        #[cfg(target_os = "windows")]
        for drive in ['C', 'D', 'E', 'F'] {
            let root = PathBuf::from(format!("{drive}:\\"));
            if let Ok(rd) = fs::read_dir(&root) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.is_dir() {
                        let name = ent.file_name().to_string_lossy().to_lowercase();
                        if is_tavern_dir_name(&name) {
                            candidates.push(p);
                        }
                    }
                }
            }
        }

        detect_st_installs_from_candidates(candidates)
    }
}

impl StSource {
    pub(crate) fn label(&self) -> String {
        match self {
            StSource::LocalDir { root_label, .. } => root_label.clone(),
            StSource::ZipFileOnDisk { label, .. } | StSource::ZipFiles { label, .. } => {
                label.clone()
            }
        }
    }

    pub(crate) fn resolved_dir(&self) -> String {
        match self {
            StSource::LocalDir { user_dir, .. } => user_dir.to_string_lossy().to_string(),
            StSource::ZipFileOnDisk { label, prefix, .. }
            | StSource::ZipFiles { label, prefix, .. } => {
                if prefix.is_empty() {
                    format!("zip://{label}")
                } else {
                    format!("zip://{label}/{prefix}")
                }
            }
        }
    }

    pub(crate) fn users_info(&self) -> (Vec<String>, String) {
        match self {
            StSource::LocalDir {
                users, active_user, ..
            } => (users.clone(), active_user.clone()),
            StSource::ZipFileOnDisk { prefix, .. } | StSource::ZipFiles { prefix, .. } => {
                let u = prefix
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("default-user")
                    .to_string();
                (vec![u.clone()], u)
            }
        }
    }

    pub(crate) fn detect_skipped_noise(&self) -> (bool, usize) {
        match self {
            StSource::LocalDir { user_dir, .. } => {
                let has_secrets = user_dir.join("secrets.json").is_file();
                let backups_count = fs::read_dir(user_dir.join("backups"))
                    .ok()
                    .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
                    .unwrap_or(0);
                (has_secrets, backups_count)
            }
            StSource::ZipFileOnDisk {
                skipped_secrets,
                skipped_backups,
                ..
            }
            | StSource::ZipFiles {
                skipped_secrets,
                skipped_backups,
                ..
            } => (*skipped_secrets, *skipped_backups),
        }
    }

    pub(crate) fn read_settings_json(&self) -> Option<Value> {
        let read_rel = |rel: &str| -> Option<Value> {
            let bytes = match self {
                StSource::LocalDir { user_dir, .. } => fs::read(user_dir.join(rel)).ok()?,
                StSource::ZipFileOnDisk {
                    zip_path,
                    prefix,
                    entries,
                    ..
                } => {
                    let key = format!("{prefix}{rel}");
                    let meta = entries
                        .iter()
                        .find(|e| e.path == key || e.path.eq_ignore_ascii_case(&key))?;
                    let mut f = fs::File::open(zip_path).ok()?;
                    extract_zip_entry(&mut f, meta, MAX_ST_ZIP_ENTRY_BYTES).ok()?
                }
                StSource::ZipFiles { prefix, files, .. } => {
                    let key = format!("{prefix}{rel}");
                    files
                        .get(&key)
                        .or_else(|| {
                            files
                                .iter()
                                .find(|(k, _)| k.eq_ignore_ascii_case(&key))
                                .map(|(_, v)| v)
                        })?
                        .clone()
                }
            };
            serde_json::from_slice(&bytes).ok()
        };

        let mut merged = read_rel("settings.json").unwrap_or(Value::Null);
        // 兼容 TauriTavern(TT) 本机拆分的 settings/presets.json 与 settings/persona-state.json
        for extra_rel in ["settings/presets.json", "settings/persona-state.json"] {
            if let Some(Value::Object(extra_map)) = read_rel(extra_rel) {
                if !merged.is_object() {
                    merged = Value::Object(serde_json::Map::new());
                }
                if let Some(base_map) = merged.as_object_mut() {
                    for (k, v) in extra_map {
                        base_map.entry(k).or_insert(v);
                    }
                }
            }
        }
        if merged.is_object() { Some(merged) } else { None }
    }

    /// 零读取扫描指定一层子目录的文件名列表（不读任何正文，内存零占用）。
    pub(crate) fn for_each_subdir_name<F>(&self, subdir: &str, exts: &[&str], mut cb: F)
    where
        F: FnMut(&str),
    {
        let mut names: Vec<String> = Vec::new();
        match self {
            StSource::LocalDir { user_dir, .. } => {
                let target = user_dir.join(subdir);
                if let Ok(rd) = fs::read_dir(&target) {
                    for ent in rd.flatten() {
                        if !ent.path().is_file() {
                            continue;
                        }
                        let name = ent.file_name().to_string_lossy().to_string();
                        if matches_ext(&name, exts) && !is_blocked_or_noise_path(&name) {
                            names.push(name);
                        }
                    }
                }
            }
            StSource::ZipFileOnDisk {
                prefix, entries, ..
            } => {
                let want_prefix = format!("{prefix}{subdir}/").to_lowercase();
                for ent in entries {
                    let lower = ent.path.to_lowercase();
                    if !lower.starts_with(&want_prefix) {
                        continue;
                    }
                    let rest = &ent.path[want_prefix.len()..];
                    if !rest.contains('/') && matches_ext(rest, exts) {
                        names.push(rest.to_string());
                    }
                }
            }
            StSource::ZipFiles { prefix, files, .. } => {
                let want_prefix = format!("{prefix}{subdir}/").to_lowercase();
                for path in files.keys() {
                    let lower = path.to_lowercase();
                    if !lower.starts_with(&want_prefix) {
                        continue;
                    }
                    let rest = &path[want_prefix.len()..];
                    if !rest.contains('/') && matches_ext(rest, exts) {
                        names.push(rest.to_string());
                    }
                }
            }
        }
        names.sort();
        for name in &names {
            cb(name);
        }
    }

    /// 流式逐文件读取指定一层子目录（每次只在内存保留单个文件，处理完毕立刻释放，彻底杜绝大包 OOM）。
    pub(crate) fn for_each_subdir_file<F>(&self, subdir: &str, exts: &[&str], mut cb: F)
    where
        F: FnMut(&str, Vec<u8>),
    {
        match self {
            StSource::LocalDir { user_dir, .. } => {
                let target = user_dir.join(subdir);
                let mut items: Vec<(String, PathBuf)> = Vec::new();
                if let Ok(rd) = fs::read_dir(&target) {
                    for ent in rd.flatten() {
                        let p = ent.path();
                        if !p.is_file() {
                            continue;
                        }
                        let name = ent.file_name().to_string_lossy().to_string();
                        if matches_ext(&name, exts) && !is_blocked_or_noise_path(&name) {
                            items.push((name, p));
                        }
                    }
                }
                items.sort_by(|a, b| a.0.cmp(&b.0));
                for (name, p) in items {
                    if let Ok(bytes) = fs::read(&p) {
                        cb(&name, bytes);
                    }
                }
            }
            StSource::ZipFileOnDisk {
                zip_path,
                prefix,
                entries,
                ..
            } => {
                let want_prefix = format!("{prefix}{subdir}/").to_lowercase();
                let mut matched: Vec<(String, &ZipStreamEntryMeta)> = Vec::new();
                for ent in entries {
                    let lower = ent.path.to_lowercase();
                    if !lower.starts_with(&want_prefix) {
                        continue;
                    }
                    let rest = &ent.path[want_prefix.len()..];
                    if !rest.contains('/') && matches_ext(rest, exts) {
                        matched.push((rest.to_string(), ent));
                    }
                }
                matched.sort_by(|a, b| a.0.cmp(&b.0));
                let Ok(mut f) = fs::File::open(zip_path) else {
                    return;
                };
                for (name, ent) in matched {
                    if let Ok(bytes) = extract_zip_entry(&mut f, ent, MAX_ST_ZIP_ENTRY_BYTES) {
                        cb(&name, bytes);
                    }
                }
            }
            StSource::ZipFiles { prefix, files, .. } => {
                let want_prefix = format!("{prefix}{subdir}/").to_lowercase();
                let mut matched: Vec<(String, &Vec<u8>)> = Vec::new();
                for (path, bytes) in files {
                    let lower = path.to_lowercase();
                    if !lower.starts_with(&want_prefix) {
                        continue;
                    }
                    let rest = &path[want_prefix.len()..];
                    if !rest.contains('/') && matches_ext(rest, exts) {
                        matched.push((rest.to_string(), bytes));
                    }
                }
                matched.sort_by(|a, b| a.0.cmp(&b.0));
                for (name, bytes) in matched {
                    cb(&name, bytes.clone());
                }
            }
        }
    }

    /// 流式逐个读取 `chats/<CharFolder>/*.jsonl`（每次仅在内存保留单条会话文件）。
    pub(crate) fn for_each_chat_file<F>(&self, mut cb: F)
    where
        F: FnMut(&str, &str, Vec<u8>),
    {
        match self {
            StSource::LocalDir { user_dir, .. } => {
                let chats_root = user_dir.join("chats");
                let mut items: Vec<(String, String, PathBuf)> = Vec::new();
                if let Ok(rd) = fs::read_dir(&chats_root) {
                    for ent in rd.flatten() {
                        let folder_path = ent.path();
                        if !folder_path.is_dir() {
                            continue;
                        }
                        let folder = ent.file_name().to_string_lossy().to_string();
                        if is_blocked_or_noise_path(&folder) {
                            continue;
                        }
                        if let Ok(sub) = fs::read_dir(&folder_path) {
                            for f in sub.flatten() {
                                let fp = f.path();
                                if !fp.is_file() {
                                    continue;
                                }
                                let fname = f.file_name().to_string_lossy().to_string();
                                if matches_ext(&fname, &["jsonl"]) {
                                    items.push((folder.clone(), fname, fp));
                                }
                            }
                        }
                    }
                }
                items.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
                for (folder, fname, fp) in items {
                    if let Ok(bytes) = fs::read(&fp) {
                        cb(&folder, &fname, bytes);
                    }
                }
            }
            StSource::ZipFileOnDisk {
                zip_path,
                prefix,
                entries,
                ..
            } => {
                let want_prefix = format!("{prefix}chats/").to_lowercase();
                let mut matched: Vec<(String, String, &ZipStreamEntryMeta)> = Vec::new();
                for ent in entries {
                    let lower = ent.path.to_lowercase();
                    if !lower.starts_with(&want_prefix) {
                        continue;
                    }
                    let rest = &ent.path[want_prefix.len()..];
                    let mut segs = rest.splitn(2, '/');
                    let Some(folder) = segs.next() else { continue };
                    let Some(fname) = segs.next() else { continue };
                    if !fname.contains('/') && matches_ext(fname, &["jsonl"]) {
                        matched.push((folder.to_string(), fname.to_string(), ent));
                    }
                }
                matched.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
                let Ok(mut f) = fs::File::open(zip_path) else {
                    return;
                };
                for (folder, fname, ent) in matched {
                    if let Ok(bytes) = extract_zip_entry(&mut f, ent, MAX_ST_ZIP_ENTRY_BYTES) {
                        cb(&folder, &fname, bytes);
                    }
                }
            }
            StSource::ZipFiles { prefix, files, .. } => {
                let want_prefix = format!("{prefix}chats/").to_lowercase();
                let mut matched: Vec<(String, String, &Vec<u8>)> = Vec::new();
                for (path, bytes) in files {
                    let lower = path.to_lowercase();
                    if !lower.starts_with(&want_prefix) {
                        continue;
                    }
                    let rest = &path[want_prefix.len()..];
                    let mut segs = rest.splitn(2, '/');
                    let Some(folder) = segs.next() else { continue };
                    let Some(fname) = segs.next() else { continue };
                    if !fname.contains('/') && matches_ext(fname, &["jsonl"]) {
                        matched.push((folder.to_string(), fname.to_string(), bytes));
                    }
                }
                matched.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
                for (folder, fname, bytes) in matched {
                    cb(&folder, &fname, bytes.clone());
                }
            }
        }
    }
}

pub(crate) fn matches_ext(name: &str, exts: &[&str]) -> bool {
    let lower = name.to_lowercase();
    exts.iter().any(|e| lower.ends_with(&format!(".{e}")))
}

pub(crate) fn stem_of(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name)
        .trim()
        .to_string()
}

#[cfg(test)]
mod detect_tests {
    use super::*;
    use std::io::Write;

    fn write_minimal_st_zip(path: &Path) {
        let mut f = fs::File::create(path).unwrap();
        let name = b"data/default-user/settings.json";
        let body = b"{}";
        // Local file header (stored, method 0)
        let mut lfh = Vec::new();
        lfh.extend_from_slice(&0x04034b50u32.to_le_bytes());
        lfh.extend_from_slice(&20u16.to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes());
        lfh.extend_from_slice(&0u32.to_le_bytes());
        lfh.extend_from_slice(&(body.len() as u32).to_le_bytes());
        lfh.extend_from_slice(&(body.len() as u32).to_le_bytes());
        lfh.extend_from_slice(&(name.len() as u16).to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes());
        lfh.extend_from_slice(name);
        lfh.extend_from_slice(body);
        let cd_off = lfh.len() as u32;
        let mut cd = Vec::new();
        cd.extend_from_slice(&0x02014b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&(body.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(body.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(name);
        let mut eocd = Vec::new();
        eocd.extend_from_slice(&0x06054b50u32.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&1u16.to_le_bytes());
        eocd.extend_from_slice(&1u16.to_le_bytes());
        eocd.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        eocd.extend_from_slice(&cd_off.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        // Pad to >512 bytes with ZIP comment
        let pad = 600u16;
        let len = eocd.len();
        eocd[len - 2..len].copy_from_slice(&pad.to_le_bytes());
        eocd.extend(std::iter::repeat_n(b' ', pad as usize));
        f.write_all(&lfh).unwrap();
        f.write_all(&cd).unwrap();
        f.write_all(&eocd).unwrap();
    }

    #[test]
    fn detects_mobile_tt_sd_st_dirs_nested_extract_and_backup_zip() {
        let dir = crate::utils::test_support::TempDataDir::new("st-mobile-detect");
        let root = dir.path();

        // 1. TT dir under Download/TauriTavern
        let tt = root.join("Download").join("TauriTavern").join("data").join("default-user");
        fs::create_dir_all(tt.join("characters")).unwrap();
        // 2. SD dir under SillyDroid
        let sd = root.join("SillyDroid").join("data").join("default-user");
        fs::create_dir_all(sd.join("worlds")).unwrap();
        // 3. ST dir under Documents/SillyTavern
        let st = root.join("Documents").join("SillyTavern").join("data").join("default-user");
        fs::create_dir_all(st.join("chats")).unwrap();
        // 4. Nested extracted dir Download/酒馆导出/SillyTavern/data/alice
        let nested = root
            .join("Download")
            .join("酒馆导出")
            .join("SillyTavern")
            .join("data")
            .join("alice");
        fs::create_dir_all(nested.join("characters")).unwrap();
        // 5. Local SillyDroid backup ZIP under Download/
        let zip_path = root.join("Download").join("SillyDroid-2026-backup.zip");
        write_minimal_st_zip(&zip_path);
        // 6. Unrelated non-tavern ZIP & MoriTavern own dir must be ignored
        fs::write(root.join("Download").join("random-photos.zip"), vec![0u8; 1024]).unwrap();
        fs::create_dir_all(root.join("Download").join("MoriTavern-Data").join("data")).unwrap();

        let found = detect_st_installs_in_mobile_roots(&[root.to_path_buf()]);
        let paths: Vec<String> = found.iter().map(|x| x.root_path.replace('\\', "/")).collect();
        assert!(paths.iter().any(|p| p.ends_with("/Download/TauriTavern")), "missing TT: {paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("/SillyDroid")), "missing SD: {paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("/Documents/SillyTavern")), "missing ST: {paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("/酒馆导出/SillyTavern")), "missing nested ST: {paths:?}");
        assert!(
            found.iter().any(|x| x.layout == "backup-zip" && x.root_path.ends_with("SillyDroid-2026-backup.zip")),
            "missing backup-zip: {found:?}"
        );
        assert!(!paths.iter().any(|p| p.contains("MoriTavern-Data")), "should ignore MoriTavern-Data");
    }
}
