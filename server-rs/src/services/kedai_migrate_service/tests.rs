use super::*;
use crate::config::AppConfig;
use crate::models::db::Db;
use std::fs;
use std::io::Write;
use std::path::Path;

fn test_config(dir: &Path) -> AppConfig {
    let mut cfg = AppConfig::from_env();
    cfg.data_dir = dir.to_path_buf();
    cfg.images_dir = dir.join("images");
    cfg.imports_dir = dir.join("imports");
    cfg
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let offset = buf.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        buf.write_all(&0x04034b50u32.to_le_bytes()).unwrap();
        buf.write_all(&20u16.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&crc.to_le_bytes()).unwrap();
        buf.write_all(&len.to_le_bytes()).unwrap();
        buf.write_all(&len.to_le_bytes()).unwrap();
        buf.write_all(&(name_bytes.len() as u16).to_le_bytes())
            .unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(name_bytes).unwrap();
        buf.write_all(data).unwrap();

        cd.write_all(&0x02014b50u32.to_le_bytes()).unwrap();
        cd.write_all(&20u16.to_le_bytes()).unwrap();
        cd.write_all(&20u16.to_le_bytes()).unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&crc.to_le_bytes()).unwrap();
        cd.write_all(&len.to_le_bytes()).unwrap();
        cd.write_all(&len.to_le_bytes()).unwrap();
        cd.write_all(&(name_bytes.len() as u16).to_le_bytes())
            .unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&0u16.to_le_bytes()).unwrap();
        cd.write_all(&0u32.to_le_bytes()).unwrap();
        cd.write_all(&offset.to_le_bytes()).unwrap();
        cd.write_all(name_bytes).unwrap();
    }
    let cd_offset = buf.len() as u32;
    let cd_size = cd.len() as u32;
    let count = entries.len() as u16;
    buf.write_all(&cd).unwrap();
    buf.write_all(&0x06054b50u32.to_le_bytes()).unwrap();
    buf.write_all(&0u16.to_le_bytes()).unwrap();
    buf.write_all(&0u16.to_le_bytes()).unwrap();
    buf.write_all(&count.to_le_bytes()).unwrap();
    buf.write_all(&count.to_le_bytes()).unwrap();
    buf.write_all(&cd_size.to_le_bytes()).unwrap();
    buf.write_all(&cd_offset.to_le_bytes()).unwrap();
    buf.write_all(&0u16.to_le_bytes()).unwrap();
    buf
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn make_temp_dir(name: &str) -> PathBuf {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("kedai-mig-test-{name}-{ts}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn seed_db(dir: &Path, char_id: &str, sess_id: &str, msg: &str, tokens: i64) -> Db {
    let db_path = dir.join("kedai.db");
    let db = Db::open(&db_path, dir).unwrap();
    {
        let conn = db.write();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at) \
             VALUES (?1, ?2, ?2, '', '', NULL, '{}', '2026-01-01')",
            rusqlite::params![char_id, format!("角色-{char_id}")],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at) \
             VALUES (?1, ?2, '测试会话', '2026-01-01', '2026-01-01')",
            rusqlite::params![sess_id, char_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages (session_id, role, content, created_at) VALUES (?1, 'assistant', ?2, '2026-01-01')",
            rusqlite::params![sess_id, msg],
        )
        .unwrap();
        conn.execute(
            "UPDATE global_usage SET total_prompt = ?1, total_completion = ?2, total_tokens = ?3, updated_at = '2026-06-01' WHERE id = 1",
            rusqlite::params![tokens / 2, tokens / 2, tokens],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_usage (session_id, total_prompt, total_completion, total_tokens, updated_at) \
             VALUES (?1, ?2, ?3, ?4, '2026-06-01')",
            rusqlite::params![sess_id, tokens / 2, tokens / 2, tokens],
        )
        .unwrap();
    }
    db
}

#[test]
fn merge_imports_characters_messages_and_sums_global_usage() {
    let src_dir = make_temp_dir("src");
    let dst_dir = make_temp_dir("dst");
    let _src_db = seed_db(&src_dir, "c-old", "s-old", "来自原生Kedai的消息", 120_000);
    fs::write(src_dir.join("user_persona.json"), r#"{"name":"千夏"}"#).unwrap();
    fs::create_dir_all(src_dir.join("avatars")).unwrap();
    fs::write(src_dir.join("avatars").join("c-old.png"), b"PNGDATA").unwrap();

    let dst_db = seed_db(&dst_dir, "c-new", "s-new", "森屿现有消息", 30_000);
    let cfg = test_config(&dst_dir);

    let staged = open_local_kedai_source(&src_dir.to_string_lossy(), &dst_dir).unwrap();
    let scan = scan_kedai_source(&staged).unwrap();
    assert_eq!(scan.characters, 1);
    assert_eq!(scan.global_total_tokens, 120_000);
    assert_eq!(scan.asset_file_count, 1);

    let report =
        execute_kedai_import(&staged, &dst_db, &cfg, &KedaiImportOptions::default()).unwrap();
    assert_eq!(report.mode, "merge");
    assert_eq!(report.global_total_tokens_after, 150_000);
    assert!(report.backup_path.is_some());
    assert!(report
        .configs_copied
        .contains(&"user_persona.json".to_string()));
    assert_eq!(report.files_copied, 1);
    assert!(dst_dir.join("avatars").join("c-old.png").is_file());

    let conn = dst_db.read().unwrap();
    let chars: i64 = conn
        .query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0))
        .unwrap();
    let msgs: i64 = conn
        .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(chars, 2);
    assert_eq!(msgs, 2);

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dst_dir);
}

#[test]
fn zip_upload_replace_mode_clones_exact_cumulative_usage() {
    let src_dir = make_temp_dir("zip-src");
    let dst_dir = make_temp_dir("zip-dst");
    let src_db = seed_db(&src_dir, "c-zip", "s-zip", "ZIP里的消息", 555_000);
    {
        let conn = src_db.write();
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    drop(src_db);

    let db_bytes = fs::read(src_dir.join("kedai.db")).unwrap();
    let zip_bytes = build_stored_zip(&[("data/kedai.db", &db_bytes)]);
    let staged = open_uploaded_kedai_source(&zip_bytes, "kedai-backup.zip").unwrap();
    let scan = scan_kedai_source(&staged).unwrap();
    assert_eq!(scan.source_kind, "zip");
    assert_eq!(scan.global_total_tokens, 555_000);

    let dst_db = seed_db(&dst_dir, "c-existing", "s-existing", "旧占位", 10_000);
    let cfg = test_config(&dst_dir);
    let opts = KedaiImportOptions {
        mode: "replace".into(),
        ..Default::default()
    };
    let report = execute_kedai_import(&staged, &dst_db, &cfg, &opts).unwrap();
    assert_eq!(report.global_total_tokens_after, 555_000);

    let conn = dst_db.read().unwrap();
    let chars: i64 = conn
        .query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0))
        .unwrap();
    assert_eq!(chars, 1);

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dst_dir);
}
