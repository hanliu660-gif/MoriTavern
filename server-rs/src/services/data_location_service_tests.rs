#![cfg(test)]

use super::*;
use crate::utils::test_support::TempDataDir;
use rusqlite::Connection;

#[test]
fn extension_roots_are_absolute_distinct_and_owned_by_real_config_layouts() {
    let root = TempDataDir::new("private-extension-roots");
    let mut config = crate::config::test_config();
    config.data_dir = root.join("data");
    assert_eq!(
        config.extension_private_dir().unwrap(),
        root.join("mori-extensions-v1")
    );
    let first = config.extension_private_dir().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    config.data_dir = root.join("libraries").join(&id).join("data");
    let private = config.extension_private_dir().unwrap();
    assert_eq!(
        private,
        root.join("libraries").join(&id).join("mori-extensions-v1")
    );
    assert_ne!(first, private);
    let mut roots = std::collections::HashSet::new();
    for name in ["first", "another", "data"] {
        config.data_dir = root.join(name);
        let dir = config.extension_private_dir().unwrap();
        assert_eq!(dir.parent(), Some(root.path()));
        assert!(!dir.starts_with(&config.data_dir));
        assert!(roots.insert(dir));
    }
    for invalid in [
        PathBuf::from("relative/data"),
        root.join("a/../data"),
        root.join("mori-extensions-v1"),
        root.join(".first.mori-extensions-v1"),
    ] {
        config.data_dir = invalid;
        assert!(config.extension_private_dir().is_err());
    }
    assert!(!first.exists(), "查询位置不应创建目录");
}

#[test]
fn device_move_preserves_only_local_private_files_and_rolls_back_on_failed_pointer() {
    for mode in ["ok", "used", "blocked", "pointer"] {
        let root = TempDataDir::new("move-private-extension");
        let source = root.join("original");
        let target = root.join("dest");
        let pointer = root.join("pointer");
        let mut config = crate::config::test_config();
        config.data_dir = source.join("data");
        config.images_dir = source.join("images");
        config.imports_dir = source.join("imports");
        fs::create_dir_all(config.data_dir.join("mori-extensions-v1")).unwrap();
        fs::write(
            config.data_dir.join("mori-extensions-v1/decoy.js"),
            b"ignore",
        )
        .unwrap();
        let local = config.extension_private_dir().unwrap();
        fs::create_dir_all(local.join("drafts")).unwrap();
        fs::write(local.join("drafts/v1.js"), b"keep").unwrap();
        fs::write(local.join("private.log"), b"keep").unwrap();
        let dest = target.join("mori-extensions-v1");
        if mode == "used" {
            fs::create_dir_all(&dest).unwrap();
            fs::write(dest.join("existing"), b"target").unwrap();
        }
        if mode == "blocked" {
            fs::create_dir_all(&target).unwrap();
            fs::write(&dest, b"not-dir").unwrap();
        }
        if mode == "pointer" {
            fs::create_dir_all(&pointer).unwrap();
        }
        let svc = DataLocationService::with_pointer_path(config, pointer.clone(), Arc::default());
        let result = svc.apply_to_root(&target);
        assert_eq!(result.is_ok(), mode == "ok", "{mode}");
        assert_eq!(fs::read(local.join("drafts/v1.js")).unwrap(), b"keep");
        assert!(!target.join("data/mori-extensions-v1").exists());
        if mode == "ok" {
            assert_eq!(fs::read(dest.join("drafts/v1.js")).unwrap(), b"keep");
            assert_eq!(fs::read(dest.join("private.log")).unwrap(), b"keep");
            assert!(!dest.join("decoy.js").exists());
        } else {
            assert!(!pointer.is_file());
            assert!(!dest.join("drafts/v1.js").exists());
            if mode == "used" {
                assert_eq!(fs::read(dest.join("existing")).unwrap(), b"target");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn device_move_refuses_read_only_target_and_private_symlinks() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    for mode in ["readonly", "nested", "linked", "linked_target"] {
        let root = TempDataDir::new("move-private-denied");
        let source = root.join("current");
        let pointer = root.join("pointer");
        let target = root.join("target");
        let mut cfg = crate::config::test_config();
        cfg.data_dir = source.join("data");
        cfg.imports_dir = source.join("imports");
        cfg.images_dir = source.join("images");
        fs::create_dir_all(&cfg.data_dir).unwrap();
        fs::create_dir_all(&target).unwrap();
        let local = cfg.extension_private_dir().unwrap();
        let reference = root.join("reference");
        fs::create_dir_all(&reference).unwrap();
        fs::write(reference.join("keep"), b"original").unwrap();
        if mode == "linked" {
            symlink(&reference, &local).unwrap();
        } else {
            fs::create_dir_all(&local).unwrap();
            fs::write(local.join("draft"), b"safe").unwrap();
        }
        if mode == "nested" {
            symlink(&reference, local.join("sub")).unwrap();
        }
        if mode == "linked_target" {
            symlink(&reference, target.join("mori-extensions-v1")).unwrap();
        }
        if mode == "readonly" {
            fs::set_permissions(&target, fs::Permissions::from_mode(0o555)).unwrap();
        }
        let svc = DataLocationService::with_pointer_path(cfg, pointer.clone(), Arc::default());
        let result = svc.apply_to_root(&target);
        if mode == "readonly" {
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(result.is_err(), "{mode}");
        assert!(!pointer.exists());
        assert_eq!(fs::read(reference.join("keep")).unwrap(), b"original");
        assert!(!reference.join("draft").exists());
    }
}

#[test]
fn android_import_only_activates_the_isolated_verified_library() {
    let root = TempDataDir::new("android-import");
    let current = root.join("data");
    fs::create_dir_all(&current).unwrap();
    fs::write(current.join("kedai.db"), b"original").unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let data = root.join("libraries").join(&id).join("data");
    fs::create_dir_all(data.join("characters")).unwrap();
    let open = || Connection::open(data.join("kedai.db")).unwrap();
    open()
        .execute_batch(
            "PRAGMA user_version=1;
         CREATE TABLE characters(id TEXT,file_path TEXT,avatar_path TEXT);
         CREATE TABLE sessions(id TEXT); CREATE TABLE messages(id TEXT);
         CREATE TABLE script_authorizations(character_id TEXT PRIMARY KEY);
         INSERT INTO script_authorizations VALUES ('example');
         INSERT INTO characters VALUES ('a','/old/characters/a.json',NULL);",
        )
        .unwrap();
    assert!(prepare_android_copy(root.path(), "../data").is_err());
    assert!(
        prepare_android_copy(root.path(), &id).is_err(),
        "缺角色文件"
    );
    assert_eq!(
        open()
            .query_row("SELECT count(*) FROM script_authorizations", [], |row| row
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        1,
        "失败的副本改写必须回滚"
    );
    fs::write(data.join("characters/a.json"), b"{}").unwrap();
    fs::create_dir_all(data.join("web-patches")).unwrap();
    assert!(
        prepare_android_copy(root.path(), &id).is_err(),
        "禁止旧补丁"
    );
    fs::remove_dir(data.join("web-patches")).unwrap();
    for marker in [".mori-restore-new", ".mori-library-id"] {
        fs::write(data.join(marker), b"foreign").unwrap();
        assert!(prepare_android_copy(root.path(), &id).is_err());
        fs::remove_file(data.join(marker)).unwrap();
    }
    let copied = prepare_android_copy(root.path(), &id).unwrap();
    assert_eq!(copied, data);
    assert_eq!(fs::read(current.join("kedai.db")).unwrap(), b"original");
    let (card, count): (String, i64) = open()
        .query_row(
            "SELECT file_path,(SELECT count(*) FROM script_authorizations) FROM characters",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(PathBuf::from(card), data.join("characters/a.json"));
    assert_eq!(count, 0);
    assert_eq!(
        open()
            .query_row(
                "SELECT length(value) FROM backfill_meta WHERE key='script-trust-v1:a'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        36
    );
    open().execute_batch("PRAGMA user_version=999;").unwrap();
    assert!(prepare_android_copy(root.path(), &id).is_err());
}

fn service_for(source: &TempDataDir, pointer: &Path) -> DataLocationService {
    let mut cfg = crate::config::test_config();
    cfg.data_dir = source.path().to_path_buf();
    cfg.images_dir = source.path().join("images");
    cfg.imports_dir = source.path().join("imports");
    cfg.data_location_pending = true;
    cfg.data_location_managed = true;
    DataLocationService::with_pointer_path(cfg, pointer.to_path_buf(), Arc::default())
}

#[test]
fn data_guard_migration_rebases_both_files_without_modifying_old_library() {
    use crate::models::db::Db;
    use crate::services::character_service::CharacterService;
    let source = TempDataDir::new("guard-old");
    let current = TempDataDir::new("guard-new");
    let root = current.join("library");
    let pointer = current.join("pointer.json");
    let old_card = source.join("characters/a.json");
    let old_avatar = source.join("avatars/a.png");
    {
        let db = Arc::new(Db::open(&source.join("kedai.db"), &source).unwrap());
        let _svc = CharacterService::new(db.clone(), source.to_path_buf());
        std::fs::write(&old_card, b"{}").unwrap();
        std::fs::write(&old_avatar, b"avatar").unwrap();
        db.write().execute(
            "INSERT INTO characters(id,name,chara_name,file_path,avatar_path,data_raw,created_at)
             VALUES ('a','a','a',?1,?2,'{}','T')",
            rusqlite::params![old_card.to_str(), old_avatar.to_str()],
        ).unwrap();
    }
    let patch = "web-patches/active/index.html";
    for dir in [source.to_path_buf(), source.join("imports")] {
        std::fs::create_dir_all(dir.join("web-patches/active")).unwrap();
        std::fs::write(dir.join(patch), b"legacy").unwrap();
    }
    let scope = uuid::Uuid::new_v4().to_string();
    fs::write(source.join(".mori-library-id"), &scope).unwrap();
    fs::write(source.join(".mori-restore-new"), b"old").unwrap();
    let svc = service_for(&source, &pointer);
    svc.apply_to_root(&root).unwrap();
    let new_data = root.join("data");
    assert!(!new_data.join("web-patches").exists());
    assert!(!new_data.join(".mori-restore-new").exists());
    assert_eq!(
        fs::read_to_string(new_data.join(".mori-library-id")).unwrap(),
        scope
    );
    assert_eq!(
        std::fs::read(root.join("imports").join(patch)).unwrap(),
        b"legacy"
    );
    assert!(source.join(patch).is_file());
    let db = Arc::new(Db::open(&new_data.join("kedai.db"), &new_data).unwrap());
    let cards = CharacterService::new(db, new_data.clone());
    let rec = cards.get("a").unwrap();
    assert_eq!(
        Path::new(&rec.file_path),
        new_data.join("characters/a.json")
    );
    assert_eq!(
        Path::new(rec.avatar_path.as_deref().unwrap()),
        new_data.join("avatars/a.png")
    );
    assert!(cards.delete("a"));
    assert!(!new_data.join("characters/a.json").exists());
    assert!(!new_data.join("avatars/a.png").exists());
    assert_eq!(std::fs::read(old_card).unwrap(), b"{}");
    assert_eq!(std::fs::read(old_avatar).unwrap(), b"avatar");
}

#[test]
fn data_guard_missing_asset_does_not_commit_library_pointer() {
    let source = TempDataDir::new("guard-missing");
    let target = TempDataDir::new("guard-target");
    let pointer = target.join("location.json");
    let db = crate::models::db::Db::open(&source.join("kedai.db"), &source).unwrap();
    db.write()
        .execute_batch(
            "INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at)
         VALUES ('a','a','a','Z:\\old\\characters\\a.json','{}','T')",
        )
        .unwrap();
    drop(db);
    assert!(service_for(&source, &pointer)
        .apply_to_root(&target.join("library"))
        .is_err());
    assert!(!pointer.exists());
}

#[test]
fn status_reports_pending_and_drives() {
    let source = TempDataDir::new("dl-status");
    let pointer_dir = TempDataDir::new("dl-status-ptr");
    let svc = service_for(&source, &pointer_dir.join("data-location.json"));
    let status = svc.status();
    assert!(status.pending, "测试配置默认 pending");
    assert!(!status.legacy_data);
    // 盘符枚举只在 Windows 有意义(`drive_exists` 探 `X:\`);Linux 档明确返回 None。
    #[cfg(windows)]
    assert!(status.default_drive.is_some(), "至少应给出默认盘");
    #[cfg(not(windows))]
    assert!(status.default_drive.is_none());
}

#[test]
fn rejects_invalid_drive() {
    let source = TempDataDir::new("dl-bad");
    let pointer_dir = TempDataDir::new("dl-bad-ptr");
    let svc = service_for(&source, &pointer_dir.join("p.json"));
    assert!(matches!(
        svc.apply("not-a-drive"),
        Err(DataLocationError::BadRequest(_))
    ));
    assert!(matches!(
        svc.apply("1"),
        Err(DataLocationError::BadRequest(_))
    ));
}

/// 用真实存在的临时盘符不现实,故只测「目标冲突」与目录/指针路径的纯逻辑。
#[test]
fn migration_copy_tree_skips_db_and_preserves_source() {
    let source = TempDataDir::new("dl-copy-src");
    let target = TempDataDir::new("dl-copy-dst");
    std::fs::write(source.join("settings.json"), "{}").unwrap();
    std::fs::write(source.join("kedai.db"), b"db").unwrap();
    std::fs::write(source.join("kedai.db-wal"), b"wal").unwrap();
    std::fs::create_dir_all(source.join("characters")).unwrap();
    std::fs::write(source.join("characters").join("c.json"), "{}").unwrap();
    std::fs::create_dir_all(source.join("images")).unwrap();
    std::fs::write(source.join("images").join("a.png"), b"png").unwrap();

    copy_tree(source.path(), target.path(), true).expect("复制失败");
    assert!(target.join("settings.json").is_file());
    assert!(!target.join("kedai.db").exists(), "DB 由快照单独写");
    assert!(!target.join("kedai.db-wal").exists());
    assert!(target.join("characters").join("c.json").is_file());
    assert!(!target.join("images").exists(), "skip_images 应排除 images");
    assert!(source.join("kedai.db").is_file(), "源必须保留");
    assert!(source.join("images").join("a.png").is_file());
}

/// 完整迁移:data(含 DB 快照) / outputs/images 分流入位,
/// 源保留 + 迁移标记,指针写入注入路径。
#[test]
fn migrates_into_root_layout_and_writes_pointer() {
    let source = TempDataDir::new("dl-migrate-src");
    let scratch = TempDataDir::new("dl-migrate-scratch");
    let pointer_dir = TempDataDir::new("dl-migrate-ptr");
    let root_parent = TempDataDir::new("dl-migrate-root");
    let root = root_parent.join("Kedai-Data");

    std::fs::write(source.join("settings.json"), "{}").unwrap();
    {
        let conn = Connection::open(source.join("kedai.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY);\
             INSERT INTO sessions (id) VALUES ('s1');",
        )
        .unwrap();
    }
    std::fs::create_dir_all(source.join("images")).unwrap();
    std::fs::write(source.join("images").join("a.png"), b"png").unwrap();
    std::fs::create_dir_all(scratch.join("t1").join("parts")).unwrap();
    std::fs::write(scratch.join("t1").join("parts").join("x.txt"), b"x").unwrap();

    let mut cfg = crate::config::test_config();
    cfg.data_dir = source.path().to_path_buf();
    cfg.images_dir = source.join("images");
    cfg.imports_dir = source.join("imports");
    let pointer_path = pointer_dir.join("data-location.json");
    let svc = DataLocationService::with_pointer_path(cfg, pointer_path.clone(), Arc::default());

    let out = svc.apply_to_root(&root).expect("迁移失败");
    assert!(out.migrated && out.restart_required);
    assert!(root.join("data").join("settings.json").is_file());
    assert!(
        !root.join("data").join("images").exists(),
        "images 应搬到 outputs"
    );
    assert!(root.join("outputs").join("images").join("a.png").is_file());
    assert!(
        !root.join("task-records").exists(),
        "新库不再建立任务工作区"
    );
    assert!(
        scratch.join("t1/parts/x.txt").is_file(),
        "旧记录保留在原位置"
    );
    assert!(root.join("imports").is_dir());

    let pointer = data_location::read_pointer_from(&pointer_path).expect("指针未写");
    assert_eq!(pointer.root, root);
    assert!(pointer.migrated_from.contains(&source.path().to_path_buf()));

    assert!(source.join("kedai.db").is_file(), "源必须保留");
    assert!(data_location::has_migrated_marker(source.path()));

    let check = Connection::open(root.join("data").join("kedai.db")).unwrap();
    let n: i64 = check
        .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(n, 1, "快照必须包含源库数据");
}

#[test]
fn absolute_paths_are_not_drive_selections() {
    let source = TempDataDir::new("dl-root-src");
    let pointer_dir = TempDataDir::new("dl-root-ptr");
    let root = pointer_dir.join("Kedai-Data");
    let pointer = pointer_dir.join("data-location.json");
    let svc = service_for(&source, &pointer);
    for path in [root.to_string_lossy().as_ref(), "relative/Kedai-Data"] {
        assert!(matches!(
            svc.apply(path),
            Err(DataLocationError::BadRequest(_))
        ));
    }
    assert!(!pointer.exists());
    assert!(!root.exists());
}

/// DATA-LOC-3（P2）：切盘后历史归档必须出现在新根的有效归档目录。
///
/// 旧实现只搬 data / outputs-images / task-records 三路，`imports_dir` 完全没处理：
/// 旧布局的归档随 `data/` 一起被搬到 `data/imports/`（不是有效目录），
/// 而从已选数据根切盘时归档留在原盘。两种情况新根 `imports/` 都是空的。
#[test]
fn migration_moves_imports_into_effective_archive_dir() {
    // 情形一：旧布局 —— 归档在 <data>/imports/ 里
    let source = TempDataDir::new("dl-imp-legacy-src");
    let pointer_dir = TempDataDir::new("dl-imp-legacy-ptr");
    let root_parent = TempDataDir::new("dl-imp-legacy-root");
    let root = root_parent.join("Kedai-Data");
    std::fs::write(source.join("settings.json"), "{}").unwrap();
    std::fs::create_dir_all(source.join("imports")).unwrap();
    std::fs::write(source.join("imports").join("conv.json"), b"legacy").unwrap();
    // 归档目录里允许出现 .log,不能套用数据目录的日志后缀过滤
    std::fs::write(source.join("imports").join("trace.log"), b"logfile").unwrap();

    let mut cfg = crate::config::test_config();
    cfg.data_dir = source.path().to_path_buf();
    cfg.images_dir = source.join("images");
    cfg.imports_dir = source.join("imports");
    let svc =
        DataLocationService::with_pointer_path(cfg, pointer_dir.join("p.json"), Arc::default());
    svc.apply_to_root(&root).expect("旧布局迁移失败");

    let target_imports = root.join("imports");
    assert_eq!(
        std::fs::read(target_imports.join("conv.json")).unwrap(),
        b"legacy",
        "旧布局归档必须落到新根的有效归档目录"
    );
    assert_eq!(
        std::fs::read(target_imports.join("trace.log")).unwrap(),
        b"logfile",
        "归档里的 .log 不能被日志过滤规则丢掉"
    );
    assert!(
        !root.join("data").join("imports").join("conv.json").exists(),
        "旧布局归档不得重复落到 data/imports"
    );
    assert!(
        source.join("imports").join("conv.json").is_file(),
        "源归档必须保留"
    );

    // 情形二：已选数据根 —— 归档在 data 目录之外
    let source2 = TempDataDir::new("dl-imp-selected-src");
    let imports2 = TempDataDir::new("dl-imp-selected-archive");
    let pointer_dir2 = TempDataDir::new("dl-imp-selected-ptr");
    let root_parent2 = TempDataDir::new("dl-imp-selected-root");
    let root2 = root_parent2.join("Kedai-Data");
    std::fs::write(source2.join("settings.json"), "{}").unwrap();
    std::fs::write(imports2.join("outside.json"), b"outside").unwrap();

    let mut cfg2 = crate::config::test_config();
    cfg2.data_dir = source2.path().to_path_buf();
    cfg2.images_dir = source2.join("images");
    cfg2.imports_dir = imports2.path().to_path_buf();
    let svc2 =
        DataLocationService::with_pointer_path(cfg2, pointer_dir2.join("p.json"), Arc::default());
    svc2.apply_to_root(&root2).expect("已选根迁移失败");

    assert_eq!(
        std::fs::read(root2.join("imports").join("outside.json")).unwrap(),
        b"outside",
        "data 目录之外的归档也必须搬进新根 imports"
    );
    assert!(imports2.join("outside.json").is_file(), "源归档必须保留");
}

#[test]
fn archived_legacy_records_do_not_block_migration_or_resume() {
    let source = TempDataDir::new("dl-legacy");
    let pointer_dir = TempDataDir::new("dl-legacy-ptr");
    let conn = Connection::open(source.join("kedai.db")).unwrap();
    conn.execute_batch(
        "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL);
        INSERT INTO tasks VALUES ('t1','running');",
    )
    .unwrap();
    drop(conn);
    let root = pointer_dir.join("MoriTavern-Data");
    let svc = service_for(&source, &pointer_dir.join("pointer.json"));
    assert!(svc.apply_to_root(&root).unwrap().migrated);
    assert!(!root.join("task-records").exists());
    for path in [source.join("kedai.db"), root.join("data/kedai.db")] {
        let db = Connection::open(path).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM tasks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}

/// DATA-LOC-2（P1）：目标盘已有用户数据时必须拒绝迁移。
///
/// `config::dir_has_user_data` 只认「设置 / 非内置角色 / 会话」，因此「只有已完成任务」
/// 的库会被判成空壳并整盘覆盖。本测试锁住四条独立的拒绝判据。
#[test]
fn rejects_migration_over_target_with_user_data() {
    /// 一种「目标盘已有用户数据」的形态。
    struct Case {
        label: &'static str,
        /// 目标库建表与插数的 SQL（空串表示不建库）。
        sql: &'static str,
        /// 额外在目标数据目录里造的文件（不建库的形态用）。
        make_files: fn(&Path),
    }

    let no_files: fn(&Path) = |_| {};
    let cases = [
        Case {
            label: "只有已完成任务",
            sql: "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL);\
                  INSERT INTO tasks (id, status) VALUES ('done-1','done');",
            make_files: no_files,
        },
        Case {
            label: "只有任务附件记录",
            sql: "CREATE TABLE task_attachments (id TEXT PRIMARY KEY, rel_path TEXT NOT NULL);\
                  INSERT INTO task_attachments (id, rel_path) VALUES ('a1','x.txt');",
            make_files: no_files,
        },
        Case {
            label: "只有任务事件",
            sql: "CREATE TABLE task_events (id INTEGER PRIMARY KEY, payload TEXT);\
                  INSERT INTO task_events (id, payload) VALUES (1,'{}');",
            make_files: no_files,
        },
        Case {
            label: "只有导入归档文件",
            sql: "",
            make_files: |data| {
                std::fs::create_dir_all(data.join("imports")).unwrap();
                std::fs::write(data.join("imports").join("old.txt"), b"user file").unwrap();
            },
        },
    ];

    for Case {
        label,
        sql,
        make_files,
    } in cases
    {
        let source = TempDataDir::new("dl-cover-src");
        let pointer_dir = TempDataDir::new("dl-cover-ptr");
        let root_parent = TempDataDir::new("dl-cover-root");
        let root = root_parent.join("Kedai-Data");
        std::fs::write(source.join("settings.json"), "{}").unwrap();

        // 在目标盘预先放一套「有用户数据」的数据目录
        let target_data = root.join(DATA_DIR_NAME);
        std::fs::create_dir_all(&target_data).unwrap();
        if !sql.is_empty() {
            let conn = Connection::open(target_data.join("kedai.db")).unwrap();
            conn.execute_batch(sql).unwrap();
        }
        make_files(&target_data);

        let mut cfg = crate::config::test_config();
        cfg.data_dir = source.path().to_path_buf();
        cfg.images_dir = source.join("images");
        cfg.imports_dir = source.join("imports");
        let svc =
            DataLocationService::with_pointer_path(cfg, pointer_dir.join("p.json"), Arc::default());

        let outcome = svc.apply_to_root(&root);
        assert!(
            matches!(outcome, Err(DataLocationError::BadRequest(_))),
            "目标有用户数据（{label}）时必须拒绝迁移,实际: {outcome:?}"
        );

        // 拒绝时目标内容与指针都不得改变
        assert!(
            target_data.join("kedai.db").is_file() || target_data.join("imports").is_dir(),
            "拒绝时不得删除目标已有内容（{label}）"
        );
        assert!(
            data_location::read_pointer_from(&pointer_dir.join("p.json")).is_none(),
            "拒绝时不得写指针（{label}）"
        );
    }
}

#[test]
fn sqlite_probe_detects_usable_directory_and_rejects_blocked_path() {
    let dir = TempDataDir::new("dl-sqlite-probe");
    let data = dir.path().join("data");
    probe_sqlite_support(&data).expect("临时目录应可承载 SQLite");
    assert!(!data.join("kedai.db").exists(), "探针文件必须清理");

    // 真实库路径被一个目录占住 → SQLite 无法建库
    let blocked = dir.path().join("blocked");
    std::fs::create_dir_all(blocked.join("kedai.db")).unwrap();
    assert!(
        probe_sqlite_support(&blocked).is_err(),
        "不可建库的目录必须报错"
    );
}

#[test]
fn sqlite_probe_keeps_existing_database_untouched() {
    let dir = TempDataDir::new("dl-sqlite-existing");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    Connection::open(data.join("kedai.db"))
        .unwrap()
        .execute_batch("CREATE TABLE keep(id INTEGER); INSERT INTO keep VALUES (7);")
        .unwrap();

    probe_sqlite_support(&data).expect("已有库应可读");
    let n: i64 = Connection::open(data.join("kedai.db"))
        .unwrap()
        .query_row("SELECT id FROM keep", [], |row| row.get(0))
        .unwrap();
    assert_eq!(n, 7, "探针不得改动已有库");
}

#[test]
fn fixed_paths_cannot_schedule_a_migration_that_restart_would_ignore() {
    let dir = crate::utils::test_support::TempDataDir::new("explicit-dir");
    let mut config = crate::config::test_config();
    config.data_dir = dir.join("old");
    config.images_dir = config.data_dir.join("images");
    config.imports_dir = config.data_dir.join("imports");
    fs::create_dir_all(&config.data_dir).unwrap();
    let pointer = dir.join("data-location.json");
    let svc = DataLocationService::with_pointer_path(config, pointer.clone(), Arc::default());
    assert!(!svc.status().managed);
    assert!(
        matches!(svc.apply("D"), Err(DataLocationError::BadRequest(reason)) if reason.contains("固定"))
    );
    assert!(!pointer.exists());
    assert!(!dir.join("Kedai-Data").exists());
}
