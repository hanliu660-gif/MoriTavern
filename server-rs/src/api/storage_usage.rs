// 存储用量以文件字节和 SQLite 物理页统计。数据库剩余页、索引和日志归入其他。
use super::{app_state::AppState, db_err, json_body::JsonBody, validation};
use crate::{config::AppConfig, services::tts_service::CachePreview};
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, sync::Arc};

#[derive(Default, Serialize)]
struct Usage {
    characters: u64,
    sessions: u64,
    images: u64,
    character_bytes: u64,
    session_bytes: u64,
    image_bytes: u64,
    backup_bytes: u64,
    cache_bytes: u64,
    other_bytes: u64,
    candidates: CachePreview,
    partial: bool,
}

fn walk(r: &mut Usage, path: &Path, group: &str, depth: u8) {
    if depth > 48 {
        r.partial = true;
        return;
    }
    let Ok(items) = fs::read_dir(path) else {
        r.partial = true;
        return;
    };
    for item in items {
        let Ok(item) = item else {
            r.partial = true;
            continue;
        };
        let Ok(meta) = item.metadata() else {
            r.partial = true;
            continue;
        };
        let name = item.file_name();
        let name = name.to_string_lossy();
        if meta.is_symlink() {
            r.partial = true;
            continue;
        }
        if meta.is_dir() {
            walk(
                r,
                &item.path(),
                if group.is_empty() { &name } else { group },
                depth + 1,
            );
        } else if meta.is_file() {
            let n = meta.len();
            match group {
                ".mori-backups" => r.backup_bytes += n,
                "tts_cache" => r.cache_bytes += n,
                "avatars" | "images"
                    if name.rsplit_once('.').is_some_and(|(_, e)| {
                        matches!(
                            e.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "svg"
                        )
                    }) =>
                {
                    r.images += 1;
                    r.image_bytes += n;
                }
                "characters" => r.character_bytes += n,
                _ => r.other_bytes += n,
            }
        } else {
            r.partial = true;
        }
    }
}

fn measure(c: &AppConfig, db: &rusqlite::Connection) -> rusqlite::Result<Usage> {
    let mut r = Usage::default();
    walk(&mut r, &c.data_dir, "", 0);
    for (path, kind) in [(&c.images_dir, "images"), (&c.imports_dir, "imports")] {
        if !path.starts_with(&c.data_dir) && path.exists() {
            if path.is_symlink() {
                r.partial = true;
            } else {
                walk(&mut r, path, kind, 0);
            }
        }
    }
    (r.characters, r.sessions) = db.query_row(
        "SELECT (SELECT count(*) FROM characters), (SELECT count(*) FROM sessions)",
        [],
        |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64)),
    )?;
    let pages=db.query_row("SELECT coalesce(sum(CASE WHEN name='characters' THEN pgsize END),0), coalesce(sum(CASE WHEN name IN ('sessions','messages') THEN pgsize END),0) FROM dbstat WHERE name IN ('characters','sessions','messages')",[],|row| Ok((row.get::<_,i64>(0)? as u64,row.get::<_,i64>(1)? as u64)));
    match pages {
        Ok((a, b)) if a + b <= r.other_bytes => {
            r.character_bytes += a;
            r.session_bytes += b;
            r.other_bytes -= a + b;
        }
        _ => r.partial = true,
    }
    Ok(r)
}

pub(crate) async fn usage(State(state): State<Arc<AppState>>) -> Response {
    let s = state.clone();
    match state
        .db_call(move || -> Result<_, String> {
            let db = s.db.read()?;
            let mut r = measure(&s.config, &db).map_err(|_| "读取存储用量失败")?;
            let svc = s.tts.lock().unwrap_or_else(|e| e.into_inner());
            match svc.expired_preview() {
                Ok(v) => r.candidates = v,
                Err(_) => r.partial = true,
            }
            Ok(r)
        })
        .await
    {
        Ok(Ok(r)) => Json(r).into_response(),
        _ => db_err("读取存储用量失败"),
    }
}

#[derive(Deserialize)]
pub(crate) struct Cleanup {
    preview: String,
    confirm: bool,
}
pub(crate) async fn cleanup(
    State(s): State<Arc<AppState>>,
    JsonBody(req): JsonBody<Cleanup>,
) -> Response {
    if !req.confirm {
        return validation("需要确认清理");
    }
    let tts = s.tts.clone();
    match s
        .db_call(move || {
            tts.lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear_expired(&req.preview)
        })
        .await
    {
        Ok(Ok((removed, bytes))) => {
            Json(serde_json::json!({"removed":removed,"bytes":bytes})).into_response()
        }
        _ => validation("无法完成清理，请刷新后重新确认"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::tts_service::TtsService;
    use crate::utils::test_support::TempDataDir;
    use rusqlite::Connection;
    use std::time::{Duration, SystemTime};

    #[test]
    fn measures_physical_files_and_db_pages_without_double_counting() {
        let tmp = TempDataDir::new("storage-usage");
        let mut cfg = crate::config::test_config();
        cfg.data_dir = tmp.join("data");
        cfg.images_dir = tmp.join("outputs/images");
        cfg.imports_dir = cfg.data_dir.join("imports");
        for dir in [
            "characters",
            "avatars",
            "images",
            "imports",
            ".mori-backups",
            "tts_cache",
        ] {
            fs::create_dir_all(cfg.data_dir.join(dir)).unwrap();
        }
        fs::create_dir_all(&cfg.images_dir).unwrap();
        let file = cfg.data_dir.join("kedai.db");
        let conn = Connection::open(&file).unwrap();
        conn.execute_batch(
            "CREATE TABLE characters(id INTEGER PRIMARY KEY);
            CREATE TABLE sessions(id INTEGER PRIMARY KEY);
            CREATE TABLE messages(id INTEGER PRIMARY KEY);
            INSERT INTO characters VALUES(1);
            INSERT INTO sessions VALUES(1),(2);
            INSERT INTO messages VALUES(3);",
        )
        .unwrap();
        let page: u64 = conn
            .query_row("PRAGMA page_size", [], |r| {
                r.get::<_, u32>(0).map(u64::from)
            })
            .unwrap();
        let db_size = file.metadata().unwrap().len();
        fs::write(cfg.data_dir.join("characters/a.json"), [1; 15]).unwrap();
        fs::write(cfg.data_dir.join("images/a.jpg"), [2; 16]).unwrap();
        fs::write(cfg.data_dir.join("avatars/b.png"), [3; 32]).unwrap();
        fs::write(cfg.images_dir.join("outside.webp"), [4; 48]).unwrap();
        fs::write(cfg.data_dir.join("imports/sample"), [5; 64]).unwrap();
        fs::write(cfg.data_dir.join(".mori-backups/archive"), [6; 128]).unwrap();
        let r = measure(&cfg, &conn).unwrap();
        assert_eq!((r.characters, r.sessions, r.images), (1, 2, 3));
        assert_eq!(r.character_bytes, page + 15);
        assert_eq!(r.session_bytes, 2 * page);
        assert_eq!(r.image_bytes, 96);
        assert_eq!(r.other_bytes, db_size - 3 * page + 64);
        assert_eq!(r.backup_bytes, 128);
        assert!(!r.partial);
    }

    #[test]
    fn cleanup_requires_matching_preview_and_skips_new_and_unknown_files() {
        let d = TempDataDir::new("storage-clean");
        let svc = TtsService::load(d.path());
        let dir = svc.cache_dir();
        fs::create_dir_all(dir).unwrap();
        let old = dir.join(format!("{:064x}.wav", 1));
        let recent = dir.join(format!("{:064x}.mp3", 2));
        let unknown = dir.join("sample.mp3");
        let old_time = SystemTime::now() - Duration::from_secs(86400 * 10);
        for file in [&old, &unknown, &recent] {
            fs::write(file, [100; 120]).unwrap();
            if file != &recent {
                fs::File::open(file)
                    .unwrap()
                    .set_modified(old_time)
                    .unwrap();
            }
        }
        #[cfg(unix)]
        let link = dir.join(format!("{:064x}.mp3", 3));
        #[cfg(unix)]
        std::os::unix::fs::symlink(&unknown, &link).unwrap();
        let p = svc.expired_preview().unwrap();
        assert_eq!((p.count, p.bytes), (1, 120));
        assert!(svc.clear_expired("stale").is_err());
        assert!(old.exists());
        fs::write(&old, [42; 140]).unwrap();
        fs::File::open(&old)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
        assert!(svc.clear_expired(&p.preview).is_err());
        assert!(old.exists());
        let p = svc.expired_preview().unwrap();
        assert_eq!(svc.clear_expired(&p.preview).unwrap(), (1, 140));
        assert!(!old.exists());
        assert!(recent.is_file() && unknown.is_file());
        #[cfg(unix)]
        assert!(link.is_symlink());
    }
}
