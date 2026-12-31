use super::*;
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM},
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OpenFlags};
use std::num::NonZeroU32;
const MAGIC: &[u8; 8] = b"MORILIB1";
const HEADER: usize = 36;
const BAD_PASS: &str = "口令不正确或备份文件已损坏。";
const MISSING: &str = "角色卡或头像文件缺失，无法创建或恢复完整备份。";

#[derive(Serialize, Deserialize)]
pub(super) struct Report {
    pub(super) created: i64,
    pub(super) characters: i64,
    pub(super) sessions: i64,
    pub(super) messages: i64,
    pub(super) files: usize,
    pub(super) bytes: usize,
}

pub(super) struct Stage {
    pub(super) dir: Scratch,
    pub(super) report: Report,
}

fn key(pass: &[u8], salt: &[u8]) -> Result<LessSafeKey> {
    if !(10..=512).contains(&pass.len()) {
        return Err("请输入至少 10 个字符的备份口令。");
    }
    let mut raw = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).ok_or(INVALID)?,
        salt,
        pass,
        &mut raw,
    );
    let key = UnboundKey::new(&AES_256_GCM, &raw).map_err(|_| INVALID)?;
    raw.fill(0);
    Ok(LessSafeKey::new(key))
}

// 精确核对数据库结构、外键和卡片文件。还原时把旧机绝对路径改为目标库的路径。
fn inspect(db: &Path, assets: &Path, relocate: Option<&Path>) -> Result<(i64, i64, i64)> {
    // 这里仅接收新建的快照或解包暂存库。脚本内容可备份，执行授权必须由目标设备重新授予。
    if relocate.is_none() && db == assets.join(DB) {
        return Err(INVALID);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
    let mut c = Connection::open_with_flags(db, flags).map_err(|_| INVALID)?;
    c.execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(|_| INVALID)?;
    let ok: bool = c
        .query_row(
            "SELECT (SELECT user_version FROM pragma_user_version)=?1
         AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
         AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
         AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='trigger'
             AND lower(tbl_name) IN ('characters','script_authorizations','backfill_meta'))",
            [crate::models::db::SCHEMA_VERSION],
            |r| r.get(0),
        )
        .map_err(|_| INVALID)?;
    if !ok {
        return Err(INVALID);
    }
    let counts=c.query_row("SELECT (SELECT count(*) FROM characters),(SELECT count(*) FROM sessions),(SELECT count(*) FROM messages)",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(|_|INVALID)?;
    let mut rows = c
        .prepare("SELECT id,file_path,avatar_path FROM characters")
        .map_err(|_| INVALID)?;
    let cards = rows
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|_| INVALID)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| INVALID)?;
    drop(rows);
    let tx = c.transaction().map_err(|_| INVALID)?;
    let mut restored_ids = Vec::new();
    for (id, file, avatar) in cards {
        let rebase = |p: &str, folder: &str| -> Result<String> {
            if p.is_empty() {
                return Ok(String::new());
            }
            let file = p.rsplit(['/', '\\']).next().ok_or(MISSING)?;
            if !allowed(file)
                || !assets
                    .join(folder)
                    .join(file)
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file())
            {
                return Err(MISSING);
            }
            Ok(relocate
                .unwrap_or(assets)
                .join(folder)
                .join(file)
                .to_string_lossy()
                .into_owned())
        };
        let card = rebase(&file, "characters")?;
        let image = avatar
            .as_deref()
            .map(|p| rebase(p, "avatars"))
            .transpose()?;
        if relocate.is_some() {
            tx.execute(
                "UPDATE characters SET file_path=?1,avatar_path=?2 WHERE id=?3",
                rusqlite::params![card, image, id],
            )
            .map_err(|_| INVALID)?;
            restored_ids.push(id);
        }
    }
    tx.execute("DELETE FROM script_authorizations", [])
        .map_err(|_| INVALID)?;
    crate::migration::reset_imported_script_trust(&tx, &restored_ids).map_err(|_| INVALID)?;
    tx.commit().map_err(|_| INVALID)?;
    c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE;")
        .map_err(|_| INVALID)?;
    Ok(counts)
}

pub(super) fn create(root: &Path, pass: &[u8]) -> Result<Vec<u8>> {
    let temp = Scratch::new(root)?;
    create_in(root, pass, &temp)
}

// Android 的资料库可能在公共目录。调用方必须把 SQLite 快照放进应用私有缓存。
pub(super) fn create_in(root: &Path, pass: &[u8], temp: &Scratch) -> Result<Vec<u8>> {
    let mut names = Vec::new();
    walk(root, root, &mut names, true)?;
    let files = names
        .into_iter()
        .map(|name| {
            let path = root.join(&name);
            (name, path)
        })
        .collect();
    create_from(root, pass, temp, files)
}

#[cfg(any(not(target_os = "android"), test))]
pub(super) fn create_manual(c: &crate::config::AppConfig, pass: &[u8]) -> Result<Vec<u8>> {
    let files = manual::sources(c)?;
    let temp = Scratch::new(&c.data_dir)?;
    create_from(&c.data_dir, pass, &temp, files)
}

fn create_from(
    root: &Path,
    pass: &[u8],
    temp: &Scratch,
    mut files: Vec<(String, PathBuf)>,
) -> Result<Vec<u8>> {
    let db = temp.path().join(DB);
    if !root.join(DB).symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(INVALID);
    }
    crate::migration::snapshot_database(&root.join(DB), &db).map_err(|_| IO)?;
    if files.len() >= MAX_FILES {
        return Err(LARGE);
    }
    inspect(&db, root, None)?;
    files.insert(0, (DB.to_owned(), db));
    let mut buf = Vec::with_capacity(65536);
    buf.extend_from_slice(MAGIC);
    buf.resize(HEADER, 0);
    SystemRandom::new().fill(&mut buf[8..]).map_err(|_| IO)?;
    let cipher = key(pass, &buf[8..24])?;
    let nonce = Nonce::try_assume_unique_for_key(&buf[24..HEADER]).map_err(|_| IO)?;
    buf.extend_from_slice(&chrono::Utc::now().timestamp().to_le_bytes());
    buf.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for (name, src) in files {
        let bytes = read_file(&src, LIMIT.saturating_sub(buf.len() + name.len() + 24))?;
        buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
        buf.extend_from_slice(name.as_bytes());
        buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(&bytes);
        if buf.len() + 16 > LIMIT {
            return Err(LARGE);
        }
    }
    let (header, body) = buf.split_at_mut(HEADER);
    let tag = cipher
        .seal_in_place_separate_tag(nonce, Aad::from(&*header), body)
        .map_err(|_| IO)?;
    buf.extend_from_slice(tag.as_ref());
    Ok(buf)
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (p, rest) = input.split_at_checked(n).ok_or(INVALID)?;
    *input = rest;
    Ok(p)
}
fn length(data: &mut &[u8]) -> Result<usize> {
    Ok(u32::from_le_bytes(take(data, 4)?.try_into().map_err(|_| INVALID)?) as usize)
}

#[test]
fn restored_script_generations_change_each_time_without_touching_the_live_library() {
    let root = crate::utils::test_support::TempDataDir::new("restore-script-trust");
    let path = root.join(DB);
    let db = crate::models::db::Db::open(&path, &root).unwrap();
    db.write()
        .execute_batch(
            "INSERT INTO characters (id, name, chara_name, file_path, data_raw, created_at)
        VALUES ('c','c','c','','{}','time'), ('legacy','old','old','','{}','time');
        INSERT INTO script_authorizations VALUES ('c','same','time');
        INSERT INTO backfill_meta VALUES ('script-trust-v1:c','original');",
        )
        .unwrap();
    let snapshot = root.join("snapshot.db");
    crate::migration::snapshot_database(&path, &snapshot).unwrap();
    inspect(&snapshot, &root, None).unwrap();
    let mut generations = std::collections::HashSet::new();
    for i in 0..2 {
        let staged = root.join(format!("stage-{i}.db"));
        std::fs::copy(&snapshot, &staged).unwrap();
        inspect(&staged, &root, Some(&root)).unwrap();
        let copy = Connection::open(staged).unwrap();
        assert_eq!(
            copy.query_row("SELECT count(*) FROM script_authorizations", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        for key in ["script-trust-v1:c", "script-trust-v1:legacy"] {
            let generation = copy
                .query_row("SELECT value FROM backfill_meta WHERE key=?1", [key], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap();
            assert!(uuid::Uuid::parse_str(&generation).is_ok() && generations.insert(generation));
        }
    }
    assert_eq!(
        db.write()
            .query_row(
                "SELECT value FROM backfill_meta WHERE key='script-trust-v1:c'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "original"
    );
    assert_eq!(
        db.write()
            .query_row("SELECT count(*) FROM script_authorizations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

// 模拟旧版加密归档。构造器不走现版导出排除表，才能验证向前兼容导入。
#[test]
fn data_guard_old_archive_restores_library_but_not_its_program() {
    let root = crate::utils::test_support::TempDataDir::new("legacy-web-archive");
    let path = root.join(DB);
    let _db = crate::models::db::Db::open(&path, &root).unwrap();
    // 在线库的最新结构可能仍在 WAL，按旧版导出流程先制作完整快照。
    let snapshot = root.join("snapshot.db");
    crate::migration::snapshot_database(&path, &snapshot).unwrap();
    inspect(&snapshot, &root, None).unwrap();
    let pass = uuid::Uuid::new_v4().to_string();
    let mut buf = vec![0; HEADER];
    buf[..8].copy_from_slice(MAGIC);
    SystemRandom::new().fill(&mut buf[8..]).unwrap();
    let cipher = key(pass.as_bytes(), &buf[8..24]).unwrap();
    let nonce = Nonce::try_assume_unique_for_key(&buf[24..HEADER]).unwrap();
    buf.extend_from_slice(&chrono::Utc::now().timestamp().to_le_bytes());
    buf.extend_from_slice(&6u32.to_le_bytes());
    for (name, data) in [
        (DB, fs::read(snapshot).unwrap()),
        ("notes.txt", b"keep".to_vec()),
        ("web-patches/active/index.html", b"ignore".to_vec()),
        ("mori-extensions-v1/authorizations.json", b"ignore".to_vec()),
        ("plugins/vendor.js", b"ignore".to_vec()),
        ("web-patches/staging-123/index.html", b"ignore".to_vec()),
    ] {
        buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
        buf.extend_from_slice(name.as_bytes());
        buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
        buf.extend_from_slice(&data);
    }
    let (header, body) = buf.split_at_mut(HEADER);
    let tag = cipher
        .seal_in_place_separate_tag(nonce, Aad::from(&*header), body)
        .unwrap();
    buf.extend_from_slice(tag.as_ref());
    let restored = unpack(&root, &buf, pass.as_bytes()).unwrap();
    assert!(restored.dir.path().join("notes.txt").is_file());
    assert!(!restored.dir.path().join("web-patches").exists());
    assert!(!restored.dir.path().join("mori-extensions-v1").exists());
    assert!(!restored.dir.path().join("plugins").exists());
    assert_eq!(restored.report.files, 2);
}

pub(super) fn unpack(root: &Path, bytes: &[u8], pass: &[u8]) -> Result<Stage> {
    if bytes.len() > LIMIT {
        return Err(LARGE);
    }
    if bytes.len() < HEADER + 16 || !bytes.starts_with(MAGIC) {
        return Err("仅支持森屿第 1 版加密备份。旧版 JSON 请到导入导出中心恢复。");
    }
    let cipher = key(pass, &bytes[8..24])?;
    let nonce = Nonce::try_assume_unique_for_key(&bytes[24..HEADER]).map_err(|_| INVALID)?;
    let mut body = bytes[HEADER..].to_vec();
    let mut data: &[u8] = cipher
        .open_in_place(nonce, Aad::from(&bytes[..HEADER]), &mut body)
        .map_err(|_| BAD_PASS)?;
    let created = i64::from_le_bytes(take(&mut data, 8)?.try_into().map_err(|_| INVALID)?);
    let files = length(&mut data)?;
    if files == 0 || files > MAX_FILES || chrono::DateTime::from_timestamp(created, 0).is_none() {
        return Err(INVALID);
    }
    let dir = Scratch::new(root)?;
    let mut ignored = 0;
    for _ in 0..files {
        let n = length(&mut data)?;
        let name = std::str::from_utf8(take(&mut data, n)?).map_err(|_| INVALID)?;
        if !valid_relative_path(name) || name.matches('/').count() > 48 {
            return Err(INVALID);
        }
        let n = length(&mut data)?;
        let content = take(&mut data, n)?;
        // 旧版归档可能含现已卸载的补丁。校验并读取长度后跳过，不创建任何文件或目录。
        if program_file(name) {
            ignored += 1;
            continue;
        }
        if excluded(name) {
            return Err(INVALID);
        }
        let dest = dir.path().join(name);
        if name == "settings.json"
            && !serde_json::from_slice::<serde_json::Value>(content).is_ok_and(|v| v.is_object())
        {
            return Err(INVALID);
        }
        fs::create_dir_all(dest.parent().ok_or(INVALID)?).map_err(|_| IO)?;
        write_new(&dest, content)?;
    }
    if !data.is_empty() {
        return Err(INVALID);
    }
    let (characters, sessions, messages) = inspect(&dir.path().join(DB), dir.path(), Some(root))?;
    Ok(Stage {
        dir,
        report: Report {
            created,
            characters,
            sessions,
            messages,
            files: files - ignored,
            bytes: bytes.len(),
        },
    })
}
