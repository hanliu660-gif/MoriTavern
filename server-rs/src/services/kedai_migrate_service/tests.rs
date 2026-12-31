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
fn partial_kedai_sources_remain_scannable_and_mergeable_but_cannot_replace() {
    for schema in [
        "CREATE TABLE characters(id TEXT);",
        "CREATE TABLE characters(name TEXT); CREATE TABLE sessions(id TEXT, character_id TEXT); CREATE TABLE messages(id INTEGER,session_id TEXT);",
        "CREATE TABLE characters(id TEXT); CREATE TABLE sessions(id TEXT, character_id TEXT); CREATE TABLE messages(session_id TEXT);",
    ] {
        let source=make_temp_dir("partial-source");
        let dest=make_temp_dir("partial-dest");
        rusqlite::Connection::open(source.join("kedai.db")).unwrap()
            .execute_batch(schema).unwrap();
        let target=seed_db(&dest,"current","live","原文",123);
        let staged=open_local_kedai_source(&source.to_string_lossy(),&dest).unwrap();
        assert!(scan_kedai_source(&staged).is_ok());
        let config=test_config(&dest);
        let mut opts=KedaiImportOptions{mode:"replace".into(),..Default::default()};
        let error=execute_kedai_import(&staged,&target,&config,&opts).unwrap_err();
        assert!(error.contains("合并"));
        assert!(!dest.join("backups").exists());
        opts.mode="merge".into();
        execute_kedai_import(&staged,&target,&config,&opts).unwrap();
        assert_eq!(target.write().query_row("SELECT id FROM sessions",[],|r|r.get::<_,String>(0)).unwrap(),"live");
        drop(target);
        fs::remove_dir_all(source).unwrap();
        fs::remove_dir_all(dest).unwrap();
    }
}

#[test]
fn concurrent_imports_take_distinct_snapshots_and_only_reset_an_inserted_card_once() {
    let src = make_temp_dir("concurrent-src");
    let dst = make_temp_dir("concurrent-dst");
    let source = seed_db(&src, "new", "incoming", "传入", 700);
    let target = seed_db(&dst, "old", "local", "原有", 300);
    let inputs = [0, 1].map(|_| open_local_kedai_source(&src.to_string_lossy(), &dst).unwrap());
    let cfg = test_config(&dst);
    let options = KedaiImportOptions {
        mode: "merge".into(),
        ..Default::default()
    };
    let barrier = std::sync::Barrier::new(2);
    let run = |input: &StagedKedaiSource| {
        barrier.wait();
        execute_kedai_import(input, &target, &cfg, &options).unwrap()
    };
    let reports = std::thread::scope(|scope| {
        let other = scope.spawn(|| run(&inputs[0]));
        [run(&inputs[1]), other.join().unwrap()]
    });
    assert_ne!(reports[0].backup_path, reports[1].backup_path);
    let mut counts = reports.each_ref().map(|r| {
        let conn = rusqlite::Connection::open(r.backup_path.as_ref().unwrap()).unwrap();
        conn.query_row("SELECT count(*) FROM characters", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    });
    counts.sort();
    assert_eq!(counts, [1, 2]);
    assert_eq!(
        reports
            .into_iter()
            .flat_map(|r| r.script_authorization_reset_ids)
            .collect::<Vec<_>>(),
        ["new"]
    );
    drop(target);
    drop(source);
    fs::remove_dir_all(src).unwrap();
    fs::remove_dir_all(dst).unwrap();
}

#[test]
fn kedai_import_refuses_future_versions_and_missing_safety_snapshots() {
    for future in [true, false] {
        let src = make_temp_dir("safety-src");
        let dst = make_temp_dir("safety-dst");
        let source = seed_db(&src, "new", "incoming", "传入", 700);
        let target = seed_db(&dst, "old", "local", "原有", 300);
        let staged = open_local_kedai_source(&src.to_string_lossy(), &dst).unwrap();
        if future {
            rusqlite::Connection::open(&staged.db_path)
                .unwrap()
                .execute_batch("PRAGMA user_version=999;")
                .unwrap();
        } else {
            fs::write(dst.join("backups"), b"busy").unwrap();
        }
        let options = KedaiImportOptions {
            mode: "replace".into(),
            ..Default::default()
        };
        let error =
            execute_kedai_import(&staged, &target, &test_config(&dst), &options).unwrap_err();
        assert!(error.contains(if future { "版本" } else { "备份" }));
        assert_eq!(
            target
                .write()
                .query_row("SELECT id FROM characters", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "old"
        );
        drop(target);
        drop(source);
        fs::remove_dir_all(src).unwrap();
        fs::remove_dir_all(dst).unwrap();
    }
}

#[test]
fn imported_script_grants_reset_only_for_written_cards_and_roll_back_with_the_data() {
    for (mode, existing, fail) in [
        ("merge", true, false),
        ("merge", false, false),
        ("replace", true, false),
        ("replace", true, true),
    ] {
        let src = make_temp_dir("trust-src");
        let dst = make_temp_dir("trust-dst");
        let source = seed_db(&src, "c", "incoming", "传入", 700);
        let target = seed_db(
            &dst,
            if existing { "c" } else { "local" },
            "local",
            "原有",
            300,
        );
        source.write().execute_batch(
            "INSERT INTO script_authorizations VALUES('c','same','time'), ('other','never','time');
             INSERT INTO backfill_meta VALUES('script-trust-v1:c','from-source');"
        ).unwrap();
        target.write().execute_batch(
            "INSERT INTO script_authorizations VALUES('c','same','time'), ('untouched','preserve','time');
             INSERT INTO backfill_meta VALUES('script-trust-v1:c','previous');"
        ).unwrap();
        if fail {
            target
                .write()
                .execute_batch(
                    "CREATE TRIGGER reject_late BEFORE INSERT ON sessions
                BEGIN SELECT RAISE(ABORT, 'abort for test'); END;",
                )
                .unwrap();
        }
        let staged = open_local_kedai_source(&src.to_string_lossy(), &dst).unwrap();
        let options = KedaiImportOptions {
            mode: mode.to_string(),
            ..Default::default()
        };
        let result = execute_kedai_import(&staged, &target, &test_config(&dst), &options);
        let changed = !fail && (mode == "replace" || !existing);
        if fail {
            assert!(result.is_err());
        } else {
            let report = serde_json::to_value(result.unwrap()).unwrap();
            assert_eq!(
                report["script_authorization_reset_ids"],
                if changed {
                    serde_json::json!(["c"])
                } else {
                    serde_json::json!([])
                }
            );
        }
        let grant = |db: &Db, id: &str| {
            db.write()
                .query_row(
                    "SELECT COUNT(*) FROM script_authorizations WHERE character_id=?1",
                    [id],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
        };
        let generation = |db: &Db| {
            db.write()
                .query_row(
                    "SELECT value FROM backfill_meta WHERE key='script-trust-v1:c'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .unwrap()
        };
        assert_eq!(grant(&target, "c"), i64::from(!changed));
        assert_eq!(grant(&target, "other"), 0);
        assert_eq!(grant(&target, "untouched"), 1);
        if changed {
            assert_eq!(generation(&target).len(), 36);
        } else {
            assert_eq!(generation(&target), "previous");
        }
        assert_eq!(grant(&source, "c"), 1);
        assert_eq!(generation(&source), "from-source");
        drop(target);
        drop(source);
        fs::remove_dir_all(src).unwrap();
        fs::remove_dir_all(dst).unwrap();
    }
}

#[test]
fn retired_rows_survive_merge_and_replace_rejects_only_new_orphans() {
    for (mode, session, blocked) in [
        ("merge", "other", false),
        ("replace", "other", true),
        ("replace", "same", false),
    ] {
        let src = make_temp_dir("retired-src");
        let dst = make_temp_dir("retired-dst");
        let source = seed_db(&src, "src", session, "来源", 700);
        let target = seed_db(&dst, "old", "same", "原文", 300);
        target.write().execute_batch(
            "CREATE TABLE agent_subtasks(id TEXT, session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE);
             INSERT INTO agent_subtasks VALUES('archived', 'same');
             CREATE TABLE skills(id TEXT);
             INSERT INTO skills VALUES('keep');"
        ).unwrap();
        source
            .write()
            .execute_batch("CREATE TABLE skills(id TEXT); INSERT INTO skills VALUES('never');")
            .unwrap();
        let staged = open_local_kedai_source(&src.to_string_lossy(), &dst).unwrap();
        let options = KedaiImportOptions {
            mode: mode.to_string(),
            ..Default::default()
        };
        let result = execute_kedai_import(&staged, &target, &test_config(&dst), &options);
        if blocked {
            assert!(
                matches!(result, Err(reason) if reason.contains("合并") && reason.contains("保留")),
                "覆盖会新增无效外键，应中止并提示合并"
            );
        } else {
            assert!(result.is_ok(), "无新增失效引用时应可继续");
        }
        {
            let db = target.write();
            let count = |sql| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
            assert_eq!(count("SELECT COUNT(*) FROM skills WHERE id='keep'"), 1);
            assert_eq!(count("SELECT COUNT(*) FROM skills WHERE id='never'"), 0);
            assert_eq!(
                count("SELECT COUNT(*) FROM agent_subtasks WHERE id='archived'"),
                1
            );
            assert_eq!(count("SELECT COUNT(*) FROM pragma_foreign_key_check"), 0);
            assert_eq!(count("PRAGMA foreign_keys"), 1);
            assert_eq!(
                count("SELECT COUNT(*) FROM characters WHERE id='src'"),
                i64::from(!blocked)
            );
            if blocked {
                assert_eq!(count("SELECT COUNT(*) FROM characters WHERE id='old'"), 1);
            }
        }
        drop(target);
        drop(source);
        fs::remove_dir_all(&src).unwrap();
        fs::remove_dir_all(&dst).unwrap();
    }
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
