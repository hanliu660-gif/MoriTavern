//! 只保存私有插件资料。与酒馆主库、资料备份和同步包分离。
//! 每个操作有独立连接。运行脚本前读取快照，运行后在新事务中核对代次和启用状态。
use super::*;
use rusqlite::{params, Connection, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{
    collections::HashSet,
    fs,
    path::Path,
    sync::{Mutex, OnceLock},
    time::Duration,
};

const KEY: &[&str] = &["libraryId", "id", "revision"];
const NOT_INSTALLED: &str = "插件未安装。";

#[cfg(test)]
#[path = "database_tests.rs"]
mod tests;

impl From<rusqlite::Error> for Failure {
    fn from(err: rusqlite::Error) -> Self {
        if matches!(
            err.sqlite_error_code(),
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
        ) {
            busy()
        } else {
            disk()
        }
    }
}
fn serial() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn stored(data: String) -> Result<Value> {
    parse_unique(data.as_bytes()).map_err(|_| disk())
}
fn valid_entry(md: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if md.nlink() != 1 {
            return false;
        }
    }
    md.is_file() && !md.permissions().readonly()
}
fn private_root(root: &Path) -> Result<()> {
    if !root.is_absolute() || root.parent().is_none() {
        return Err(disk());
    }
    if let Err(e) = crate::utils::fs_atomic::create_private_dir(root) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(disk());
        }
    }
    let md = root.symlink_metadata().map_err(|_| disk())?;
    if !md.is_dir() || md.permissions().readonly() {
        return Err(disk());
    }
    for name in [
        "library.sqlite3",
        "library.sqlite3-wal",
        "library.sqlite3-shm",
        "library.sqlite3-journal",
    ] {
        match root.join(name).symlink_metadata() {
            Ok(m) if valid_entry(&m) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(disk()),
        }
    }
    Ok(())
}
fn open(root: &Path) -> Result<Connection> {
    private_root(root)?;
    // Android 等平台的上层应用目录可能带兼容别名。最终私有目录和数据库本身仍禁止链接。
    #[cfg(unix)]
    let root = root.canonicalize().map_err(|_| disk())?;
    let path = root.join("library.sqlite3");
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Err(e) = options.open(&path) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(disk());
        }
    }
    let mut db = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_millis(1200))?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;",
    )?;
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == 0 {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if current == 0 {
            let occupied: bool =
                tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master)", [], |r| {
                    r.get(0)
                })?;
            if occupied {
                return Err(disk());
            }
            tx.execute_batch("CREATE TABLE library(singleton INTEGER PRIMARY KEY CHECK(singleton=1),id TEXT NOT NULL,safe INTEGER NOT NULL);
                CREATE TABLE plugins(id TEXT PRIMARY KEY NOT NULL,info TEXT NOT NULL,storage TEXT NOT NULL,
                    current BLOB,previous BLOB,previous_digest TEXT,epoch INTEGER NOT NULL DEFAULT 0);
                PRAGMA user_version=1;")?;
            tx.execute("INSERT INTO library VALUES(1,?1,0)", [serial()])?;
        } else if current != 1 {
            return Err(disk());
        }
        tx.commit()?;
    } else if version != 1 {
        return Err(issue(
            StatusCode::CONFLICT,
            "该插件库使用了更新的格式，请升级森屿。",
        ));
    }
    Ok(db)
}

fn status(db: &Connection) -> Result<(String, bool)> {
    let (id, safe): (String, bool) =
        db.query_row("SELECT id,safe FROM library WHERE singleton=1", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(disk());
    }
    Ok((id, safe))
}
fn scope(db: &Connection, req: &Value) -> Result<bool> {
    let (id, safe) = status(db)?;
    if req["libraryId"] != id {
        return Err(stale());
    }
    Ok(safe)
}

fn entries(db: &Connection) -> Result<Vec<(String, Value, bool)>> {
    let mut query =
        db.prepare("SELECT id,info,current IS NOT NULL FROM plugins ORDER BY id LIMIT 129")?;
    let mut rows = query.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let info = stored(row.get(1)?)?;
        if info["manifest"]["id"] != id || !info["revision"].is_string() || out.len() >= 128 {
            return Err(disk());
        }
        out.push((id, info, row.get(2)?));
    }
    Ok(out)
}
fn library(db: &Connection) -> Result<Value> {
    let (library_id, safe_mode) = status(db)?;
    let mut items = Vec::new();
    let mut retained = Vec::new();
    for (id, info, installed) in entries(db)? {
        if installed {
            items.push(info);
        } else {
            retained.push(json!({"id":id,"revision":info["revision"]}));
        }
    }
    Ok(json!({"libraryId":library_id,"safeMode":safe_mode,"items":items,"retained":retained}))
}

struct Row {
    info: Value,
    storage: Value,
    installed: bool,
    epoch: i64,
}
fn find(db: &Connection, id: &str) -> Result<Option<Row>> {
    let row = db
        .query_row(
            "SELECT info,storage,current IS NOT NULL,epoch FROM plugins WHERE id=?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((raw, data, installed, epoch)) = row else {
        return Ok(None);
    };
    let info = stored(raw)?;
    let storage = stored(data)?;
    if info["manifest"]["id"] != id
        || !info["revision"].is_string()
        || !info["enabled"].is_boolean()
    {
        return Err(disk());
    }
    policy::storage(&storage).map_err(|_| disk())?;
    Ok(Some(Row {
        info,
        storage,
        installed,
        epoch,
    }))
}

fn entry(db: &Connection, req: &Value, allow_retained: bool) -> Result<Row> {
    let id = manifest::id(&req["id"])?;
    let row = find(db, id)?.ok_or_else(|| issue(StatusCode::NOT_FOUND, NOT_INSTALLED))?;
    if row.info["revision"] != req["revision"] {
        return Err(stale());
    }
    if !row.installed && !allow_retained {
        return Err(issue(StatusCode::NOT_FOUND, NOT_INSTALLED));
    }
    Ok(row)
}

fn archive(db: &Connection, id: &str, previous: bool) -> Result<Vec<u8>> {
    let column = if previous { "previous" } else { "current" };
    // column 的来源只可能是上方两个常量，包长在读取 BLOB 之前检查。
    let sql =
        format!("SELECT {column} FROM plugins WHERE id=?1 AND length({column}) BETWEEN 1 AND ?2");
    Ok(db.query_row(&sql, params![id, package::ZIP_LIMIT as i64], |r| r.get(0))?)
}
fn load(db: &Connection, id: &str, info: &Value) -> Result<package::Package> {
    let data = archive(db, id, false)?;
    let package = package::from_zip(&data)?;
    if info["digest"] != package.digest || info["manifest"] != package.mf {
        return Err(disk());
    }
    Ok(package)
}
fn save_info(db: &Connection, id: &str, info: &Value) -> Result<()> {
    if db.execute(
        "UPDATE plugins SET info=?1 WHERE id=?2",
        params![info.to_string(), id],
    )? != 1
    {
        return Err(stale());
    }
    Ok(())
}
fn off(info: &mut Value) {
    info["revision"] = json!(serial());
    info["enabled"] = json!(false);
}
fn safe_mode(db: &Connection, req: &Value, safe: bool) -> Result<Value> {
    fields(req, &["libraryId", "enabled", "expectedSafeMode"], &[])?;
    let enabled = boolean(&req["enabled"])?;
    if boolean(&req["expectedSafeMode"])? != safe {
        return Err(stale());
    }
    if enabled && !safe {
        for (id, mut info, installed) in entries(db)? {
            if installed {
                off(&mut info);
                save_info(db, &id, &info)?;
            }
        }
    }
    db.execute("UPDATE library SET safe=?1 WHERE singleton=1", [enabled])?;
    library(db)
}

fn info(p: &package::Package, old: &Value, previous: &Value) -> Result<Value> {
    Ok(
        json!({"manifest":p.mf,"digest":p.digest,"revision":serial(),"enabled":false,
      "previous":previous,"settings":manifest::migrate(&p.mf,old)?,"failures":0,"lastError":null}),
    )
}

fn install(db: &Connection, req: &Value, p: &package::Package, bytes: &[u8]) -> Result<Value> {
    scope(db, req)?;
    let id = manifest::id(&p.mf["id"])?;
    let prior = find(db, id)?;
    let expected = &req["expectedRevision"];
    let reuse = req
        .get("reuseData")
        .map(boolean)
        .transpose()?
        .unwrap_or(false);
    let (old, storage, previous) = match prior {
        Some(row) => {
            if !row.installed && !reuse {
                return Err(issue(
                    StatusCode::CONFLICT,
                    "此标识有保留数据，请确认是否复用",
                ));
            }
            if row.info["revision"] != *expected {
                return Err(stale());
            }
            if row.installed {
                if manifest::version(label(&p.mf["version"], 64)?)?
                    <= manifest::version(label(&row.info["manifest"]["version"], 64)?)?
                {
                    return Err(issue(StatusCode::CONFLICT, "升级版本必须高于当前版本。"));
                }
                let previous = archive(db, id, false)?;
                (row.info, row.storage, Some(previous))
            } else {
                (row.info, row.storage, None)
            }
        }
        None => {
            if !expected.is_null() || reuse {
                return Err(stale());
            }
            (Value::Null, json!({}), None)
        }
    };
    let (ids,active,size):(u32,u32,u32)=db.query_row(
        "SELECT count(*),count(current),coalesce(sum(coalesce(length(current),0)+coalesce(length(previous),0)),0)
         FROM plugins WHERE id<>?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if ids >= 128
        || active >= 64
        || size as u64 + bytes.len() as u64 + previous.as_ref().map_or(0, Vec::len) as u64
            > (128 * MIB) as u64
    {
        return Err(quota("插件库已达数量或容量上限，请先卸载或清理保留项。"));
    }
    let old_manifest = if previous.is_some() {
        &old["manifest"]
    } else {
        &Value::Null
    };
    let info = info(p, &old, old_manifest)?;
    let previous_digest = previous.as_ref().and_then(|_| old["digest"].as_str());
    db.execute("INSERT INTO plugins (id,info,storage,current,previous,previous_digest) VALUES(?1,?2,?3,?4,?5,?6)
        ON CONFLICT(id) DO UPDATE SET info=excluded.info,storage=excluded.storage,current=excluded.current,
        previous=excluded.previous,previous_digest=excluded.previous_digest,epoch=epoch+1",
        params![id,info.to_string(),storage.to_string(),bytes,previous,previous_digest])?;
    Ok(info)
}

fn is_theme(manifest: &Value) -> bool {
    manifest["types"]
        .as_array()
        .is_some_and(|types| types.iter().any(|t| t == "theme"))
}
fn mutate(db: &Connection, op: Operation, v: &Value, safe: bool) -> Result<Value> {
    use Operation::*;
    let extras: &[&str] = match op {
        Enable => &["permissions"],
        Settings => &["settings"],
        Uninstall => &["deleteData"],
        _ => &[],
    };
    fields(v, KEY, extras)?;
    let id = manifest::id(&v["id"])?;
    let row = entry(db, v, matches!(op, Uninstall | ExportData))?;
    let mut current = row.info;
    match op {
        Source => return Ok(load(db, id, &current)?.inspected()),
        ExportData => {
            return Ok(
                json!({"id":id,"version":current["manifest"]["version"],"settings":current["settings"],"storage":row.storage}),
            )
        }
        Uninstall => {
            if boolean(&v["deleteData"])? {
                db.execute("DELETE FROM plugins WHERE id=?1", [id])?;
            } else {
                if !row.installed {
                    return Err(stale());
                }
                off(&mut current);
                current["previous"] = Value::Null;
                current["lastError"] = Value::Null;
                db.execute(
                    "UPDATE plugins SET current=NULL,previous=NULL,previous_digest=NULL,info=?1 WHERE id=?2",
                    params![current.to_string(), id],
                )?;
            }
            return Ok(json!({"ok":true}));
        }
        Enable => {
            if safe {
                return Err(forbid("安全模式下不能启用插件。"));
            }
            let grants = unique_strings(&v["permissions"], 32)?;
            let declared = unique_strings(&current["manifest"]["permissions"], 32)?;
            if grants.len() != declared.len() || declared.iter().any(|cap| !grants.contains(cap)) {
                return Err(forbid("请逐项核对插件声明的能力并重新确认。"));
            }
            if is_theme(&current["manifest"])
                && entries(db)?.iter().any(|(other, info, installed)| {
                    *installed
                        && other != id
                        && info["enabled"] == true
                        && is_theme(&info["manifest"])
                })
            {
                return Err(issue(StatusCode::CONFLICT, "请先停用当前启用的插件主题。"));
            }
            load(db, id, &current)?;
            current["enabled"] = json!(true);
            current["failures"] = json!(0);
            current["lastError"] = Value::Null;
        }
        Disable => current["enabled"] = json!(false),
        Settings => {
            needed(&current["manifest"], "settings")?;
            manifest::check_settings(&current["manifest"], &v["settings"])?;
            current["settings"] = v["settings"].clone();
        }
        Rollback => {
            if current["previous"].is_null() {
                return Err(issue(StatusCode::CONFLICT, "没有可回退的上一版本。"));
            }
            let bytes = archive(db, id, true)?;
            let package = package::from_zip(&bytes)?;
            let digest: String = db.query_row(
                "SELECT previous_digest FROM plugins WHERE id=?1",
                [id],
                |row| row.get(0),
            )?;
            if package.mf != current["previous"]
                || package.mf["id"] != id
                || package.digest != digest
            {
                return Err(disk());
            }
            package.check_syntax()?;
            current = info(&package, &current, &Value::Null)?;
            db.execute(
                "UPDATE plugins SET current=previous,previous=NULL,previous_digest=NULL WHERE id=?1",
                [id],
            )?;
        }
        _ => return Err(bad("不支持的插件操作。")),
    }
    current["revision"] = json!(serial());
    save_info(db, id, &current)?;
    Ok(current)
}

static RUNNING: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();
struct Running((String, String));
impl Running {
    fn acquire(library: &str, id: &str) -> Result<Self> {
        let key = (library.to_owned(), id.to_owned());
        let mut set = RUNNING
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !set.insert(key.clone()) {
            return Err(busy());
        }
        Ok(Self(key))
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if let Some(set) = RUNNING.get() {
            set.lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&self.0);
        }
    }
}

struct Execution {
    _guard: Running,
    package: package::Package,
    input: runtime::Input,
    epoch: i64,
}
fn begin(db: &Connection, v: &Value) -> Result<Execution> {
    fields(v, &["libraryId", "id", "revision", "event", "context"], &[])?;
    let id = manifest::id(&v["id"])?;
    let safe = scope(db, v)?;
    let row = entry(db, v, false)?;
    if safe || row.info["enabled"] != true {
        return Err(forbid("插件已停用，请在扩展管理检查授权。"));
    }
    let guard = Running::acquire(label(&v["libraryId"], 64)?, id)?;
    let package = load(db, id, &row.info)?;
    let input = runtime::prepare(&package, v, &row.info["settings"], &row.storage, false)?;
    Ok(Execution {
        _guard: guard,
        package,
        input,
        epoch: row.epoch,
    })
}

fn finish(db: &mut Connection, v: &Value, epoch: i64, result: Result<Value>) -> Result<Value> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = manifest::id(&v["id"])?;
    let safe = scope(&tx, v)?;
    let mut row = entry(&tx, v, false)?;
    if safe || row.info["enabled"] != true || row.epoch != epoch {
        return Err(stale());
    }
    let outcome = match result {
        Ok(answer) => {
            // 只有完整校验后的回执才可提交。授权变化、其他进程写入、卸载等都会让当前结果失效。
            if capability(&row.info["manifest"], "storage") && row.storage != answer["storage"] {
                tx.execute(
                    "UPDATE plugins SET storage=?1,epoch=epoch+1 WHERE id=?2",
                    params![answer["storage"].to_string(), id],
                )?;
            }
            if row.info["failures"] != 0 {
                row.info["failures"] = json!(0);
                row.info["lastError"] = Value::Null;
                save_info(&tx, id, &row.info)?;
            }
            Ok(answer)
        }
        Err(mut error) => {
            if error.status == StatusCode::TOO_MANY_REQUESTS {
                return Err(error);
            }
            let count = row.info["failures"]
                .as_u64()
                .unwrap_or_default()
                .saturating_add(1);
            if count >= 3 {
                off(&mut row.info);
                error
                    .message
                    .push_str("已连续失败 3 次，已停用，请检查后重新启用。");
            }
            row.info["failures"] = json!(count);
            row.info["lastError"] = json!(error.message);
            tx.execute("UPDATE plugins SET epoch=epoch+1 WHERE id=?1", [id])?;
            save_info(&tx, id, &row.info)?;
            Err(error)
        }
    };
    tx.commit()?;
    outcome
}
pub(super) fn handle(op: Operation, root: &Path, req: &Value) -> Result<Value> {
    use Operation::*;
    let mut db = open(root)?;
    if op == Run {
        let snapshot = db.transaction()?;
        let job = begin(&snapshot, req)?;
        snapshot.commit()?;
        let outcome = runtime::execute(&job.package, job.input, label(&req["revision"], 64)?);
        return finish(&mut db, req, job.epoch, outcome);
    }
    if op == Install {
        fields(
            req,
            &["libraryId", "archive", "digest", "expectedRevision"],
            &["reuseData"],
        )?;
        scope(&db, req)?;
        let bytes = decode(&req["archive"], package::ZIP_LIMIT)?;
        let p = package::from_zip(&bytes)?;
        require(
            req["digest"] == p.digest,
            "插件文件与刚才检查的内容不一致，请重新检查。",
        )?;
        p.check_syntax()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let installed = install(&tx, req, &p, &bytes)?;
        tx.commit()?;
        return Ok(installed);
    }
    let behavior = if matches!(op, Library | Source | ExportData) {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    };
    let tx = db.transaction_with_behavior(behavior)?;
    let result = if op == Library {
        library(&tx)?
    } else {
        let safe = scope(&tx, req)?;
        if op == SafeMode {
            safe_mode(&tx, req, safe)?
        } else {
            mutate(&tx, op, req, safe)?
        }
    };
    tx.commit()?;
    Ok(result)
}
