//! 数据位置(盘符选择)的编排层:状态汇总、目录创建、旧数据迁移与指针写入。
//!
//! 迁移是**复制**语义:旧目录永不删除,失败不写指针。数据库用 SQLite Online Backup
//! 生成一致性快照(与 `migration::snapshot_database` 同源),其余文件尽力复制;
//! 应用维护锁统一阻断在途写入和并发迁移。
use crate::config::{self, AppConfig};
use crate::data_location::{
    self, DataLocationPointer, DATA_DIR_NAME, IMPORTS_DIR_NAME, MIGRATED_MARKER, OUTPUTS_DIR_NAME,
};
use crate::migration::snapshot_database;
use crate::models::data_activity::DataActivity;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 状态接口返回的盘符项(只列存在的盘;可写性在 POST 时由实际创建验证)。
#[derive(Debug, Clone, Serialize)]
pub struct DriveInfo {
    pub letter: String,
}

/// `GET /api/data-location` 的响应体。
#[derive(Debug, Clone, Serialize)]
pub struct DataLocationStatus {
    /// 是否由本功能管理(显式 KEDAI_DATA_ROOT / DATA_DIR 时为 false)。
    pub managed: bool,
    /// 是否需要用户选择(无指针,或指针根不可用)。
    pub pending: bool,
    pub root: Option<String>,
    pub data_dir: String,
    pub images_dir: String,
    pub imports_dir: String,
    pub default_drive: Option<String>,
    pub drives: Vec<DriveInfo>,
    /// 当前数据目录是否已有用户数据(老用户升级判定)。
    pub legacy_data: bool,
    pub pointer: Option<String>,
    pub error: Option<String>,
    /// 运行平台:`android` 使用应用私有目录,`desktop` 走盘符模式。
    pub platform: String,
}

/// `POST /api/data-location` 的结果。
#[derive(Debug, Clone, Serialize)]
pub struct ApplyOutcome {
    pub root: String,
    pub migrated: bool,
    pub restart_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataLocationError {
    /// 盘符非法 / 盘不存在 / 目标已有用户数据(400)
    BadRequest(String),
    /// 有任务在跑(409)
    Busy(String),
    /// IO / 数据库失败(500)
    Internal(String),
}

impl DataLocationError {
    pub fn message(&self) -> &str {
        match self {
            Self::BadRequest(m) | Self::Busy(m) | Self::Internal(m) => m,
        }
    }
}

pub struct DataLocationService {
    config: AppConfig,
    activity: Arc<DataActivity>,
    /// 指针落点;生产为 `%APPDATA%\io.moritavern.client\data-location.json`,测试可注入。
    pointer_path: Option<PathBuf>,
    #[cfg(test)]
    test_drive: Option<PathBuf>,
}

impl DataLocationService {
    pub fn new(config: AppConfig, activity: Arc<DataActivity>) -> Self {
        let pointer_path = data_location::pointer_path();
        Self {
            config,
            activity,
            pointer_path,
            #[cfg(test)]
            test_drive: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_pointer_path(
        config: AppConfig,
        pointer_path: PathBuf,
        activity: Arc<DataActivity>,
    ) -> Self {
        Self {
            config,
            activity,
            test_drive: pointer_path.parent().map(|dir| dir.join("Kedai-Data")),
            pointer_path: Some(pointer_path),
        }
    }

    pub fn status(&self) -> DataLocationStatus {
        let drives = data_location::available_drives()
            .into_iter()
            .map(|letter| DriveInfo {
                letter: letter.to_string(),
            })
            .collect();
        DataLocationStatus {
            managed: self.config.data_location_managed,
            pending: self.config.data_location_pending,
            root: self
                .config
                .data_root
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            data_dir: self.config.data_dir.to_string_lossy().into_owned(),
            images_dir: self.config.images_dir.to_string_lossy().into_owned(),
            imports_dir: self.config.imports_dir.to_string_lossy().into_owned(),
            default_drive: data_location::default_drive().map(|c| c.to_string()),
            drives,
            legacy_data: config::dir_has_user_data(&self.config.data_dir),
            pointer: self
                .pointer_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            error: self.config.data_location_error.clone(),
            platform: data_location::platform().to_string(),
        }
    }

    /// 校验盘符 → 建目录 → 迁移 → 写指针。同步阻塞 IO,调用方放 spawn_blocking。
    pub fn apply(&self, drive: &str) -> Result<ApplyOutcome, DataLocationError> {
        let letter = data_location::normalize_drive(drive).ok_or_else(|| {
            DataLocationError::BadRequest(format!("盘符无效:{drive}(只接受单个字母)"))
        })?;
        if !self.config.data_location_managed {
            return Err(DataLocationError::BadRequest(
                "启动参数已固定资料位置，不能切换盘符。".into(),
            ));
        }
        // 注入测试盘时，永不解析到运行测试的主机真实盘符。
        #[cfg(test)]
        if let Some(root) = &self.test_drive {
            if letter == 'D' {
                return self.apply_to_root(root);
            }
            return Err(DataLocationError::BadRequest("测试盘不存在".into()));
        }
        let root = data_location::root_for_drive(letter).ok_or_else(|| {
            DataLocationError::BadRequest(format!("{letter} 盘不存在或不可访问,请选择其它盘"))
        })?;
        self.apply_to_root(&root)
    }

    /// 迁移到指定根(测试直接给临时目录;生产只经 `apply` 从盘符拼 `X:\MoriTavern-Data`)。
    fn apply_to_root(&self, root: &Path) -> Result<ApplyOutcome, DataLocationError> {
        let moving = self
            .activity
            .begin_move()
            .map_err(|e| DataLocationError::Busy(e.into()))?;
        let root_text = root.to_string_lossy().into_owned();

        // 幂等:已选择同一根,只确保目录齐全
        if self.config.data_root.as_deref() == Some(root) {
            data_location::ensure_root_layout(root).map_err(DataLocationError::Internal)?;
            moving.commit();
            return Ok(ApplyOutcome {
                root: root_text,
                migrated: false,
                restart_required: true,
            });
        }

        let target_data = root.join(DATA_DIR_NAME);
        let source_private = self
            .config
            .extension_private_dir()
            .map_err(DataLocationError::Internal)?;
        let target_private =
            config::extension_private_dir_for(&target_data).map_err(DataLocationError::Internal)?;
        if root
            .symlink_metadata()
            .is_ok_and(|m| !m.is_dir() || m.permissions().readonly())
        {
            return Err(DataLocationError::BadRequest("目标资料位置不可写。".into()));
        }
        if source_private != target_private
            && target_private
                .try_exists()
                .map_err(|_| DataLocationError::Internal("无法检查目标插件目录。".into()))?
            && (!fs::read_dir(&target_private).is_ok_and(|mut entries| entries.next().is_none())
                || target_private
                    .symlink_metadata()
                    .is_ok_and(|m| m.permissions().readonly()))
        {
            return Err(DataLocationError::BadRequest(
                "目标插件目录已有资料或无法写入，请选择其他位置。".into(),
            ));
        }
        // DATA-LOC-2:`config::dir_has_user_data` 只认「设置 / 非内置角色 / 会话」,
        // 只有已完成任务、附件记录或导入归档的目标会被误判成空壳并整盘覆盖。
        // 迁移是不可逆的破坏性操作,这里用更宽的专用判据:认不出是空壳就一律拒绝。
        if let Some(reason) =
            describe_target_root_user_data(root).map_err(DataLocationError::Internal)?
        {
            return Err(DataLocationError::BadRequest(format!(
                "{} 已存在 MoriTavern 用户数据({reason}),不能直接覆盖;请换一个目录,或先备份/清理该目录",
                root.display()
            )));
        }
        if target_data.join("kedai.db").is_file() {
            // 空壳:删掉残留 WAL/SHM,避免与即将写入的快照拼接成坏库
            for suffix in ["kedai.db-wal", "kedai.db-shm"] {
                let _ = fs::remove_file(target_data.join(suffix));
            }
        }

        data_location::ensure_root_layout(root).map_err(DataLocationError::Internal)?;
        let mut extensions = PrivateCopy::stage(&source_private, &target_private)
            .map_err(DataLocationError::Internal)?;
        let source_data = self.config.data_dir.clone();
        let source_images = self.config.images_dir.clone();
        let source_imports = self.config.imports_dir.clone();
        // DATA-LOC-3:旧布局的归档就住在 <data>/imports 里。通用复制必须排除它，
        // 否则归档会落到 data/imports（不是有效目录）且下面还会再搬一次。
        let legacy_imports_inside_data = source_imports == source_data.join("imports");
        let legacy_images_inside_data = source_images == source_data.join("images");
        let mut migrated = extensions.is_some();

        if source_data.is_dir() && source_data != target_data {
            copy_tree_inner(
                &source_data,
                &target_data,
                legacy_images_inside_data,
                legacy_imports_inside_data,
                false,
                true,
            )
            .map_err(DataLocationError::Internal)?;
            let source_db = source_data.join("kedai.db");
            if source_db.is_file() {
                snapshot_database(&source_db, &target_data.join("kedai.db"))
                    .map_err(|e| DataLocationError::Internal(format!("数据库迁移失败: {e}")))?;
                relocate_snapshot_cards(&target_data, &target_data, false)
                    .map_err(DataLocationError::Internal)?;
            }
            migrated = true;
        }

        // DATA-LOC-3:归档单独按 `imports_dir` 搬进新根的有效归档目录。
        // 归档名是用户原文件名，不适用数据库、日志与备份残留过滤。
        let target_imports = root.join(IMPORTS_DIR_NAME);
        if source_imports.is_dir() && source_imports != target_imports {
            copy_tree_inner(&source_imports, &target_imports, false, false, true, false)
                .map_err(DataLocationError::Internal)?;
            migrated = true;
        }

        let target_images = root.join(OUTPUTS_DIR_NAME).join("images");
        if source_images.is_dir() && source_images != target_images {
            copy_tree(&source_images, &target_images, false)
                .map_err(DataLocationError::Internal)?;
            migrated = true;
        }

        let mut pointer = DataLocationPointer::new(root.to_path_buf());
        pointer.chosen_at = chrono::Local::now().to_rfc3339();
        if source_data != target_data {
            pointer.migrated_from.push(source_data.clone());
        }
        if let Some(copy) = &mut extensions {
            copy.install(&target_private)
                .map_err(DataLocationError::Internal)?;
        }
        self.write_pointer(&pointer)
            .map_err(DataLocationError::Internal)?;
        if let Some(copy) = &mut extensions {
            copy.committed = true;
        }

        // 指针提交后才标记旧根；失败重试仍以原根为权威。
        if source_data.is_dir() && source_data != target_data {
            if let Err(error) = data_location::write_migrated_marker(&source_data, root) {
                tracing::warn!(%error, "数据位置已提交，旧目录迁移标记写入失败");
            }
        }

        moving.commit();

        Ok(ApplyOutcome {
            root: root_text,
            migrated,
            restart_required: true,
        })
    }

    fn write_pointer(&self, pointer: &DataLocationPointer) -> Result<(), String> {
        match &self.pointer_path {
            Some(path) => data_location::write_pointer_to(path, pointer),
            None => {
                data_location::write_pointer(pointer)?;
                Ok(())
            }
        }
    }
}

/// 仅供设备内同库搬家。先在目标盘独立暂存，指针提交前任何失败都保留原根。
struct PrivateCopy {
    path: PathBuf,
    committed: bool,
    replace_empty: bool,
}

impl PrivateCopy {
    fn stage(source: &Path, target: &Path) -> Result<Option<Self>, String> {
        if source == target || !source.try_exists().map_err(|_| "无法确认原插件目录。")? {
            return Ok(None);
        }
        let parent = target.parent().ok_or("插件私有目录缺少父目录。")?;
        let from = source.canonicalize().map_err(|_| "无法读取原插件目录。")?;
        if parent
            .canonicalize()
            .map_err(|_| "无法确认插件目标路径。")?
            .starts_with(&from)
        {
            return Err("目标不能位于原插件目录内。".into());
        }
        let path = parent.join(format!(".mori-extension-move-{}", uuid::Uuid::new_v4()));
        Self::new_dir(&path)?;
        let staged = Self {
            path,
            committed: false,
            replace_empty: false,
        };
        Self::copy(source, &staged.path)?;
        Ok(Some(staged))
    }

    fn new_dir(path: &Path) -> Result<(), String> {
        crate::utils::fs_atomic::create_private_dir(path)
            .map_err(|e| format!("不能建立插件私有目录：{e}"))
    }

    fn copy(source: &Path, target: &Path) -> Result<(), String> {
        for entry in fs::read_dir(source).map_err(|_| "不能读取原插件目录。")? {
            let entry = entry.map_err(|_| "不能读取插件目录项。")?;
            let kind = entry.file_type().map_err(|_| "不能确认插件文件类型。")?;
            let dest = target.join(entry.file_name());
            if kind.is_dir() {
                Self::new_dir(&dest)?;
                Self::copy(&entry.path(), &dest)?;
            } else if kind.is_file() {
                let bytes = entry.metadata().map_err(|_| "不能检查插件文件。")?.len();
                if fs::copy(entry.path(), &dest).map_err(|_| "不能复制插件文件。")? != bytes
                {
                    return Err("插件文件复制不完整，未切换资料库。".into());
                }
            } else {
                return Err("插件私有目录存在链接或特殊文件，未切换资料库。".into());
            }
        }
        Ok(())
    }

    fn install(&mut self, target: &Path) -> Result<(), String> {
        let existed = target.try_exists().map_err(|_| "不能检查目标插件目录。")?;
        if existed {
            if !target.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                return Err("目标插件位置不是文件夹。".into());
            }
            fs::remove_dir(target).map_err(|_| "目标插件目录已发生变化。")?;
        }
        if fs::rename(&self.path, target).is_err() {
            if existed {
                let _ = Self::new_dir(target);
            }
            return Err("无法启用插件副本，原资料保留。".into());
        }
        self.path = target.to_path_buf();
        self.replace_empty = existed;
        Ok(())
    }
}

impl Drop for PrivateCopy {
    fn drop(&mut self) {
        if !self.committed {
            if let Err(e) = fs::remove_dir_all(&self.path) {
                tracing::warn!(error=%e, "插件迁移未提交，未能清理暂存副本");
            } else if self.replace_empty {
                let _ = Self::new_dir(&self.path);
            }
        }
    }
}

/// 系统选择器只写入独立的私有目录。原生层生成的标识不能用作任意文件路径。
#[cfg(any(target_os = "android", test))]
pub fn android_library_path(base: &Path, id: &str) -> Result<PathBuf, String> {
    if id == "private" {
        let path = base.join("data");
        return match path.symlink_metadata() {
            Ok(m) if m.is_dir() => Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(path),
            _ => Err("应用内资料路径不可用。".into()),
        };
    }
    if !uuid::Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == id) {
        return Err("应用内资料库标识无效。".into());
    }
    let mut path = base.to_path_buf();
    for component in ["libraries", id, "data"] {
        path.push(component);
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("应用内资料目录不可用，请从原库重新导入。".into());
        }
    }
    if !path
        .join("kedai.db")
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return Err("应用内资料库不可用，请从原库重新导入。".into());
    }
    Ok(path)
}

/// 只接收尚未启用的私有副本。整库导入需重新授权脚本，不改变原地升级已有的授权。
#[cfg(any(target_os = "android", test))]
pub fn prepare_android_copy(base: &Path, id: &str) -> Result<PathBuf, String> {
    use rusqlite::{Connection, OpenFlags};
    if id == "private" {
        return Err("必须先复制外部资料。".into());
    }
    let data = android_library_path(base, id)?;
    if [
        "web-patches",
        ".mori-restore",
        ".mori-restore-new",
        config::LIBRARY_SCOPE_FILE,
        config::EXTENSION_PRIVATE_NAME,
        "plugins",
    ]
    .iter()
    .any(|d| data.join(d).try_exists().unwrap_or(true))
    {
        return Err("导入目录含程序补丁或旧恢复状态。".into());
    }
    let invalid = |_: rusqlite::Error| "无法完整读取旧版资料库。".to_owned();
    let db = Connection::open_with_flags(data.join("kedai.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(invalid)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(invalid)?;
    let valid: bool = db
        .query_row(
            "SELECT (SELECT user_version FROM pragma_user_version)=?1
             AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
             AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
             AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='trigger'
                            AND lower(tbl_name) IN ('characters','script_authorizations','backfill_meta'))
             AND (SELECT count(*) FROM sqlite_schema WHERE type='table'
                  AND name IN ('characters','sessions','messages'))=3",
            [crate::models::db::SCHEMA_VERSION],
            |r| r.get(0),
        )
        .map_err(invalid)?;
    if !valid {
        return Err("旧版资料库结构或完整性校验未通过。".into());
    }
    drop(db);
    prepare_imported_library_copy(&data, &data)?;
    Ok(data)
}

/// 外部导入的副本需要重新授权。原资料库原位搬迁不经此入口。
pub fn prepare_imported_library_copy(data: &Path, destination: &Path) -> Result<(), String> {
    relocate_snapshot_cards(data, destination, true)
}

/// 只改写已复制的数据库。核对暂存目录的实物，写入最终启用的位置。
fn relocate_snapshot_cards(
    data: &Path,
    destination: &Path,
    reset_trust: bool,
) -> Result<(), String> {
    use rusqlite::{Connection, OpenFlags};
    let invalid = |_: rusqlite::Error| "无法校验或更新迁移后的角色资料，未切换资料库。".to_string();
    let mut db =
        Connection::open_with_flags(data.join("kedai.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(invalid)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(invalid)?;
    let version: i32 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(invalid)?;
    if version > crate::models::db::SCHEMA_VERSION {
        return Err("资料库由更新版本写入，请升级后再迁移。".into());
    }
    let has_trigger: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='trigger' AND
            lower(tbl_name) IN ('characters','script_authorizations','backfill_meta'))",
            [],
            |row| row.get(0),
        )
        .map_err(invalid)?;
    if has_trigger {
        return Err("角色资料结构不符，未切换资料库。".into());
    }
    let check: String = db
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(invalid)?;
    if check != "ok" {
        return Err("迁移后的数据库校验失败，未切换资料库。".into());
    }
    let cards: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='characters')",
            [],
            |row| row.get(0),
        )
        .map_err(invalid)?;
    let tx = db.transaction().map_err(invalid)?;
    if reset_trust {
        let grants: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND lower(name)='script_authorizations')",
            [], |row| row.get(0),
        ).map_err(invalid)?;
        if grants {
            tx.execute("DELETE FROM script_authorizations", [])
                .map_err(invalid)?;
        }
    }
    if !cards {
        return tx.commit().map_err(invalid);
    }
    let references = {
        let mut query = tx
            .prepare("SELECT id,file_path,avatar_path FROM characters")
            .map_err(invalid)?;
        let rows = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(invalid)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(invalid)?
    };
    let mut imported_ids = Vec::new();
    for (id, file, avatar) in references {
        let relocate = |stored: &str, dir: &str| -> Result<String, String> {
            if stored.is_empty() {
                return Ok(String::new());
            }
            super::character_service::resolve_existing_file(data, dir, stored)
                .and_then(|p| p.file_name().map(|name| destination.join(dir).join(name)))
                .and_then(|p| p.into_os_string().into_string().ok())
                .ok_or_else(|| "角色卡或头像文件缺失，未切换资料库。请先核对原库文件。".to_string())
        };
        let card = relocate(&file, "characters")?;
        let image = avatar
            .as_deref()
            .map(|p| relocate(p, "avatars"))
            .transpose()?;
        tx.execute(
            "UPDATE characters SET file_path=?1,avatar_path=?2 WHERE id=?3",
            rusqlite::params![card, image, id],
        )
        .map_err(invalid)?;
        if reset_trust {
            imported_ids.push(id);
        }
    }
    crate::migration::reset_imported_script_trust(&tx, &imported_ids)?;
    tx.commit().map_err(invalid)
}

/// 递归复制;跳过数据库文件/WAL/SHM/日志/备份残留/迁移标记/符号链接。
/// `skip_images` 用于旧布局(data 内含 images):图像要搬到 outputs/images,不能留在 data。
fn copy_tree(source: &Path, target: &Path, skip_images: bool) -> Result<u64, String> {
    copy_tree_inner(source, target, skip_images, false, false, false)
}

fn copy_tree_inner(
    source: &Path,
    target: &Path,
    skip_images: bool,
    skip_imports: bool,
    archive_files: bool,
    data_root: bool,
) -> Result<u64, String> {
    if !source.is_dir() {
        return Ok(0);
    }
    fs::create_dir_all(target).map_err(|e| format!("创建目录 {} 失败: {e}", target.display()))?;
    let entries =
        fs::read_dir(source).map_err(|e| format!("读取目录 {} 失败: {e}", source.display()))?;
    let mut copied = 0u64;
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取待迁移目录条目失败: {e}"))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("读取待迁移文件类型失败: {e}"))?;
        // 不跟随符号链接/junction:既防循环,也避免把链接指向的外部数据复制进来
        if file_type.is_symlink() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "无法识别待迁移文件名，已停止迁移")?;
        // 运行程序和待生效的恢复指令不属于资料。仅排除资料根，导入归档内允许同名文件。
        if (data_root
            && (name.eq_ignore_ascii_case("web-patches")
                || name.eq_ignore_ascii_case(".mori-restore")
                || name.eq_ignore_ascii_case(".mori-restore-new")
                || name.eq_ignore_ascii_case(config::EXTENSION_PRIVATE_NAME)))
            || (!archive_files
                && (name == "kedai.db"
                    || name.ends_with("-wal")
                    || name.ends_with("-shm")
                    || name.ends_with(".log")
                    || name.contains(".bak-")
                    || name.starts_with(".verify")
                    || name == MIGRATED_MARKER))
            || (skip_images && name == "images")
            || (skip_imports && name == "imports")
        {
            continue;
        }
        let from = entry.path();
        let to = target.join(&name);
        if file_type.is_dir() {
            copied += copy_tree_inner(&from, &to, false, false, archive_files, false)?;
        } else {
            fs::copy(&from, &to)
                .map_err(|e| format!("复制 {} → {} 失败: {e}", from.display(), to.display()))?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// 验证目录能承载 SQLite(建库 + WAL + 读写)。
///
/// 使用可丢弃的目录做离线预检。
/// - 不存在:建一个空库并执行 WAL/CREATE/DROP,然后删除(不污染真实数据);
/// - 已存在:只读打开并验证可读,不删除、不迁移;打不开/损坏则报错。
#[cfg(test)]
fn probe_sqlite_support(data_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
    let db = data_dir.join("kedai.db");
    if db.exists() {
        let conn =
            rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| format!("已有数据库无法打开: {e}"))?;
        conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |_| Ok(()))
            .map_err(|e| format!("已有数据库无法读取: {e}"))?;
        return Ok(());
    }
    let result = (|| -> Result<(), String> {
        let conn = rusqlite::Connection::open(&db)
            .map_err(|e| format!("SQLite 无法在目标目录建库: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE probe (id INTEGER PRIMARY KEY, value TEXT);
             INSERT INTO probe(value) VALUES ('ok');
             DROP TABLE probe;",
        )
        .map_err(|e| format!("SQLite 探针执行失败: {e}"))?;
        Ok(())
    })();
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{}", db.display(), suffix));
    }
    result
}

/// 目标盘里「认得出是用户数据」的判据集合（DATA-LOC-2）。
///
/// 返回 `Some(说明)` 表示**不能覆盖**；`None` 表示可以按空壳处理。
///
/// 取舍是「认不出就拒绝」：迁移会整盘覆盖且不可逆，误拒只让用户换个空盘，
/// 误放则丢失目标盘数据。这比 `config::dir_has_user_data` 更宽——后者只认
/// 设置 / 非内置角色 / 会话，会把「只有已完成任务」的库当成空壳。
fn describe_target_root_user_data(root: &Path) -> Result<Option<String>, String> {
    for (dir, label) in [
        (IMPORTS_DIR_NAME, "导入归档目录非空"),
        (OUTPUTS_DIR_NAME, "产物目录非空"),
        ("task-records", "旧版记录目录非空"),
    ] {
        let path = root.join(dir);
        if path.is_dir() && dir_has_any_entry(&path) {
            return Ok(Some(label.to_string()));
        }
    }
    describe_target_user_data(&root.join(DATA_DIR_NAME))
}

fn describe_target_user_data(target_data: &Path) -> Result<Option<String>, String> {
    if !target_data.is_dir() {
        return Ok(None);
    }
    if target_data.join("settings.json").is_file() {
        return Ok(Some("已有设置文件".to_string()));
    }

    // 库内任何一张有记录的用户表都算。用 `sqlite_master` 先确认表存在，
    // 避免「全新库没这张表」被当成读库失败。
    let db = target_data.join("kedai.db");
    if db.is_file() {
        let conn =
            rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| format!("打开目标数据库检查用户数据失败: {e}"))?;
        // 这些表只要有行就是用户数据（含任务历史、附件记录、导入台账、世界书等）。
        // 刻意不含 `global_usage` / `llm_requests` 这类纯计数器与遥测。
        const USER_TABLES: &[(&str, &str)] = &[
            ("characters", "已有角色(含非内置)"),
            ("sessions", "已有会话"),
            ("messages", "已有聊天消息"),
            ("tasks", "已有任务历史"),
            ("task_messages", "已有任务消息"),
            ("task_events", "已有任务事件"),
            ("task_attachments", "已有任务附件记录"),
            ("task_file_changes", "已有文件变更记录"),
            ("world_books", "已有世界书"),
            ("skills", "已有技能"),
            ("quick_replies", "已有快捷回复"),
            ("memory_entries", "已有记忆条目"),
            ("agent_sessions", "已有 Agent 会话"),
        ];
        for (table, label) in USER_TABLES {
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                    [table],
                    |row| row.get(0),
                )
                .map_err(|e| format!("无法核对目标资料库结构: {e}"))?;
            if !exists {
                continue;
            }
            let has_rows: bool = conn
                .query_row(
                    &format!("SELECT EXISTS(SELECT 1 FROM {table})"),
                    [],
                    |row| row.get(0),
                )
                .map_err(|e| format!("无法核对目标资料库记录: {e}"))?;
            if has_rows {
                return Ok(Some((*label).to_string()));
            }
        }
    }

    // 目录里的用户文件（导入归档、产物、任务记录、角色卡目录）。
    for (dir, label) in [
        ("imports", "导入归档目录非空"),
        ("characters", "角色卡目录非空"),
        ("avatars", "头像目录非空"),
        ("outputs", "产物目录非空"),
        ("task-records", "任务记录目录非空"),
    ] {
        let path = target_data.join(dir);
        if path.is_dir() && dir_has_any_entry(&path) {
            return Ok(Some(label.to_string()));
        }
    }

    Ok(None)
}

/// 目录是否含任意条目（不递归）。
fn dir_has_any_entry(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut iter) => iter.next().is_some(),
        Err(_) => true,
    }
}

#[cfg(test)]
#[path = "data_location_service_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "data_location_service_audit_tests.rs"]
mod audit_regressions;
