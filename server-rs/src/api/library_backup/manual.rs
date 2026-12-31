//! 桌面手动导出。只接受内置单资料目录，或通过官方路径派生的完整目录组合。
//! 写出的相对路径仍然是原单目录格式，不携带旧设备的根位置。
use super::*;
use crate::config::AppConfig;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Component;

const LOCAL: &str = "仅可在本机服务中手动导出资料。";
const LAYOUT: &str = "资料目录组合无法核对，请检查主资料、图片和导入目录后再备份。";
const LINK: &str = "资料目录含链接或特殊文件，已停止导出。请检查资料位置。";
const CONFLICT: &str = "备份中有同名文件或路径冲突，请整理图片、导入目录和主资料目录后重试。";
const RESTORE: &str = "请在支持整库恢复的本机资料库中打开备份。已指定的外部目录不能直接覆盖。";
const AUTO_UNAVAILABLE: &str = "自动备份目前仅适用于 Linux 本机的单资料目录。";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Platform {
    Linux,
    Windows,
    Other,
}

impl Platform {
    pub(super) fn current() -> Self {
        if cfg!(target_os = "linux") {
            Self::Linux
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Other
        }
    }
}

pub(super) fn local(c: &AppConfig) -> bool {
    matches!(c.host.as_str(), "localhost" | "127.0.0.1" | "::1")
}

pub(super) fn external(c: &AppConfig) -> bool {
    !c.images_dir.starts_with(&c.data_dir) || !c.imports_dir.starts_with(&c.data_dir)
}

pub(super) fn reject_link(meta: &fs::Metadata) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT 包括目录联接。
        if meta.file_attributes() & 0x400 != 0 {
            return Err(LINK);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.is_file() && meta.nlink() > 1 {
            return Err(LINK);
        }
    }
    if meta.file_type().is_symlink() || !(meta.is_file() || meta.is_dir()) {
        return Err(LINK);
    }
    Ok(())
}

pub(super) fn directory(path: &Path, optional: bool) -> Result<()> {
    if !path.is_absolute()
        || path.parent().is_none()
        || path
            .components()
            .any(|p| matches!(p, Component::ParentDir | Component::CurDir))
    {
        return Err(LAYOUT);
    }
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(
        p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(LAYOUT);
    }
    for ancestor in path.ancestors() {
        match ancestor.symlink_metadata() {
            Ok(meta) => {
                reject_link(&meta)?;
                if !meta.is_dir() {
                    return Err(LAYOUT);
                }
            }
            Err(e) if optional && ancestor == path && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(LAYOUT),
        }
    }
    Ok(())
}

// ensure_root_layout 只初始化 outputs，第一次生成或上传前可能还没有 images 子目录。
fn images_unused(c: &AppConfig) -> Result<bool> {
    match c.images_dir.symlink_metadata() {
        Ok(meta) => {
            reject_link(&meta)?;
            if !meta.is_dir() {
                return Err(LAYOUT);
            }
            return Ok(false);
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err(LAYOUT),
    }
    let db = c.data_dir.join(DB);
    reject_link(&db.symlink_metadata().map_err(|_| LAYOUT)?)?;
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| LAYOUT)?;
    let used:bool=conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE json_array_length(extra,'$.generated_images')>0
            OR json_array_length(extra,'$.image_refs')>0)",[],|r|r.get(0)
    ).map_err(|_|LAYOUT)?;
    if used {
        return Err("消息引用了图片，但图片目录不存在。请先检查存储位置。");
    }
    Ok(true)
}

pub(super) fn verify(c: &AppConfig, platform: Platform) -> Result<bool> {
    if !local(c) {
        return Err(LOCAL);
    }
    if platform == Platform::Other {
        return Err("当前平台尚不支持手动导出资料。");
    }
    directory(&c.data_dir, false)?;
    // Windows 文件夹的只读属性常用于外观设置，实际写权限由临时目录的创建结果决定。
    #[cfg(unix)]
    if c.data_dir
        .parent()
        .ok_or(LAYOUT)?
        .metadata()
        .map_err(|_| LAYOUT)?
        .permissions()
        .readonly()
    {
        return Err("资料目录的上级位置不可写，无法创建备份临时文件。");
    }
    let managed = if let Some(root) = &c.data_root {
        let paths = crate::data_location::derived_paths(root);
        if c.data_dir != paths.data_dir
            || c.images_dir != paths.images_dir
            || c.imports_dir != paths.imports_dir
        {
            return Err(LAYOUT);
        }
        directory(root, false)?;
        true
    } else {
        if c.images_dir != c.data_dir.join("images") || c.imports_dir != c.data_dir.join("imports")
        {
            return Err(LAYOUT);
        }
        false
    };
    directory(&c.images_dir, true)?;
    if managed {
        images_unused(c)?;
    }
    directory(&c.imports_dir, !managed)?;
    Ok(managed)
}

pub(super) fn desktop_status(c: &AppConfig, platform: Platform) -> Value {
    let layout = verify(c, platform);
    let full = platform == Platform::Linux
        && local(c)
        && !external(c)
        && c.data_dir.symlink_metadata().is_ok_and(|m| m.is_dir());
    let restore = if layout.is_ok() && full {
        Some("inline")
    } else if layout.is_ok() && super::new_root::available(c, platform) {
        Some("new_root")
    } else {
        None
    };
    let mut status = json!({
        "supported":full,
        "manual_export_supported":layout.is_ok(),
        "restore_supported":restore.is_some(),
        "auto_supported":full,
        "manual_export_reason":layout.err().unwrap_or(""),
        "restore_reason":if restore.is_some(){""}else if layout.is_ok() && !c.data_location_managed {"启动参数已固定资料目录，不能切换到新库。请使用应用管理的资料位置恢复。"}else{RESTORE},
        "auto_reason":if full{""}else{AUTO_UNAVAILABLE},
        "external_dirs":external(c),
        "includes_external_dirs":layout==Ok(true)
    });
    if let Some(mode) = restore {
        status["restore_mode"] = json!(mode);
    }
    status
}

#[derive(Default)]
struct Files {
    // 同名目录可以合并，文件不能覆盖。大小写与类型冲突都在打包前拒绝。
    names: HashMap<String, (String, bool)>,
    files: Vec<(String, PathBuf)>,
}

impl Files {
    fn add(&mut self, name: &str, is_dir: bool) -> Result<()> {
        let folded = name.to_lowercase();
        if let Some((original, dir)) = self.names.get(&folded) {
            if original != name || !is_dir || !dir {
                return Err(CONFLICT);
            }
        } else {
            self.names.insert(folded, (name.to_owned(), is_dir));
        }
        Ok(())
    }

    fn walk(&mut self, dir: &Path, prefix: &str) -> Result<()> {
        if prefix.matches('/').count() > 48 {
            return Err(INVALID);
        }
        for item in fs::read_dir(dir).map_err(|_| IO)? {
            let entry = item.map_err(|_| IO)?;
            let part = entry.file_name().into_string().map_err(|_| INVALID)?;
            let name = if prefix.is_empty() {
                part.clone()
            } else {
                format!("{prefix}/{part}")
            };
            if prefix.is_empty() && (excluded(&part.to_ascii_lowercase()) || part == DB) {
                continue;
            }
            if !allowed(&name)
                || part.ends_with(['.', ' '])
                || part.contains(['<', '>', '"', '|', '?', '*'])
                || name.matches('/').count() > 48
            {
                return Err(CONFLICT);
            }
            let path = entry.path();
            let meta = path.symlink_metadata().map_err(|_| IO)?;
            reject_link(&meta)?;
            self.add(&name, meta.is_dir())?;
            if meta.is_dir() {
                self.walk(&path, &name)?;
            } else {
                if self.files.len() + 1 >= MAX_FILES {
                    return Err(LARGE);
                }
                self.files.push((name, path));
            }
        }
        Ok(())
    }
}

pub(super) fn sources(c: &AppConfig) -> Result<Vec<(String, PathBuf)>> {
    let managed = verify(c, Platform::current())?;
    let mut inventory = Files::default();
    inventory.add(DB, false)?;
    inventory.walk(&c.data_dir, "")?;
    if managed {
        for (dir, name) in [(&c.images_dir, "images"), (&c.imports_dir, "imports")] {
            inventory.add(name, true)?;
            if name == "images" && images_unused(c)? {
                continue;
            }
            inventory.walk(dir, name)?;
        }
    }
    Ok(inventory.files)
}
