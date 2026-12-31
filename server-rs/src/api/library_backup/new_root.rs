//! 已绑定的位置只切换指针。还原必须先在独立的新根完整落盘，不能覆盖三个活动目录。
use super::*;
use crate::{
    api::app_state::AppState,
    config::AppConfig,
    data_location::{self, DataLocationPointer},
};
use std::sync::Arc;

pub(super) const READY: &str = ".mori-restore-new";
const PREFIX: &str = "MoriTavern-Restored-";
const LOCATION: &str = "资料库位置不一致，无法安全切换。请检查原目录与已保存的位置。";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    digest: String,
    previous: Option<String>,
}

// 不接受请求体提供的磁盘路径。只有当前应用正在使用的指针可以切换。
// Windows 默认库尚无位置记录时，以应用自己的 data 同级目录为准。
fn pointer(c: &AppConfig) -> Result<&Path> {
    // 显式环境变量会在随后每次启动时覆盖指针，即使两者目前指向同一目录。
    if !c.data_location_managed {
        return Err(LOCATION);
    }
    let pointer = c.data_location_pointer.as_deref().ok_or(LOCATION)?;
    let parent = pointer.parent().ok_or(LOCATION)?;
    if pointer
        .file_name()
        .is_none_or(|n| n != "data-location.json")
        || parent.starts_with(&c.data_dir)
        || c.data_root.as_ref().is_some_and(|r| parent.starts_with(r))
    {
        return Err(LOCATION);
    }
    manual::directory(parent, false)?;
    match pointer.symlink_metadata() {
        Ok(m) => {
            manual::reject_link(&m)?;
            let Some(current) = c.data_root.as_ref() else {
                return Err(LOCATION);
            };
            if !m.is_file()
                || m.len() > 16384
                || !current.is_absolute()
                || data_location::read_pointer_from(pointer)
                    .as_ref()
                    .map(|p| &p.root)
                    != Some(current)
            {
                return Err(LOCATION);
            }
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && c.data_root.is_none()
                && c.data_dir == parent.join("data") => {}
        Err(_) => return Err(LOCATION),
    }
    Ok(pointer)
}

pub(super) fn available(c: &AppConfig, platform: manual::Platform) -> bool {
    (platform == manual::Platform::Windows
        || (platform == manual::Platform::Linux && c.data_root.is_some()))
        && pointer(c).is_ok()
}

fn previous(c: &AppConfig) -> Result<Option<String>> {
    let path = pointer(c)?;
    if c.data_root.is_none() {
        return Ok(None);
    }
    Ok(Some(format!(
        "{:x}",
        Sha256::digest(read_file(path, 16384)?)
    )))
}

fn destination(c: &AppConfig, id: uuid::Uuid) -> Result<PathBuf> {
    let path = pointer(c)?
        .parent()
        .ok_or(LOCATION)?
        .join(format!("{PREFIX}{id}"));
    if path.starts_with(&c.data_dir)
        || c.data_dir.starts_with(&path)
        || c.data_root
            .as_ref()
            .is_some_and(|old| old.starts_with(&path) || path.starts_with(old))
    {
        return Err(LOCATION);
    }
    Ok(path)
}

pub(super) struct Prepared {
    pub(super) report: Report,
    root: Scratch,
    id: uuid::Uuid,
    previous: Option<String>,
}

pub(super) fn stage(c: &AppConfig, bytes: &[u8], pass: &[u8]) -> Result<Prepared> {
    let id = uuid::Uuid::new_v4();
    let path = destination(c, id)?;
    let previous = previous(c)?;
    private_dir(&path)?;
    let root = Scratch(path, true);
    let dirs = data_location::derived_paths(root.path());
    // unpack 将角色卡和头像重新定位到本次新库的最终位置，预览结束自动清理。
    let stage = unpack(&dirs.data_dir, bytes, pass)?;
    fs::rename(stage.dir.path(), &dirs.data_dir).map_err(|_| IO)?;
    private_dir(dirs.images_dir.parent().ok_or(IO)?)?;
    for (source, target) in [("images", dirs.images_dir), ("imports", dirs.imports_dir)] {
        let from = dirs.data_dir.join(source);
        match from.symlink_metadata() {
            Ok(m) if m.is_dir() => fs::rename(from, target).map_err(|_| IO)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => private_dir(&target)?,
            _ => return Err(INVALID),
        }
    }
    Ok(Prepared {
        report: stage.report,
        root,
        id,
        previous,
    })
}

pub(super) fn schedule(c: &AppConfig, mut candidate: Prepared) -> Result<()> {
    if candidate.previous != previous(c)?
        || candidate.root.path() != destination(c, candidate.id)?
        || c.data_dir.join(PENDING).try_exists().map_err(|_| IO)?
    {
        return Err(LOCATION);
    }
    let request = Request {
        id: candidate.id.to_string(),
        digest: install::digest(candidate.root.path())?,
        previous: candidate.previous,
    };
    let bytes = serde_json::to_vec(&request).map_err(|_| INVALID)?;
    write_new(&c.data_dir.join(READY), &bytes)?;
    candidate.root.1 = false;
    Ok(())
}

fn activate(c: &AppConfig, marker: &Path) -> Result<Arc<AppState>> {
    let request: Request =
        serde_json::from_slice(&read_file(marker, 1024)?).map_err(|_| INVALID)?;
    let platform = manual::Platform::current();
    if !available(c, platform)
        || request.previous != previous(c)?
        || c.data_dir.join(PENDING).try_exists().map_err(|_| IO)?
    {
        return Err(LOCATION);
    }
    manual::verify(c, platform)?;
    let id = uuid::Uuid::parse_str(&request.id).map_err(|_| INVALID)?;
    if id.to_string() != request.id {
        return Err(INVALID);
    }
    let root = destination(c, id)?;
    let dirs = data_location::derived_paths(&root);
    for p in [&dirs.data_dir, &dirs.images_dir, &dirs.imports_dir] {
        manual::directory(p, false)?;
    }
    if !dirs.data_dir.join(DB).is_file() || install::digest(&root)? != request.digest {
        return Err(INVALID);
    }
    write_new(
        &dirs.data_dir.join(crate::config::LIBRARY_SCOPE_FILE),
        request.id.as_bytes(),
    )?;
    let mut next = c.clone();
    next.data_root = Some(root.clone());
    next.data_dir = dirs.data_dir;
    next.images_dir = dirs.images_dir;
    next.imports_dir = dirs.imports_dir;
    next.data_location_pending = false;
    next.data_location_managed = true;
    next.data_location_error = None;
    manual::verify(&next, platform)?;
    // 先让新库实际完成初始化。到这里仍未更新位置，进程被终止仍会使用原库。
    let ready = AppState::new(next).map_err(|_| INVALID)?;
    let file = pointer(c)?;
    if request.previous != previous(c)? {
        return Err(LOCATION);
    }
    if request.previous.is_some() {
        let saved = file.with_file_name(format!("data-location.before-{}.json", request.id));
        write_new(&saved, &read_file(file, 16384)?)?;
    }
    fs::remove_file(marker).map_err(|_| IO)?;
    data_location::write_pointer_to(file, &DataLocationPointer::new(root)).map_err(|_| IO)?;
    Ok(ready)
}

pub(super) fn initialize(c: AppConfig) -> std::result::Result<Arc<AppState>, String> {
    let marker = c.data_dir.join(READY);
    match activate(&c, &marker) {
        Ok(state) => Ok(state),
        Err(_) => {
            if marker.is_file() {
                fs::remove_file(marker)
                    .map_err(|_| "无法取消失败的恢复任务，请先检查原资料目录。")?;
            }
            routes::flag_failure(&c.data_dir);
            AppState::new(c)
        }
    }
}
