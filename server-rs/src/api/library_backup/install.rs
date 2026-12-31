//! 只在重启、成功取得监听端口之后交换目录。失败时继续使用原库。
use super::*;
use crate::{api::app_state::AppState, config::AppConfig};
use std::sync::Arc;
#[derive(Serialize, Deserialize)]
struct Pending {
    folder: String,
    digest: String,
}

pub(super) fn digest(dir: &Path) -> Result<String> {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(INVALID);
    }
    let mut names = Vec::new();
    walk(dir, dir, &mut names, false)?;
    names.sort();
    let mut hash = Sha256::new();
    for name in names {
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        let data = read_file(&dir.join(name), LIMIT)?;
        hash.update(Sha256::digest(&data));
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn prepare(root: &Path, mut stage: Stage) -> Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "android")) {
        return Err("当前平台不支持原子切换。");
    }
    let pending = Pending {
        folder: stage
            .dir
            .path()
            .file_name()
            .and_then(|x| x.to_str())
            .ok_or(IO)?
            .to_owned(),
        digest: digest(stage.dir.path())?,
    };
    let tmp = stage.dir.path().join(".mori-ready");
    write_new(&tmp, &serde_json::to_vec(&pending).map_err(|_| IO)?)?;
    // 原子创建，不替换已经安排好的恢复。暂存目录与目标在同一文件系统。
    fs::hard_link(&tmp, root.join(PENDING)).map_err(|_| IO)?;
    if fs::remove_file(&tmp).is_err() {
        let _ = fs::remove_file(root.join(PENDING));
        return Err(IO);
    }
    stage.dir.1 = false;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn exchange(live: &Path, other: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let a = CString::new(live.as_os_str().as_bytes()).map_err(|_| IO)?;
    let b = CString::new(other.as_os_str().as_bytes()).map_err(|_| IO)?;
    // SAFETY: 同一父目录下的两个路径均为存活的、以零结尾的 CString，内核原子交换。
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    if result != 0 {
        return Err(IO);
    }
    Ok(())
}
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn exchange(_live: &Path, _other: &Path) -> Result<()> {
    Err(IO)
}

pub(super) fn rollback(live: &Path, old: &Path) -> Result<()> {
    exchange(live, old)
}
pub(super) fn activate(root: &Path) -> Result<Option<PathBuf>> {
    let marker = root.join(PENDING);
    if !marker.try_exists().map_err(|_| IO)? {
        return Ok(None);
    }
    let pending: Pending =
        serde_json::from_slice(&read_file(&marker, 1024)?).map_err(|_| INVALID)?;
    let suffix = pending
        .folder
        .strip_prefix(".mori-rollback-")
        .ok_or(INVALID)?;
    if uuid::Uuid::parse_str(suffix)
        .map_err(|_| INVALID)?
        .to_string()
        != suffix
    {
        return Err(INVALID);
    }
    let stage = root.parent().ok_or(IO)?.join(pending.folder);
    if digest(&stage)? != pending.digest {
        return Err(INVALID);
    }
    // 同一路径恢复也要切断原浏览器中的脚本授权、缓存与草稿。仅在校验后写入本地标识。
    write_new(
        &stage.join(crate::config::LIBRARY_SCOPE_FILE),
        uuid::Uuid::new_v4().to_string().as_bytes(),
    )?;
    // 保留当前设备自己的凭据密钥，不接收备份内的密钥。自动备份目录只复制本机受管文件。
    let key = root.join(KEY);
    if key.try_exists().map_err(|_| IO)? {
        write_new(&stage.join(KEY), &read_file(&key, 4096)?)?;
    }
    let auto = root.join(AUTO);
    if auto.try_exists().map_err(|_| IO)? {
        if !auto.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(INVALID);
        }
        private_dir(&stage.join(AUTO))?;
        for e in fs::read_dir(auto).map_err(|_| IO)? {
            let e = e.map_err(|_| IO)?;
            if !e.file_type().map_err(|_| IO)?.is_file() {
                return Err(INVALID);
            }
            let name = e.file_name();
            if name
                .to_str()
                .is_some_and(|n| routes::valid_auto(n) || n == "enabled")
            {
                write_new(&stage.join(AUTO).join(name), &read_file(&e.path(), LIMIT)?)?;
            }
        }
    }
    // 先消费标记，即使此后进程被中止也不会在启动时重复切换。
    fs::remove_file(&marker).map_err(|_| IO)?;
    exchange(root, &stage)?;
    Ok(Some(stage))
}

pub(crate) fn initialize(config: AppConfig) -> std::result::Result<Arc<AppState>, String> {
    // Android 的共享目录只沿用现有库，不执行私有库的整库恢复交换。
    #[cfg(target_os = "android")]
    if config.data_root.is_some() {
        return AppState::new(config);
    }
    let root = &config.data_dir;
    #[cfg(not(target_os = "android"))]
    if root.join(new_root::READY).try_exists().unwrap_or(false) {
        return new_root::initialize(config);
    }
    match activate(root) {
        Ok(None) => AppState::new(config),
        Ok(Some(old)) => match AppState::new(config.clone()) {
            Ok(s) => Ok(s),
            Err(_) => {
                rollback(root, &old).map_err(|_| "恢复失败，原库已保留在回退目录，请检查磁盘。")?;
                routes::flag_failure(root);
                AppState::new(config)
            }
        },
        Err(_) => {
            // 校验失败不再自动重试，防止未来误覆盖新内容。
            if root.join(PENDING).is_file() {
                fs::remove_file(root.join(PENDING)).map_err(|_| "无法取消失败的恢复任务")?;
            }
            routes::flag_failure(root);
            AppState::new(config)
        }
    }
}
