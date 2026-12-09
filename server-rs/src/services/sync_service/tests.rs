use super::*;
use crate::models::db::Db;
use crate::utils::test_support::TempDataDir;

#[test]
fn bundle_export_gzip_and_non_destructive_merge() {
    let dir_a = TempDataDir::new("sync-a");
    let dir_b = TempDataDir::new("sync-b");
    let db_a = Db::open(&dir_a.path().join("kedai.db"), dir_a.path()).unwrap();
    let db_b = Db::open(&dir_b.path().join("kedai.db"), dir_b.path()).unwrap();

    {
        let conn = db_a.write();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Alice', 'Alice', 'desc', '/tmp/a.json', 'C:\\\\avatars\\\\a.png', '{}', '2026-12-01T00:00:00Z', '{}')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '会话1', '2026-12-01T00:00:00Z', '2026-12-05T10:00:00Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES ('s1', 'user', 'hello', '{}', '2026-12-05T10:00:00Z')",
            [],
        ).unwrap();
    }
    std::fs::write(
        dir_a.path().join("user_persona.json"),
        r#"{"enabled":true,"name":"千夏"}"#,
    )
    .unwrap();

    let bundle = export_sync_bundle(&db_a, dir_a.path(), "PC").unwrap();
    assert_eq!(bundle.characters.len(), 1);
    assert_eq!(bundle.characters[0].avatar_name.as_deref(), Some("a.png"));
    let gz = encode_bundle_gz(&bundle).unwrap();
    let decoded = decode_bundle_bytes(&gz).unwrap();

    let report = apply_sync_bundle(&db_b, dir_b.path(), &decoded).unwrap();
    assert_eq!(report.characters_merged, 1);
    assert_eq!(report.sessions_merged, 1);
    assert_eq!(report.messages_merged, 1);
    assert_eq!(report.configs_updated, 1);
    assert!(dir_b.path().join("user_persona.json").is_file());

    // 同时间戳且无新增消息时幂等跳过，不重复覆盖
    let second = apply_sync_bundle(&db_b, dir_b.path(), &decoded).unwrap();
    assert_eq!(second.characters_merged, 0);
    assert_eq!(second.sessions_merged, 0);
}

#[test]
fn media_path_rejects_traversal() {
    let dir = TempDataDir::new("sync-media");
    let imgs = dir.path().join("images");
    assert!(resolve_media_path(dir.path(), &imgs, "avatars/a.png").is_ok());
    assert!(resolve_media_path(dir.path(), &imgs, "images/b.webp").is_ok());
    assert!(resolve_media_path(dir.path(), &imgs, "../settings.json").is_err());
    assert!(resolve_media_path(dir.path(), &imgs, "avatars/sub/a.png").is_err());
    assert!(resolve_media_path(dir.path(), &imgs, "secrets/a.txt").is_err());
}

#[test]
fn mirror_sync_deletes_removed_items_creates_backup_and_preserves_settings() {
    let dir_a = TempDataDir::new("sync-mirror-a");
    let dir_b = TempDataDir::new("sync-mirror-b");
    let db_a = Db::open(&dir_a.path().join("kedai.db"), dir_a.path()).unwrap();
    let db_b = Db::open(&dir_b.path().join("kedai.db"), dir_b.path()).unwrap();

    // A 仅保留 c1/s1，B 额外有旧角色 c2/s2 与旧世界书 wb2、旧配置 group_chats.json、以及机密 settings.json
    {
        let conn = db_a.write();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Alice', 'Alice', 'new-desc', '/tmp/a.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '新标题', '2026-12-01T00:00:00Z', '2026-12-05T10:00:00Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES ('s1', 'user', 'hi from A', '{}', '2026-12-05T10:00:00Z')",
            [],
        ).unwrap();
    }
    {
        let conn = db_b.write();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Alice', 'Alice', 'old-desc', '/tmp/a.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c2', 'Zombie', 'Zombie', 'to-delete', '/tmp/b.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '旧标题', '2026-12-01T00:00:00Z', '2026-12-06T10:00:00Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s2', 'c2', '应被删会话', '2026-12-01T00:00:00Z', '2026-12-06T10:00:00Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO world_books (id, name, character_id, enabled, source, entry_count, data_raw, created_at) VALUES ('wb2', '旧世界书', NULL, 1, 'global', 1, '{}', '2026-12-01T00:00:00Z')",
            [],
        ).unwrap();
    }
    std::fs::write(
        dir_b.path().join("settings.json"),
        r#"{"api_key":"secret-stays-local"}"#,
    )
    .unwrap();
    std::fs::write(dir_b.path().join("group_chats.json"), r#"[{"id":"old"}]"#).unwrap();
    std::fs::create_dir_all(dir_b.path().join("avatars")).unwrap();
    std::fs::write(dir_b.path().join("avatars").join("orphan.png"), b"old").unwrap();

    let bundle_a = export_sync_bundle(&db_a, dir_a.path(), "PC").unwrap();
    let report = apply_sync_bundle_mirror(&db_b, dir_b.path(), &bundle_a).unwrap();

    assert_eq!(report.mode, "mirror");
    assert_eq!(report.characters_deleted, 1);
    assert_eq!(report.sessions_deleted, 1);
    assert_eq!(report.world_books_deleted, 1);
    assert!(report.backup_created);
    assert!(report
        .backup_path
        .as_deref()
        .unwrap_or("")
        .starts_with("backups/pre-mirror-"));
    assert!(dir_b
        .path()
        .join(report.backup_path.as_deref().unwrap())
        .is_file());

    // B 端 c2 / s2 / wb2 已被清除，c1 描述与 s1 标题强制对齐 A，且 settings.json 毫发无损
    let conn = db_b.read().unwrap();
    let char_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0))
        .unwrap();
    let desc: String = conn
        .query_row(
            "SELECT description FROM characters WHERE id = 'c1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let title: String = conn
        .query_row("SELECT title FROM sessions WHERE id = 's1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(char_count, 1);
    assert_eq!(desc, "new-desc");
    assert_eq!(title, "新标题");
    assert!(!dir_b.path().join("group_chats.json").exists());
    assert_eq!(
        std::fs::read_to_string(dir_b.path().join("settings.json")).unwrap(),
        r#"{"api_key":"secret-stays-local"}"#
    );

    // 孤立媒体清理只删 avatars/orphan.png，不越界
    let keep = std::collections::HashSet::new();
    let pruned = prune_orphan_media(dir_b.path(), &dir_b.path().join("images"), &keep);
    assert_eq!(pruned, 1);
    assert!(!dir_b.path().join("avatars").join("orphan.png").exists());
}

#[test]
fn scoped_sync_preserves_usage_memory_and_defaults_to_self_hosted_opt_in() {
    let default_cfg = SyncConfig::default();
    assert!(default_cfg.cloud_url.is_empty());
    assert!(!default_cfg.auto_sync_enabled);
    assert!(default_cfg.scope.avatars);
    assert!(!default_cfg.scope.gallery_images);

    let dir_a = TempDataDir::new("sync-scope-a");
    let dir_b = TempDataDir::new("sync-scope-b");
    let db_a = Db::open(&dir_a.path().join("kedai.db"), dir_a.path()).unwrap();
    let db_b = Db::open(&dir_b.path().join("kedai.db"), dir_b.path()).unwrap();

    {
        let conn = db_a.write();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Mori', 'Mori', 'desc', '/tmp/m.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '测试会话', '2026-12-01T00:00:00Z', '2026-12-06T00:00:00Z')",
            [],
        ).unwrap();
        conn.execute(
            "UPDATE global_usage SET total_prompt = 1200, total_completion = 800, total_tokens = 2000, updated_at = '2026-12-06T00:00:00Z' WHERE id = 1",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO session_usage (session_id, total_prompt, total_completion, total_tokens, updated_at) VALUES ('s1', 300, 200, 500, '2026-12-06T00:00:00Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO memory_entries (character_id, source_session_id, kind, content, usage_count, selected, created_at, updated_at, pinned) VALUES ('c1', 's1', 'manual', '千夏喜欢温润木屋风', 1, 1, '2026-12-06T00:00:00Z', '2026-12-06T00:00:00Z', 1)",
            [],
        ).unwrap();
    }
    std::fs::create_dir_all(dir_a.path().join("avatars")).unwrap();
    std::fs::create_dir_all(dir_a.path().join("images")).unwrap();
    std::fs::write(dir_a.path().join("avatars").join("mori.png"), b"avatar").unwrap();
    std::fs::write(dir_a.path().join("images").join("big.png"), b"gallery").unwrap();

    // 默认 SyncScope 关闭生图画廊，仅扫 avatars/ 不扫 images/
    let scope = SyncScope::default();
    let manifest = scan_media_manifest_scoped(
        dir_a.path(),
        &dir_a.path().join("images"),
        "PC",
        scope.avatars,
        scope.gallery_images,
    );
    assert!(manifest.media.contains_key("avatars/mori.png"));
    assert!(!manifest.media.contains_key("images/big.png"));

    let bundle = export_sync_bundle_scoped(&db_a, dir_a.path(), "PC", &scope).unwrap();
    let report = apply_sync_bundle_scoped(&db_b, dir_b.path(), &bundle, &scope).unwrap();
    assert!(report.usage_synced);
    assert_eq!(report.memory_merged, 1);

    // 再次同步幂等不重复写入 memory_entries
    let again = apply_sync_bundle_scoped(&db_b, dir_b.path(), &bundle, &scope).unwrap();
    assert_eq!(again.memory_merged, 0);

    let conn_b = db_b.read().unwrap();
    let gt: i64 = conn_b
        .query_row(
            "SELECT total_tokens FROM global_usage WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let st: i64 = conn_b
        .query_row(
            "SELECT total_tokens FROM session_usage WHERE session_id = 's1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mem_cnt: i64 = conn_b
        .query_row("SELECT COUNT(*) FROM memory_entries", [], |r| r.get(0))
        .unwrap();
    assert_eq!(gt, 2000);
    assert_eq!(st, 500);
    assert_eq!(mem_cnt, 1);
}
