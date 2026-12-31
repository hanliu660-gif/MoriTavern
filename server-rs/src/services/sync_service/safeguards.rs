// 同步写入前验证数据库快照，文件与数据库共同成功后才解除回滚保护。
use super::{SyncBundle, SyncReport, SyncScope};
use crate::utils::fs_atomic::write_atomic;
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub(super) fn effective_scope(
    bundle: &SyncBundle,
    requested: &SyncScope,
    mirror: bool,
) -> Result<SyncScope, String> {
    if !(1..=2).contains(&bundle.schema_version) {
        return Err("无法识别同步包版本，请先升级两端".into());
    }
    if mirror && (bundle.schema_version < 2 || !bundle.portable.complete) {
        return Err("旧版或不完整的同步包不能用于镜像，请升级两端并重新推送".into());
    }
    match &bundle.included_scope {
        Some(sent) => Ok(requested.intersection(sent)),
        None if mirror => Err("旧同步包缺少范围说明，请用普通合并或重新推送，已停止镜像".into()),
        None => Ok(requested.clone()),
    }
}

pub(super) fn snapshot(root: &Path, mirror: bool) -> Result<String, String> {
    let dir = root.join("backups");
    check_path(root, &dir)?;
    check_path(root, &root.join("kedai.db"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("同步前无法建立备份目录，已停止同步：{e}"))?;
    let name = if mirror {
        format!(
            "pre-mirror-{}-{}.db",
            chrono::Utc::now().format("%Y%m%d-%H%M%S"),
            uuid::Uuid::new_v4()
        )
    } else {
        "pre-sync-latest.db".to_owned()
    };
    let tmp = dir.join(format!(".{}.db", uuid::Uuid::new_v4()));
    let result = (|| {
        mori_core::migration::snapshot_database(&root.join("kedai.db"), &tmp)?;
        let db = Connection::open_with_flags(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| e.to_string())?;
        let check: String = db
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if check != "ok" {
            return Err("同步前数据库备份校验失败".to_string());
        }
        drop(db);
        fs::rename(&tmp, dir.join(&name)).map_err(|e| format!("保存同步前快照失败：{e}"))?;
        Ok(format!("backups/{name}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn check_path(root: &Path, path: &Path) -> Result<(), String> {
    let rel = path.strip_prefix(root).map_err(|_| "同步路径越界")?;
    if rel
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err("同步文件名无效".into());
    }
    for entry in path.ancestors().take_while(|p| *p != root) {
        match fs::symlink_metadata(entry) {
            Ok(meta) if meta.is_symlink() => return Err("同步路径不能经过符号链接".into()),
            Ok(_) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(format!("无法检查同步路径：{e}")),
        }
    }
    Ok(())
}

pub(super) fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.contains(['/', '\\', ':', '\0'])
        && !s.ends_with([' ', '.'])
}

pub(super) struct FileChanges<'a> {
    pub(super) root: &'a Path,
    backup: PathBuf,
    pub(super) conflicts: usize,
    undo: Vec<(PathBuf, Option<Vec<u8>>)>,
}
impl<'a> FileChanges<'a> {
    pub fn new(root: &'a Path, snapshot: &str) -> Self {
        Self {
            root,
            conflicts: 0,
            backup: root.join(snapshot).with_extension("files"),
            undo: Vec::new(),
        }
    }
    pub fn card(&mut self, id: &str, raw: &str) -> Result<String, String> {
        if !safe_name(id) {
            return Err("角色编号不合法，已停止写入".into());
        }
        let file = format!("characters/{id}.json");
        self.write(&file, Some(raw.as_bytes()))?;
        Ok(self.root.join(file).to_string_lossy().into_owned())
    }
    pub fn write(&mut self, rel: &str, bytes: Option<&[u8]>) -> Result<bool, String> {
        let target = self.root.join(rel);
        check_path(self.root, &target)?;
        check_path(self.root, &self.backup.join(rel))?;
        let old = match fs::read(&target) {
            Ok(prev) => Some(prev),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(format!("读取同步目标失败：{e}")),
        };
        if old.as_deref() == bytes {
            return Ok(false);
        }
        if let Some(original) = &old {
            write_atomic(&self.backup.join(rel), original)
                .map_err(|e| format!("同步前无法备份文件：{e}"))?;
        } else {
            // 滚动快照中的上一版不能当作本次覆盖前的文件。
            let previous = self.backup.join(rel);
            if previous.is_file() {
                fs::remove_file(previous).map_err(|e| e.to_string())?;
            }
        }
        match bytes {
            Some(data) => write_atomic(&target, data),
            None => fs::remove_file(&target),
        }
        .map_err(|e| format!("写入同步文件失败：{e}"))?;
        self.undo.push((target, old));
        Ok(true)
    }
    pub fn finish(
        mut self,
        tx: rusqlite::Transaction<'_>,
        bundle: &SyncBundle,
        scope: &SyncScope,
        mirror: bool,
        report: &mut SyncReport,
    ) -> Result<(), String> {
        let ids = super::portable::message_ids(&tx, bundle, scope)?;
        super::portable::apply_rows(&tx, bundle, scope, &ids, mirror)
            .map_err(|e| format!("恢复变量或角色状态失败：{e}"))?;
        report.configs_updated += self.restore_files(&tx, bundle, scope, &ids, mirror)?;
        report.configs_applied = scope.configs && (mirror || report.configs_updated > 0);
        report.conflicts = self.conflicts;
        tx.commit().map_err(|e| format!("提交同步事务失败：{e}"))?;
        self.undo.clear();
        Ok(())
    }
}
impl Drop for FileChanges<'_> {
    fn drop(&mut self) {
        for (target, previous) in self.undo.drain(..).rev() {
            let result = match previous {
                Some(bytes) => write_atomic(&target, &bytes),
                None => fs::remove_file(target),
            };
            if result.is_err() {
                tracing::error!("同步文件回滚失败，请从同步前快照恢复");
            }
        }
    }
}
