//! 本机资料备份。默认资料库支持原位交换，受管的桌面位置则恢复到独立新库。
//! 备份使用独立口令，主密钥、自动备份、升级备份和日志均不进入下载文件。
mod archive;
mod install;
#[cfg(any(not(target_os = "android"), test))]
mod manual;
#[cfg(not(target_os = "android"))]
mod new_root;
mod routes;
#[cfg(test)]
mod tests;
use archive::*;
pub(crate) use install::initialize;
use install::*;
pub(crate) use routes::{router, schedule};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, &'static str>;
const IO: &str = "无法读写备份。请检查磁盘空间、权限和数据目录。";
const INVALID: &str = "备份不完整、版本不兼容或内容校验失败。原库未更改。";
const LIMIT: usize = 512 * 1024 * 1024;
const MAX_FILES: usize = 50_000;
const LARGE: &str = "本机备份最多支持 512 MiB 和 5 万个文件。";
const AUTO: &str = ".mori-backups";
const KEY: &str = ".mori-master.key";
const PENDING: &str = ".mori-restore";
const DB: &str = "kedai.db";
const LOCKED: &str = "还有请求或后台任务正在运行，请稍后重试。";

fn private_dir(p: &Path) -> Result<()> {
    crate::utils::fs_atomic::create_private_dir(p).map_err(|_| IO)
}

fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path).map_err(|_| IO)?;
    let saved = f.write_all(data).and_then(|_| f.sync_all());
    drop(f);
    if saved.is_err() {
        let _ = fs::remove_file(path);
        return Err(IO);
    }
    Ok(())
}

fn read_file(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let m = path.symlink_metadata().map_err(|_| IO)?;
    if !m.is_file() {
        return Err(INVALID);
    }
    if m.len() > limit as u64 {
        return Err(LARGE);
    }
    let mut buf = Vec::new();
    fs::File::open(path)
        .map_err(|_| IO)?
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|_| IO)?;
    if buf.len() != m.len() as usize {
        return Err(IO);
    }
    Ok(buf)
}

// 只清理本次亲自创建、尚未交给启动流程的暂存目录。
struct Scratch(PathBuf, bool);
impl Scratch {
    fn new(root: &Path) -> Result<Self> {
        let parent = root.parent().ok_or(IO)?;
        let dir = parent.join(format!(".mori-rollback-{}", uuid::Uuid::new_v4()));
        private_dir(&dir)?;
        Ok(Self(dir, true))
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.1 {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn walk(root: &Path, folder: &Path, out: &mut Vec<String>, backup: bool) -> Result<()> {
    for item in fs::read_dir(folder).map_err(|_| IO)? {
        let item = item.map_err(|_| IO)?;
        let path = item.path();
        #[cfg(not(target_os = "android"))]
        manual::reject_link(&path.symlink_metadata().map_err(|_| IO)?)?;
        let normalized = path
            .strip_prefix(root)
            .map_err(|_| IO)?
            .components()
            .map(|part| part.as_os_str().to_str().ok_or(INVALID))
            .collect::<Result<Vec<_>>>()?
            .join("/");
        let name = normalized.as_str();
        if backup && (excluded(name) || name == DB) {
            continue;
        }
        if !allowed(name) || name.matches('/').count() > 48 {
            return Err(INVALID);
        }
        let ty = item.file_type().map_err(|_| IO)?;
        if ty.is_dir() {
            walk(root, &path, out, backup)?
        } else if ty.is_file() {
            out.push(name.to_owned());
            if out.len() > MAX_FILES {
                return Err(LARGE);
            }
        } else {
            return Err("资料目录含链接或特殊文件，请先检查目录。");
        }
    }
    Ok(())
}

// 程序文件与资料分开。包括 active、staging-*、prev-* 和将来的补丁暂存目录。
fn program_file(name: &str) -> bool {
    name.split('/').next().is_some_and(|root| {
        ["web-patches", "mori-extensions-v1", "plugins"]
            .iter()
            .any(|name| root.eq_ignore_ascii_case(name))
    })
}

fn excluded(name: &str) -> bool {
    program_file(name)
        || matches!(
            name.split('/').next().unwrap_or(""),
            KEY | AUTO
                | PENDING
                | "backups"
                | "logs"
                | "kedai.db-wal"
                | "kedai.db-shm"
                | "kedai.db-journal"
        )
        || name.starts_with(".mori-")
}
fn allowed(name: &str) -> bool {
    !excluded(name) && valid_relative_path(name)
}

fn valid_relative_path(name: &str) -> bool {
    name.len() <= 4096
        && !name.contains(['\\', ':', '\0'])
        && name.split('/').all(|x| {
            !matches!(x, "" | "." | "..") && x.len() <= 255 && !x.chars().any(char::is_control)
        })
}
