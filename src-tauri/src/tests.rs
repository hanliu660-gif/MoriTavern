#![cfg(test)]
use super::*;

#[cfg(desktop)]
fn temp_dir(tag: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("mori-desktop-{tag}-{stamp}"));
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn android_library_activation_requires_healthy_database_at_exact_location() {
    let path = Path::new("/private/libraries/new/data");
    let mut health = serde_json::json!({
        "ok": true, "dependencies": { "db": "ok" }, "data_dir": path
    });
    assert!(android_library_ready(&health, path));
    assert!(!android_library_ready(&health, Path::new("/private/data")));
    for status in [serde_json::json!("error"), serde_json::Value::Null] {
        health["dependencies"]["db"] = status;
        assert!(!android_library_ready(&health, path));
    }
    health["dependencies"]["db"] = "ok".into();
    health["ok"] = false.into();
    assert!(!android_library_ready(&health, path));
}

#[test]
fn desktop_portable_source_requires_consent_and_skips_configured_libraries() {
    let source = temp_dir("choice-source");
    let parent = temp_dir("choice-target");
    let target = parent.join("private");
    std::fs::create_dir_all(source.join("characters")).unwrap();
    assert!(choose_portable_library(&source, &target, || panic!("没有旧资料不应弹窗")).unwrap());
    std::fs::write(source.join("settings.json"), "{}").unwrap();
    assert!(!choose_portable_library(&source, &target, || PortableChoice::Cancel).unwrap());
    assert!(!target.exists());
    assert!(choose_portable_library(&source, &target, || PortableChoice::Empty).unwrap());
    assert!(!target.exists());
    assert!(choose_portable_library(&source, &target, || PortableChoice::Copy).unwrap());
    assert!(target.join("settings.json").is_file());
    assert!(source.join("settings.json").is_file());
    std::fs::write(target.join("kedai.db"), b"existing").unwrap();
    assert!(choose_portable_library(&source, &target, || panic!("已有资料不应弹窗")).unwrap());
    assert_eq!(std::fs::read(target.join("kedai.db")).unwrap(), b"existing");
    std::fs::remove_dir_all(source).unwrap();
    std::fs::remove_dir_all(parent).unwrap();
}

#[test]
fn desktop_copy_rejects_future_versions_without_activating_a_new_library() {
    let source = temp_dir("future-source");
    let target = temp_dir("future-target");
    rusqlite::Connection::open(source.join("kedai.db"))
        .unwrap()
        .execute_batch("PRAGMA user_version=999;")
        .unwrap();
    assert!(migrate_data_if_needed(&source, &target).is_err());
    assert!(!target.join("kedai.db").exists());
    assert!(source.join("kedai.db").exists());
    std::fs::remove_dir_all(source).unwrap();
    std::fs::remove_dir_all(target).unwrap();
}

#[test]
fn desktop_upgrade_rebases_both_paths_and_skips_executable_overlays() {
    let source = temp_dir("portable-source");
    let target = temp_dir("portable-target");
    for name in [
        "web-patches/active/index.html",
        "mori-extensions-v1/draft.js",
        "plugins/old.js",
        "imports/mori-extensions-v1/fixture.txt",
        ".mori-restore/input",
        ".mori-restore-new",
        ".mori-library-id",
        "characters/a.json",
        "avatars/a.png",
    ] {
        let path = source.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"sample").unwrap();
    }
    rusqlite::Connection::open(source.join("kedai.db"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE characters (id TEXT PRIMARY KEY,file_path TEXT,avatar_path TEXT);
         INSERT INTO characters VALUES ('1','/former/a.json','/former/a.png');
         CREATE TABLE script_authorizations(character_id TEXT PRIMARY KEY);
         INSERT INTO script_authorizations VALUES ('1');",
        )
        .unwrap();
    migrate_data_if_needed(&source, &target).unwrap();
    assert!(!target.join("web-patches").exists());
    assert!(!target.join("mori-extensions-v1").exists());
    assert!(!target.join("plugins").exists());
    assert!(target
        .join("imports/mori-extensions-v1/fixture.txt")
        .exists());
    assert!(!target.join(".mori-restore").exists());
    assert!(!target.join(".mori-restore-new").exists());
    assert!(!target.join(".mori-library-id").exists());
    let paths: (String, String) = rusqlite::Connection::open(target.join("kedai.db"))
        .unwrap()
        .query_row("SELECT file_path,avatar_path FROM characters", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(PathBuf::from(paths.0), target.join("characters/a.json"));
    assert_eq!(PathBuf::from(paths.1), target.join("avatars/a.png"));
    let grants = |dir: &Path| {
        rusqlite::Connection::open(dir.join("kedai.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM script_authorizations", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
    };
    assert_eq!(grants(&source), 1);
    assert_eq!(grants(&target), 0);
    assert_eq!(
        rusqlite::Connection::open(target.join("kedai.db"))
            .unwrap()
            .query_row(
                "SELECT length(value) FROM backfill_meta WHERE key='script-trust-v1:1'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        36
    );
    assert!(source.join("web-patches/active/index.html").exists());
    let _ = std::fs::remove_dir_all(source);
    let _ = std::fs::remove_dir_all(target);
}

#[test]
fn windows_cleanup_touches_only_updater_backups() {
    for name in ["MoriTavern.old.exe", "MoriTavern.old.1783000000.exe"] {
        assert!(is_update_backup(name));
    }
    for name in [
        "MoriTavern.old-notes.exe",
        "MoriTavern.exe",
        "MoriTavern.new.exe",
        "MoriTavern.old..exe",
        "other.old.exe",
    ] {
        assert!(!is_update_backup(name));
    }
}

#[test]
fn migration_copies_once_and_keeps_source() {
    let source = temp_dir("source");
    let target = temp_dir("target");
    std::fs::write(source.join("settings.json"), "{}").unwrap();
    std::fs::create_dir_all(source.join("characters")).unwrap();
    std::fs::write(source.join("characters/card.json"), "{}").unwrap();
    let source_db = source.join("kedai.db");
    let connection = rusqlite::Connection::open(&source_db).unwrap();
    connection
        .execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE snapshot_test(value TEXT); INSERT INTO snapshot_test VALUES('WAL 中的数据');")
        .unwrap();

    assert_eq!(migrate_data_if_needed(&source, &target).unwrap(), 2);
    assert!(source.join("settings.json").is_file(), "迁移不得删除源数据");
    assert!(target.join("settings.json").is_file());
    assert!(target.join("characters/card.json").is_file());
    let migrated = rusqlite::Connection::open(target.join("kedai.db")).unwrap();
    assert_eq!(
        migrated
            .query_row("SELECT COUNT(*) FROM snapshot_test", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        1,
        "迁移必须通过 backup API 包含尚在 WAL 中的数据"
    );
    assert!(target.join(".migration-v1").is_file());

    std::fs::write(source.join("new.json"), "new").unwrap();
    assert_eq!(migrate_data_if_needed(&source, &target).unwrap(), 0);
    assert!(
        !target.join("new.json").exists(),
        "重复运行不得覆盖或追加目标数据"
    );

    std::fs::remove_dir_all(source).ok();
    std::fs::remove_dir_all(target).ok();
}

#[test]
fn migration_never_overwrites_existing_target_data() {
    let source = temp_dir("used-source");
    let target = temp_dir("used-target");
    std::fs::write(source.join("settings.json"), "source").unwrap();
    std::fs::write(target.join("settings.json"), "target").unwrap();

    assert_eq!(migrate_data_if_needed(&source, &target).unwrap(), 0);
    assert_eq!(
        std::fs::read_to_string(target.join("settings.json")).unwrap(),
        "target"
    );

    std::fs::remove_dir_all(source).ok();
    std::fs::remove_dir_all(target).ok();
}

#[test]
fn service_url_uses_loopback_for_unspecified_bind_host() {
    let mut config = mori_server::config::AppConfig::from_env();
    config.host = "0.0.0.0".into();
    config.port = 4321;
    assert_eq!(service_url(&config), "http://127.0.0.1:4321/");
    for host in ["::", "::1"] {
        config.host = host.into();
        assert_eq!(service_url(&config), "http://[::1]:4321/");
    }
}

#[cfg(desktop)]
#[test]
fn close_request_guard_never_forces_on_a_double_click() {
    use std::time::{Duration, Instant};
    let guard = ExitGuard::default();
    let now = Instant::now();
    let after = |ms| now + Duration::from_millis(ms);
    assert_eq!(guard.request(now), CloseAction::AskWeb(1));
    for ms in [1, 230, 1499] {
        assert_eq!(guard.request(after(ms)), CloseAction::Ignore);
    }
    // 从首次按下开始计时，连击不能让无响应的窗口永远关不掉。
    assert_eq!(guard.request(after(1500)), CloseAction::AskNative(1));
    assert_eq!(guard.request(after(5000)), CloseAction::Ignore);
    assert!(guard.answer(1, true));
    assert!(!guard.answer(1, true));
}

#[cfg(desktop)]
#[test]
fn close_request_guard_cancel_restarts_confirmation_even_after_long_delay() {
    use std::time::{Duration, Instant};
    let guard = ExitGuard::default();
    let now = Instant::now();
    assert_eq!(guard.request(now), CloseAction::AskWeb(1));
    guard.cancel();
    let later = now + Duration::from_secs(180);
    assert_eq!(guard.request(later), CloseAction::AskWeb(2));
    assert_eq!(guard.delivery_failed(1), CloseAction::Ignore);
    assert_eq!(guard.delivery_failed(2), CloseAction::AskNative(2));
    assert!(!guard.answer(2, false));
    assert_eq!(guard.request(later), CloseAction::AskWeb(3));
    assert!(!guard.answer(2, true));
}

#[cfg(desktop)]
#[test]
fn close_request_guard_ignores_a_stale_native_dialog() {
    let now = std::time::Instant::now();
    let guard = ExitGuard::default();
    assert_eq!(guard.request(now), CloseAction::AskWeb(1));
    assert_eq!(guard.delivery_failed(1), CloseAction::AskNative(1));
    // 网页恢复并取消时，已打开的原生确认失效，下一次关闭不继承上轮选择。
    guard.cancel();
    assert_eq!(guard.request(now), CloseAction::Ignore);
    assert!(!guard.answer(1, true));
    assert_eq!(guard.request(now), CloseAction::AskWeb(2));
    assert_eq!(guard.delivery_failed(2), CloseAction::AskNative(2));
    assert!(!guard.answer(1, true));
    assert!(guard.answer(2, true));
}

#[cfg(desktop)]
#[test]
fn close_request_guard_combines_simultaneous_requests() {
    let guard = ExitGuard::default();
    let now = std::time::Instant::now();
    let requests = |at| {
        std::thread::scope(|scope| {
            let batch = (0..6)
                .map(|_| scope.spawn(|| guard.request(at)))
                .collect::<Vec<_>>();
            batch
                .into_iter()
                .map(|thread| thread.join().expect("处理关闭请求"))
                .filter(|action| *action != CloseAction::Ignore)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(requests(now), [CloseAction::AskWeb(1)]);
    assert_eq!(
        requests(now + std::time::Duration::from_secs(2)),
        [CloseAction::AskNative(1)]
    );
    assert!(!guard.answer(1, false));
}

#[cfg(desktop)]
#[test]
fn readiness_requires_same_data_directory_and_explicit_health() {
    let expected = std::env::current_dir().unwrap();
    let valid = serde_json::json!({"ok": true, "dependencies": {"db":"ok"}, "data_dir": expected.join(".")});
    assert!(verify_instance_data_dir(&valid, &expected).is_ok());
    for body in [
        serde_json::json!({"ok": true, "data_dir": expected}),
        serde_json::json!({"ok": true, "dependencies": {"db":"error"}, "data_dir": expected}),
        serde_json::json!({"ok": false, "dependencies": {"db":"ok"}, "data_dir": expected}),
        serde_json::json!({"ok": true, "dependencies": {"db":"ok"}}),
    ] {
        assert!(verify_instance_data_dir(&body, &expected).is_err());
    }
    let other = serde_json::json!({"ok": true, "dependencies": {"db":"ok"}, "data_dir": expected.parent().unwrap()});
    assert!(verify_instance_data_dir(&other, &expected)
        .unwrap_err()
        .contains("另一数据目录"));
    assert!(verify_instance_data_dir(&serde_json::json!({"ok": true}), &expected).is_err());
    assert!(verify_instance_data_dir(
        &serde_json::json!({"ok": false, "data_dir": expected}),
        &expected
    )
    .is_err());
}

#[cfg(desktop)]
#[test]
fn a_restored_library_is_ready_only_at_its_committed_location() {
    use mori_server::data_location::{self, DataLocationPointer};
    let dir = temp_dir("committed");
    let new_root = dir.join("restored");
    let new_data = data_location::derived_paths(&new_root).data_dir;
    let file = dir.join("data-location.json");
    let mut config = mori_server::config::AppConfig::from_env();
    config.data_dir = dir.join("data");
    config.data_location_managed = true;
    config.data_location_pointer = Some(file.clone());
    std::fs::create_dir_all(&new_data).unwrap();
    assert!(!confirmed_location(&config, &new_data));
    data_location::write_pointer_to(&file, &DataLocationPointer::new(new_root)).unwrap();
    assert!(!confirmed_location(&config, &new_data));
    std::fs::write(new_data.join("kedai.db"), b"test-marker").unwrap();
    assert!(confirmed_location(&config, &new_data));
    assert!(!confirmed_location(&config, &dir.join("other")));
    let response =
        serde_json::json!({"ok": true, "dependencies": {"db":"ok"}, "data_dir": new_data});
    assert!(verify_instance_data_dir(&response, &new_data).is_ok());
    assert!(verify_instance_data_dir(&response, &dir).is_err());
    config.data_location_managed = false;
    assert!(!confirmed_location(&config, &new_data));
    config.data_location_managed = true;
    std::fs::write(file, b"bad").unwrap();
    assert!(!confirmed_location(&config, &new_data));
    std::fs::remove_dir_all(dir).unwrap();
}
