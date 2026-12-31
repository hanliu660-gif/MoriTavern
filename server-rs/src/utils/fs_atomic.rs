// 在目标目录创建独立临时文件，内容写完并同步后再替换。失败时只清理本次创建的文件。
use std::io::Write;
use std::path::Path;

/// 仅创建最后一级目录。调用方负责判断已存在时能否复用。
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    std::fs::create_dir(path)
}

/// 原子写入资料文件。父目录不存在时先创建。
pub fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("atomic-write");
    let temp_path = path.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp_path)?;
    let result = file.write_all(contents).and_then(|_| file.sync_all());
    // Windows 替换或清理前先释放文件句柄。
    drop(file);
    if let Err(error) = result.and_then(|_| replace_file(&temp_path, path)) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(error);
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_file(temp_path: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::rename(temp_path, path)
}

#[cfg(windows)]
fn replace_file(temp_path: &Path, path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[link(name = "kernel32")]
    extern "system" {
        fn ReplaceFileW(
            replaced_file_name: *const u16,
            replacement_file_name: *const u16,
            backup_file_name: *const u16,
            replace_flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }

    // ReplaceFileW 要求目标已存在;首次写入退化为 rename(同目录原子)
    if !path.exists() {
        return std::fs::rename(temp_path, path);
    }
    let replaced: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let replacement: Vec<u16> = temp_path.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        ReplaceFileW(
            replaced.as_ptr(),
            replacement.as_ptr(),
            ptr::null(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    /// 隔离临时目录(uuid 唯一 + 作用域结束自动清理)
    fn temp_dir(tag: &str) -> TempDataDir {
        TempDataDir::new(&format!("fs-atomic-{tag}"))
    }

    /// 目录下不应残留任何原子写临时文件(.{name}.*.tmp)
    fn assert_no_temp_residue(dir: &Path) {
        let entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(
            entries
                .iter()
                .all(|n| !n.starts_with('.') || !n.ends_with(".tmp")),
            "原子写成功后不应残留临时文件,实际: {entries:?}"
        );
    }

    #[test]
    fn private_dirs_are_exclusive_and_do_not_create_ancestors() {
        let base = temp_dir("private-dir");
        let parent = base.join("资料");
        assert!(create_private_dir(&parent.join("插件")).is_err());
        create_private_dir(&parent).unwrap();
        assert_eq!(
            create_private_dir(&parent).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&parent).unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }

    #[test]
    fn write_new_file_creates_parent_and_content() {
        let dir = temp_dir("new");
        let target = dir.join("nested").join("data.json");
        write_atomic(&target, br#"{"a":1}"#).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), br#"{"a":1}"#);
        assert_no_temp_residue(&dir.join("nested"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn sidecar_is_private_after_create_and_replace() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("private");
        let target = dir.join("settings.json");
        for content in [b"one", b"two"] {
            write_atomic(&target, content).unwrap();
            assert_eq!(
                std::fs::metadata(&target).unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }

    #[test]
    fn overwrite_existing_file_replaces_content() {
        let dir = temp_dir("overwrite");
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("data.json");
        std::fs::write(&target, b"old-content").unwrap();
        write_atomic(&target, b"new-content").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new-content");
        assert_no_temp_residue(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_write_leaves_target_untouched_and_no_residue() {
        // 父路径被文件占用(无法建目录)→ 写失败;不产生临时文件,目标侧无变化
        let dir = temp_dir("fail");
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, b"i am a file").unwrap();
        let target = blocker.join("data.json");
        assert!(write_atomic(&target, b"x").is_err());
        assert_eq!(std::fs::read(&blocker).unwrap(), b"i am a file");
        assert_no_temp_residue(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
