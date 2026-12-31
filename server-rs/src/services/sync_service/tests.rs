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
    let pruned = prune_orphan_media(dir_b.path(), &dir_b.path().join("images"), &keep).unwrap();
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
    )
    .unwrap();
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

#[test]
fn subset_mirror_and_receiver_scope_preserve_unselected_rows() {
    let dir = TempDataDir::new("scope-mirror");
    let db = Db::open(&dir.path().join("kedai.db"), dir.path()).unwrap();
    let scope = SyncScope {
        configs: false,
        characters_worldbooks: false,
        chats_and_usage: false,
        ..SyncScope::default()
    };
    let partial = export_sync_bundle_scoped(&db, dir.path(), "A", &scope).unwrap();
    db.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','a','a','a.json','{}','T');
        INSERT INTO sessions(id,character_id,title,created_at,updated_at) VALUES('s','c','本地','T','T');").unwrap();
    let file = dir.path().join("user_persona.json");
    std::fs::write(&file, "{}").unwrap();
    let report = apply_sync_bundle_mirror(&db, dir.path(), &partial).unwrap();
    assert_eq!((report.characters_deleted, report.sessions_deleted), (0, 0));
    assert!(file.is_file());
}

#[test]
fn failed_backup_or_file_write_never_commits_database() {
    let dir = TempDataDir::new("sync-failure");
    let db = Db::open(&dir.path().join("kedai.db"), dir.path()).unwrap();
    let mut bundle = export_sync_bundle(&db, dir.path(), "A").unwrap();
    db.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','a','a','a.json','{}','T');").unwrap();
    let backups = dir.path().join("backups");
    std::fs::write(&backups, "blocked").unwrap();
    assert!(apply_sync_bundle_mirror(&db, dir.path(), &bundle).is_err());
    std::fs::remove_file(backups).unwrap();
    std::fs::create_dir(dir.path().join("user_persona.json")).unwrap();
    bundle
        .config_files
        .insert("user_persona.json".into(), "{}".into());
    assert!(apply_sync_bundle_mirror(&db, dir.path(), &bundle).is_err());
    assert_eq!(
        db.write()
            .query_row("SELECT COUNT(*) FROM characters", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn sync_snapshot_includes_wal_and_creates_real_card() {
    let a = TempDataDir::new("sync-wal-a");
    let b = TempDataDir::new("sync-wal-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    for (db, id) in [(&src, "a"), (&dst, "b")] {
        db.write().execute("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES(?1,'a','a','a.json','{}','T')",[id]).unwrap();
    }
    let bundle = export_sync_bundle(&src, a.path(), "A").unwrap();
    let report = apply_sync_bundle(&dst, b.path(), &bundle).unwrap();
    let snap = rusqlite::Connection::open(b.path().join(report.backup_path.unwrap())).unwrap();
    assert_eq!(
        snap.query_row("SELECT id FROM characters", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "b"
    );
    assert!(b.path().join("characters/a.json").is_file());
}

#[test]
fn transfer_presets_phone_variables_and_branch_references() {
    let a = TempDataDir::new("extras-a");
    let b = TempDataDir::new("extras-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    for db in [&src, &dst] {
        db.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','a','a','a.json','{}','T');").unwrap();
    }
    src.write().execute_batch("INSERT INTO sessions VALUES('s','c','s','T','T'),('child','c','child','T','T');
    INSERT INTO messages(session_id,role,content,created_at) VALUES('s','user','first','T');
    INSERT INTO scope_variables VALUES('message','1','{}','T'),('global','','{}','T');
    INSERT INTO kaleido_state(session_id,contract_version,stat_data,meta_json,updated_at) VALUES('s',1,'{}','{}','T');").unwrap();
    dst.write()
        .execute_batch(
            "INSERT INTO sessions VALUES('other','c','other','T','T');
    INSERT INTO messages(session_id,role,content,created_at) VALUES('other','user','other','T');",
        )
        .unwrap();
    for (file, data) in [
        (
            "presets/index.json",
            r#"{"active_id":"p","items":[{"id":"p","updated_at":1}],"character_bindings":{"c":"p"}}"#,
        ),
        ("presets/p.json", r#"{"id":"p","document":{}}"#),
        ("phone_sim/s.json", r#"{"diaries":[]}"#),
        ("character_files/c/note.md", "hello"),
        (
            "branch_meta.json",
            r#"{"child":{"parent_session_id":"s","fork_from_message_id":1}}"#,
        ),
    ] {
        write_atomic(&a.path().join(file), data.as_bytes()).unwrap();
    }
    let bundle = export_sync_bundle(&src, a.path(), "a").unwrap();
    apply_sync_bundle(&dst, b.path(), &bundle).unwrap();
    for f in [
        "presets/index.json",
        "presets/p.json",
        "phone_sim/s.json",
        "character_files/c/note.md",
    ] {
        assert_eq!(
            std::fs::read(b.path().join(f)).unwrap(),
            std::fs::read(a.path().join(f)).unwrap()
        );
    }
    let branches: serde_json::Value =
        serde_json::from_slice(&std::fs::read(b.path().join("branch_meta.json")).unwrap()).unwrap();
    assert_eq!(branches["child"]["fork_from_message_id"], 2);
    let c = dst.write();
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM scope_variables WHERE scope_id='2' OR scope='global'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    assert_eq!(
        c.query_row("SELECT COUNT(*) FROM kaleido_state", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn divergent_chats_keep_both_versions_without_repeated_forks() {
    let a = TempDataDir::new("fork-a");
    let b = TempDataDir::new("fork-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    for (db, text) in [(&src, "a"), (&dst, "b")] {
        let c = db.write();
        c.execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','a','a','a.json','{}','T');
        INSERT INTO sessions VALUES('s','c','s','T','T');").unwrap();
        c.execute(
            "INSERT INTO messages(session_id,role,content,created_at) VALUES('s','user',?1,'T')",
            [text],
        )
        .unwrap();
    }
    let bundle = export_sync_bundle(&src, a.path(), "a").unwrap();
    for _ in 0..2 {
        apply_sync_bundle(&dst, b.path(), &bundle).unwrap();
    }
    assert_eq!(
        dst.write()
            .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn obsolete_workflows_and_private_extensions_are_never_transferred_or_replaced() {
    let (dir, db) = fixture("sync-private-plugins", "demo");
    let names = [
        "agent_flows.json",
        "task_executors.json",
        "tool_permissions.json",
        "mori-extensions-v1/plugin.json",
        "plugins/plugin.json",
    ];
    for name in names {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"{}").unwrap();
    }
    let mut foreign = export_sync_bundle(&db, dir.path(), "a").unwrap();
    for name in names {
        assert!(!foreign.config_files.contains_key(name));
        foreign
            .config_files
            .insert(name.into(), r#"{"foreign":true}"#.into());
    }
    for mirror in [false, true] {
        for configs in [false, true] {
            let scope = SyncScope {
                configs,
                ..SyncScope::full()
            };
            let mut sent = export_sync_bundle_scoped(&db, dir.path(), "local", &scope).unwrap();
            sent.prepare_push(foreign.clone(), &scope, mirror, dir.path())
                .unwrap();
            for name in names {
                assert!(!sent.config_files.contains_key(name));
            }
            if mirror {
                apply_sync_bundle_mirror_scoped(&db, dir.path(), &foreign, &scope).unwrap();
            } else {
                apply_sync_bundle_scoped(&db, dir.path(), &foreign, &scope).unwrap();
            }
            for name in names {
                assert_eq!(std::fs::read(dir.join(name)).unwrap(), b"{}");
            }
        }
    }
}

#[test]
fn narrowed_push_keeps_remote_categories_and_original_scope() {
    let dir = TempDataDir::new("narrow-push");
    let db = Db::open(&dir.path().join("kedai.db"), dir.path()).unwrap();
    write_atomic(&dir.path().join("user_persona.json"), b"{}").unwrap();
    let original = export_sync_bundle(&db, dir.path(), "a").unwrap();
    let scope = SyncScope {
        configs: false,
        gallery_images: false,
        ..SyncScope::default()
    };
    let mut next = export_sync_bundle_scoped(&db, dir.path(), "b", &scope).unwrap();
    next.retain_unselected(original, &scope, false).unwrap();
    assert!(next.config_files.contains_key("user_persona.json"));
    assert_eq!(next.included_scope, Some(SyncScope::full()));
}

#[test]
fn upstream_edits_follow_previous_sync_but_local_edits_are_retained() {
    let a = TempDataDir::new("edits-a");
    let b = TempDataDir::new("edits-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    src.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','a','a','a.json','{}','T');
      INSERT INTO world_books(id,name,character_id,data_raw,created_at) VALUES('w','first','c','{}','T');").unwrap();
    let pull = || {
        apply_sync_bundle(
            &dst,
            b.path(),
            &export_sync_bundle(&src, a.path(), "A").unwrap(),
        )
        .unwrap()
    };
    pull();
    src.write()
        .execute_batch("UPDATE characters SET name='changed';UPDATE world_books SET enabled=0;")
        .unwrap();
    pull();
    assert_eq!(
        dst.write()
            .query_row("SELECT name FROM characters", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "changed"
    );
    assert_eq!(
        dst.write()
            .query_row("SELECT enabled FROM world_books", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    dst.write()
        .execute_batch("UPDATE characters SET name='local'")
        .unwrap();
    src.write()
        .execute_batch("UPDATE characters SET name='new'")
        .unwrap();
    pull();
    assert_eq!(
        dst.write()
            .query_row("SELECT name FROM characters", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "local"
    );
}

#[test]
fn mirror_without_memory_does_not_drop_or_reassign_summaries() {
    let root = TempDataDir::new("mirror-retain-summary");
    let db = Db::open(&root.path().join("kedai.db"), root.path()).unwrap();
    db.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','a','a','a.json','{}','T');
    INSERT INTO sessions VALUES('s','c','s','T','T');
    INSERT INTO messages(session_id,role,content,created_at) VALUES('s','user','first','T');
    INSERT INTO session_compactions(session_id,upto_message_id,summary,created_at) VALUES('s',1,'summary','T');").unwrap();
    let scope = SyncScope {
        memory: false,
        ..SyncScope::full()
    };
    let mut bundle = export_sync_bundle_scoped(&db, root.path(), "a", &scope).unwrap();
    apply_sync_bundle_mirror(&db, root.path(), &bundle).unwrap();
    let intact = || {
        db.write().query_row("SELECT COUNT(*) FROM session_compactions c JOIN messages m ON c.upto_message_id=m.id WHERE m.content='first' AND m.session_id=c.session_id",[],|r|r.get::<_,i64>(0)).unwrap()
    };
    assert_eq!(intact(), 1);
    bundle.sessions[0].messages.clear();
    assert!(apply_sync_bundle_mirror(&db, root.path(), &bundle).is_err());
    assert_eq!(intact(), 1);
    bundle.sessions.clear();
    assert!(apply_sync_bundle_mirror(&db, root.path(), &bundle).is_err());
    assert_eq!(intact(), 1);
}

#[test]
fn export_rejects_invalid_rows_instead_of_sending_partial_mirror() {
    let root = TempDataDir::new("export-invalid");
    let db = Db::open(&root.path().join("kedai.db"), root.path()).unwrap();
    db.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c',x'80','a','a.json','{}','T');").unwrap();
    assert!(export_sync_bundle(&db, root.path(), "a").is_err());
}
#[test]
fn mirror_prevents_only_cascading_changes_to_live_archived_session_links() {
    let (dir, src) = fixture("mirror-archive-src", "new");
    let bundle = export_sync_bundle(&src, dir.path(), "src").unwrap();
    for (foreign, linked, blocked) in [
        (true, "old", true),
        (false, "old", false),
        (true, "s", false),
        (true, "orphan", false),
    ] {
        let (dest, dst) = fixture("mirror-archive-dst", "current");
        let relation = if foreign {
            "REFERENCES sessions(id) ON DELETE CASCADE"
        } else {
            ""
        };
        dst.write()
            .execute_batch(&format!(
                "INSERT INTO sessions VALUES ('old','c','old','T','T');
             CREATE TABLE agent_subtasks(id TEXT,session_id TEXT {relation});
             PRAGMA foreign_keys=OFF;
             INSERT INTO agent_subtasks VALUES('historic','{linked}');
             PRAGMA foreign_keys=ON;"
            ))
            .unwrap();
        let result = apply_sync_bundle_mirror(&dst, dest.path(), &bundle);
        if blocked {
            assert!(result
                .unwrap_err()
                .contains("本次镜像会连带删除旧版资料，请改用合并或先导出备份"));
        } else {
            result.unwrap();
        }
        let c = dst.write();
        assert_eq!(
            c.query_row("SELECT count(*) FROM sessions WHERE id='old'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            i64::from(blocked)
        );
        assert_eq!(
            c.query_row("SELECT session_id FROM agent_subtasks", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            linked
        );
    }
}

#[test]
fn lan_receive_revision_is_local_and_survives_host_stop() {
    let dir = TempDataDir::new("lan-local-state");
    let mut svc = SyncService::new(dir.path().to_path_buf());
    let before = serde_json::to_value(svc.lan_status()).unwrap();
    assert_eq!(before["receive_revision"], 0);
    let hold = svc.begin_lan_receive();
    svc.note_lan_receive();
    svc.stop_lan_host();
    let after = serde_json::to_value(svc.lan_status()).unwrap();
    assert_eq!(after["receive_revision"], 1);
    assert!(svc.lan_status().receiving);
    drop(hold);
    assert!(!svc.lan_status().receiving);
    assert!(serde_json::to_value(svc.config().to_view())
        .unwrap()
        .get("receive_revision")
        .is_none());
}

#[test]
fn script_generations_follow_only_locally_written_sync_cards_and_rollback() {
    let (source, src) = fixture("sync-grants-src", "new");
    let dest = TempDataDir::new("sync-grants-dst");
    let dst = Db::open(&dest.join("kedai.db"), dest.path()).unwrap();
    let grant = |db: &Db| {
        db.write()
            .execute_batch(
                "INSERT OR REPLACE INTO script_authorizations VALUES ('c','same','time');",
            )
            .unwrap()
    };
    let granted = |db: &Db, id: &str| {
        db.write()
            .query_row(
                "SELECT count(*) FROM script_authorizations WHERE character_id=?1",
                [id],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
    };
    let generation = || {
        dst.write()
            .query_row(
                "SELECT value FROM backfill_meta WHERE key='script-trust-v1:c'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
    };
    grant(&src);
    grant(&dst);
    dst.write()
        .execute_batch(
            "INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at)
        VALUES ('gone','other','other','','{}','T');
        INSERT INTO script_authorizations VALUES ('gone','keep','time');",
        )
        .unwrap();
    let pull = || {
        apply_sync_bundle(
            &dst,
            dest.path(),
            &export_sync_bundle(&src, source.path(), "a").unwrap(),
        )
        .unwrap()
    };
    let ids =
        |r: SyncReport| serde_json::to_value(r).unwrap()["script_authorization_reset_ids"].clone();
    assert_eq!(ids(pull()), serde_json::json!(["c"]));
    assert_eq!(granted(&dst, "c"), 0);
    assert_eq!(granted(&dst, "gone"), 1);
    assert_eq!(granted(&src, "c"), 1);
    let first = generation();
    grant(&dst);
    assert_eq!(ids(pull()), serde_json::json!([]));
    assert_eq!(generation(), first);
    assert_eq!(granted(&dst, "c"), 1);
    src.write()
        .execute("UPDATE characters SET name='changed'", [])
        .unwrap();
    assert_eq!(ids(pull()), serde_json::json!(["c"]));
    assert_ne!(generation(), first);
    assert_eq!(granted(&dst, "c"), 0);
    grant(&dst);
    let before = generation();
    let bundle = export_sync_bundle(&src, source.path(), "a").unwrap();
    let mut scope = SyncScope::full();
    scope.characters_worldbooks = false;
    let skipped = apply_sync_bundle_mirror_scoped(&dst, dest.path(), &bundle, &scope).unwrap();
    assert_eq!(ids(skipped), serde_json::json!([]));
    assert_eq!(generation(), before);
    assert_eq!(granted(&dst, "c"), 1);
    dst.write()
        .execute_batch(
            "CREATE TRIGGER reject_meta BEFORE INSERT ON backfill_meta
        WHEN NEW.key='script-trust-v1:c' BEGIN SELECT RAISE(ABORT, 'rollback'); END;",
        )
        .unwrap();
    let mirror = || apply_sync_bundle_mirror(&dst, dest.path(), &bundle);
    assert!(mirror().is_err());
    assert_eq!(generation(), before);
    assert_eq!(granted(&dst, "c"), 1);
    assert_eq!(granted(&dst, "gone"), 1);
    dst.write()
        .execute_batch("DROP TRIGGER reject_meta;")
        .unwrap();
    let reset = ids(mirror().unwrap());
    assert_eq!(reset.as_array().unwrap().len(), 2);
    for id in ["c", "gone"] {
        assert!(reset.as_array().unwrap().iter().any(|v| v == id));
        assert_eq!(granted(&dst, id), 0);
    }
    assert_ne!(generation(), before);
    assert_eq!(granted(&src, "c"), 1);
}

#[test]
fn failed_usage_write_rolls_back_other_records() {
    let root = TempDataDir::new("sync-usage-error");
    let db = Db::open(&root.path().join("kedai.db"), root.path()).unwrap();
    let mut b = export_sync_bundle(&db, root.path(), "a").unwrap();
    db.write().execute_batch("CREATE TRIGGER fail_usage BEFORE INSERT ON global_usage BEGIN SELECT RAISE(ABORT,'blocked'); END;").unwrap();
    b.global_usage = Some(SyncGlobalUsage {
        total_tokens: 10,
        total_prompt: 5,
        total_completion: 5,
        updated_at: "T".into(),
    });
    assert!(apply_sync_bundle(&db, root.path(), &b).is_err());
}
#[test]
fn upstream_config_and_preset_edits_keep_active_document_consistent() {
    let a = TempDataDir::new("cfg-a");
    let b = TempDataDir::new("cfg-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    let pull = |n| {
        let doc = serde_json::json!({"version":n});
        for (rel, v) in [
            (
                "presets/index.json",
                serde_json::json!({"items":[{"id":"a","updated_at":n}],"active_id":"a"}),
            ),
            (
                "presets/a.json",
                serde_json::json!({"id":"a","document":doc}),
            ),
            ("prompt_floors.json", doc),
        ] {
            write_atomic(&a.path().join(rel), v.to_string().as_bytes()).unwrap();
        }
        apply_sync_bundle(
            &dst,
            b.path(),
            &export_sync_bundle(&src, a.path(), "src").unwrap(),
        )
        .unwrap()
    };
    pull(1);
    pull(2);
    let read = |name: &str| {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(b.path().join(name)).unwrap())
            .unwrap()
    };
    assert_eq!(read("prompt_floors.json")["version"], 2);
    write_atomic(
        &b.path().join("presets/a.json"),
        br#"{"id":"a","document":{"version":5}}"#,
    )
    .unwrap();
    write_atomic(&b.path().join("prompt_floors.json"), br#"{"version":5}"#).unwrap();
    assert!(pull(3).conflicts > 0);
    assert_eq!(
        read("presets/a.json")["document"],
        read("prompt_floors.json")
    );
    assert_eq!(read("prompt_floors.json")["version"], 5);
}
#[test]
fn paths_reject_linked_backups_and_media() {
    #[cfg(unix)]
    {
        let dir = TempDataDir::new("links");
        let dest = TempDataDir::new("dest");
        let db = Db::open(&dir.path().join("kedai.db"), dir.path()).unwrap();
        let src = export_sync_bundle(&db, dir.path(), "a").unwrap();
        for sub in ["backups", "avatars"] {
            std::os::unix::fs::symlink(dest.path(), dir.path().join(sub)).unwrap();
        }
        assert!(apply_sync_bundle(&db, dir.path(), &src).is_err());
        assert!(resolve_media_path(dir.path(), dir.path(), "avatars/a.png").is_err());
    }
}

#[test]
fn push_retains_unique_records_and_remaps_local_message_ids() {
    let mut parts = Vec::new();
    for id in ["a", "b"] {
        let root = TempDataDir::new("push-union");
        let db = Db::open(&root.path().join("kedai.db"), root.path()).unwrap();
        db.write().execute_batch(&format!("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('{id}','a','a','a.json','{{}}','T');
        INSERT INTO sessions VALUES('{id}','{id}','title','T','T');
        INSERT INTO messages(session_id,role,content,created_at) VALUES('{id}','user','body','T');
        INSERT INTO scope_variables VALUES('message','1','{{}}','T');")).unwrap();
        write_atomic(
            &root.path().join(format!("character_files/{id}/note.md")),
            b"abc",
        )
        .unwrap();
        write_atomic(
            &root.path().join("author_notes.json"),
            format!(r#"{{"{id}":"note"}}"#).as_bytes(),
        )
        .unwrap();
        parts.push(export_sync_bundle(&db, root.path(), id).unwrap());
    }
    let mut next = parts.pop().unwrap();
    next.retain_unselected(parts.pop().unwrap(), &SyncScope::full(), false)
        .unwrap();
    assert_eq!(next.characters.len(), 2);
    assert_eq!(next.sessions.len(), 2);
    assert_ne!(
        next.sessions[0].messages[0].source_id,
        next.sessions[1].messages[0].source_id
    );
    assert_eq!(next.portable.files.len(), 2);
    assert_eq!(next.portable.variables.len(), 2);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&next.config_files["author_notes.json"])
            .unwrap()
            .as_object()
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn unchanged_session_clock_can_propagate_variable_deletions() {
    let a = TempDataDir::new("vars-a");
    let b = TempDataDir::new("vars-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    src.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','a','a','a.json','{}','T');
    INSERT INTO sessions VALUES('s','c','s','T','T');
    INSERT INTO session_vars VALUES('s','x','foo','T');
    INSERT INTO session_assistant_vars VALUES('s','{}','T');").unwrap();
    let pull = || {
        apply_sync_bundle(
            &dst,
            b.path(),
            &export_sync_bundle(&src, a.path(), "a").unwrap(),
        )
        .unwrap()
    };
    pull();
    src.write()
        .execute_batch("DELETE FROM session_vars;DELETE FROM session_assistant_vars;")
        .unwrap();
    pull();
    assert_eq!(dst.write().query_row("SELECT (SELECT count(*) FROM session_vars)+(SELECT count(*) FROM session_assistant_vars)",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}
#[test]
fn malformed_media_or_incomplete_preset_does_not_replace_good_data() {
    let a = TempDataDir::new("media-invalid");
    let db = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let mut bundle = export_sync_bundle(&db, a.path(), "a").unwrap();
    bundle.portable.presets.insert(
        "index".into(),
        r#"{"items":[],"character_bindings":{"c":"lost"}}"#.into(),
    );
    assert!(apply_sync_bundle(&db, a.path(), &bundle).is_err());
}

#[test]
fn unreadable_media_is_not_an_empty_manifest() {
    let root = TempDataDir::new("invalid-media");
    std::fs::write(root.path().join("avatars"), "blocked").unwrap();
    assert!(scan_media_manifest_scoped(root.path(), root.path(), "", true, false).is_err());
}
#[test]
fn unexpected_lan_scope_does_not_allow_mirror() {
    let root = TempDataDir::new("invalid-scope");
    let db = Db::open(&root.path().join("kedai.db"), root.path()).unwrap();
    let b = export_sync_bundle(&db, root.path(), "a").unwrap();
    let mut value = serde_json::to_value(b).unwrap();
    value["included_scope"] = serde_json::json!({"configs":true});
    let result = serde_json::from_value::<SyncBundle>(value);
    if let Ok(b) = result {
        assert!(apply_sync_bundle_mirror(&db, root.path(), &b).is_err());
    }
}

#[test]
fn lan_media_and_rows_share_rollback_and_receiver_scope() {
    let a = TempDataDir::new("lan-a");
    let b = TempDataDir::new("lan-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    write_atomic(&a.path().join("avatars/a.png"), b"changed").unwrap();
    write_atomic(&b.path().join("avatars/a.png"), b"original").unwrap();
    write_atomic(&b.path().join("avatars/old.png"), b"remove").unwrap();
    let mut bundle = export_sync_bundle(&src, a.path(), "src").unwrap();
    let images = b.path().join("images");
    assert_eq!(
        bundle
            .attach_lan_media(a.path(), &a.path().join("images"), &SyncManifest::default())
            .unwrap(),
        1
    );
    let apply = |scope| bundle.receive_lan(&dst, b.path(), &images, &scope, true);
    assert!(apply(SyncScope::default()).is_err());
    std::fs::write(b.path().join("backups"), b"blocked").unwrap();
    assert!(apply(SyncScope::full()).is_err());
    assert_eq!(
        std::fs::read(b.path().join("avatars/a.png")).unwrap(),
        b"original"
    );
    assert!(b.path().join("avatars/old.png").exists());
    std::fs::remove_file(b.path().join("backups")).unwrap();
    let report = apply(SyncScope::full()).unwrap();
    assert_eq!(report.media_deleted, 1);
    assert_eq!(
        std::fs::read(b.path().join("avatars/a.png")).unwrap(),
        b"changed"
    );
    assert!(!b.path().join("avatars/old.png").exists());
}

#[test]
fn only_numeric_sampling_fields_leave_device_and_local_connections_survive() {
    let a = TempDataDir::new("sampling-a");
    let b = TempDataDir::new("sampling-b");
    let src = Db::open(&a.path().join("kedai.db"), a.path()).unwrap();
    let dst = Db::open(&b.path().join("kedai.db"), b.path()).unwrap();
    write_atomic(&a.path().join("settings.json"),br#"{"default_temperature":0.4,"default_top_p":0.8,"default_max_tokens":1000,"max_context_tokens":16000,"model":"private-model","system_prompt":"local-role"}"#).unwrap();
    write_atomic(
        &b.path().join("settings.json"),
        br#"{"model":"device-model"}"#,
    )
    .unwrap();
    let bundle = export_sync_bundle(&src, a.path(), "a").unwrap();
    let text = serde_json::to_string(&bundle).unwrap();
    assert!(!text.contains("private-model") && !text.contains("local-role"));
    assert!(text.contains("default_temperature"));
    apply_sync_bundle(&dst, b.path(), &bundle).unwrap();
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(b.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(stored["default_max_tokens"], 1000);
    assert_eq!(stored["model"], "device-model");
}

fn fixture(tag: &str, text: &str) -> (TempDataDir, Db) {
    let dir = TempDataDir::new(tag);
    let db = Db::open(&dir.path().join("kedai.db"), dir.path()).unwrap();
    let c = db.write();
    c.execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','c','c','c.json','{}','T');
      INSERT INTO sessions VALUES('s','c','s','T','T');").unwrap();
    c.execute(
        "INSERT INTO messages(session_id,role,content,created_at) VALUES('s','user',?1,'T')",
        [text],
    )
    .unwrap();
    drop(c);
    (dir, db)
}

#[test]
fn incomplete_wire_payload_cannot_authorize_deletion() {
    let (dir, db) = fixture("wire", "x");
    let b = export_sync_bundle(&db, dir.path(), "a").unwrap();
    let mut value = serde_json::to_value(&b).unwrap();
    for (part, field) in [
        ("", "sessions"),
        ("", "characters"),
        ("portable", "presets"),
        ("portable", "variables"),
        ("session", "session_vars"),
        ("session", "assistant_vars"),
    ] {
        let mut v = value.clone();
        let obj = match part {
            "" => &mut v,
            "session" => &mut v["sessions"][0],
            _ => &mut v[part],
        };
        obj.as_object_mut().unwrap().remove(field);
        assert!(
            decode_bundle_bytes(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{field}"
        );
    }
    value.as_object_mut().unwrap().remove("portable");
    let old = decode_bundle_bytes(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(apply_sync_bundle_mirror(&db, dir.path(), &old).is_err());
    apply_sync_bundle(&db, dir.path(), &old).unwrap();
}

#[test]
fn mirror_retires_only_selected_variables_and_contracts() {
    let (dir, db) = fixture("scope-vars", "x");
    let scope = SyncScope {
        configs: false,
        characters_worldbooks: false,
        ..SyncScope::full()
    };
    let b = export_sync_bundle_scoped(&db, dir.path(), "a", &scope).unwrap();
    db.write().execute_batch("INSERT INTO scope_variables VALUES('chat','s','{}','T'),('message','1','{}','T'),('global','','{}','T'),('character','c','{}','T');
        INSERT INTO kaleido_state(session_id,contract_version,stat_data,meta_json,updated_at) VALUES('s',1,'{}','{}','T');").unwrap();
    apply_sync_bundle_mirror_scoped(&db, dir.path(), &b, &scope).unwrap();
    let c = db.write();
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM scope_variables WHERE scope IN ('chat','message')",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        c.query_row("SELECT COUNT(*) FROM scope_variables", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        c.query_row("SELECT COUNT(*) FROM kaleido_state", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn mirror_config_push_keeps_remote_branch_coordinates() {
    let (dir, db) = fixture("scope-branch", "x");
    let mut old = export_sync_bundle(&db, dir.path(), "a").unwrap();
    let raw = r#"{"child":{"parent_session_id":"s","fork_from_message_id":1}}"#;
    old.config_files
        .insert("branch_meta.json".into(), raw.into());
    let scope = SyncScope {
        chats_and_usage: false,
        ..SyncScope::full()
    };
    let mut new = export_sync_bundle_scoped(&db, dir.path(), "b", &scope).unwrap();
    new.retain_unselected(old, &scope, true).unwrap();
    assert_eq!(
        new.config_files.get("branch_meta.json").map(String::as_str),
        Some(raw)
    );
}

#[test]
fn divergent_sessions_converge_in_both_directions() {
    let (a, src) = fixture("fork-left", "a");
    let (b, dst) = fixture("fork-right", "b");
    for _ in 0..3 {
        for (l, r, dl, dr) in [(&src, &dst, &a, &b), (&dst, &src, &b, &a)] {
            let bundle = export_sync_bundle(l, dl.path(), "send").unwrap();
            apply_sync_bundle(r, dr.path(), &bundle).unwrap();
        }
    }
    for db in [&src, &dst] {
        assert_eq!(
            db.write()
                .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
    }
}

#[test]
fn same_id_on_different_characters_is_a_fork() {
    let (a, src) = fixture("fork-c1", "x");
    let (b, dst) = fixture("fork-c2", "x");
    dst.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('d','d','d','d.json','{}','T');UPDATE sessions SET character_id='d';").unwrap();
    let bundle = export_sync_bundle(&src, a.path(), "a").unwrap();
    let report = apply_sync_bundle(&dst, b.path(), &bundle).unwrap();
    assert_eq!(report.forks, 1);
    assert_eq!(
        dst.write()
            .query_row(
                "SELECT COUNT(DISTINCT character_id) FROM sessions",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn mirror_chat_push_does_not_break_unselected_branch_references() {
    let (dir, db) = fixture("push-branch", "x");
    let mut old = export_sync_bundle(&db, dir.path(), "a").unwrap();
    old.config_files.insert(
        "branch_meta.json".into(),
        r#"{"child":{"parent_session_id":"s","fork_from_message_id":1}}"#.into(),
    );
    db.write()
        .execute_batch("UPDATE messages SET id=73")
        .unwrap();
    let scope = SyncScope {
        configs: false,
        ..SyncScope::full()
    };
    let mut new = export_sync_bundle_scoped(&db, dir.path(), "b", &scope).unwrap();
    new.retain_unselected(old, &scope, true).unwrap();
    let map: serde_json::Value =
        serde_json::from_str(&new.config_files["branch_meta.json"]).unwrap();
    assert_eq!(map["child"]["fork_from_message_id"], 73);
}

#[test]
fn merge_push_refreshes_active_preset_and_retains_displaced_copy() {
    let (dir, db) = fixture("preset-collision", "x");
    let mut old = export_sync_bundle(&db, dir.path(), "old").unwrap();
    let mut local = old.clone();
    for (b, n) in [(&mut old, 1), (&mut local, 2)] {
        b.portable.presets.insert(
            "index".into(),
            serde_json::json!({"items":[{"id":"p"}],"active_id":"p"}).to_string(),
        );
        b.portable.presets.insert(
            "p".into(),
            serde_json::json!({"id":"p","document":{"version":n}}).to_string(),
        );
    }
    assert_eq!(
        local
            .prepare_push(old, &SyncScope::full(), false, dir.path())
            .unwrap(),
        1
    );
    apply_sync_bundle(&db, dir.path(), &local).unwrap();
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("presets/p.json")).unwrap()).unwrap();
    assert_eq!(stored["document"]["version"], 2);
    assert!(dir.path().join("backups/sync-conflicts").is_dir());
}
