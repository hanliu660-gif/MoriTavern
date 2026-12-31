//! A desktop restart can briefly overlap the previous process. Never force-close it.
//! The lock sits beside the data folder so restoring or switching libraries cannot move it.
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) struct DesktopInstance {
    _lock: File,
}

impl DesktopInstance {
    pub(super) fn acquire(profile: &Path) -> Result<Self, String> {
        Self::acquire_until(profile, Duration::from_millis(800))
    }

    fn acquire_until(profile: &Path, grace: Duration) -> Result<Self, String> {
        let path = profile.join(".mori-desktop.lock");
        if path.is_symlink() {
            return Err("无法确认森屿的运行状态。请检查应用目录中的锁文件。".into());
        }
        // Keep the file itself. A new inode during an open session could allow two writers.
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| format!("无法检查森屿的运行状态，请检查应用目录权限。{e}"))?;
        let deadline = Instant::now() + grace;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _lock: file }),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(
                        "森屿已打开。请返回原窗口继续使用。需要升级时，请先保存草稿并退出原窗口。"
                            .into(),
                    );
                }
                Err(TryLockError::Error(e)) => {
                    return Err(format!("无法锁定应用目录，已停止启动。{e}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    fn profile(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("mori-lock-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn second_start_cannot_interfere_or_truncate_existing_files() {
        let path = profile("busy");
        let marker = path.join(".mori-desktop.lock");
        fs::write(&marker, b"existing").unwrap();
        let first = DesktopInstance::acquire(&path).unwrap();
        for _ in 0..2 {
            let second = DesktopInstance::acquire_until(&path, Duration::ZERO);
            assert!(matches!(second, Err(msg) if msg.contains("已打开")));
        }
        drop(first);
        assert_eq!(fs::read(&marker).unwrap(), b"existing");
        drop(DesktopInstance::acquire(&path).unwrap());
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn restart_waits_for_normal_exit_and_profiles_are_independent() {
        let a = profile("restart");
        let b = profile("separate");
        let first = DesktopInstance::acquire(&a).unwrap();
        let other = DesktopInstance::acquire(&b).unwrap();
        let exiting = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(first);
        });
        let new = DesktopInstance::acquire(&a).unwrap();
        exiting.join().unwrap();
        drop((new, other));
        fs::remove_dir_all(a).unwrap();
        fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn missing_profile_is_not_created_silently() {
        let dir = profile("missing");
        let child = dir.join("missing");
        assert!(DesktopInstance::acquire(&child).is_err());
        assert!(!child.exists());
        fs::remove_dir(dir).unwrap();
    }
}
