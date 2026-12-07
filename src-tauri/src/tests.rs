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
}

/// 二次关闭兜底(批次 5):关闭确认改前端弹窗后,前端不响应时窗口也必须关得掉。
/// 首次关闭交给前端弹确认框;第二次直接强退;用户取消后复位,回到确认流程。
#[cfg(desktop)]
#[test]
fn close_request_guard_forces_exit_only_on_second_request() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let flag = AtomicBool::new(false);
    assert!(
        !register_close_request(&flag),
        "首次关闭应交给前端弹确认框,不得直接退出"
    );
    assert!(
        register_close_request(&flag),
        "前端未响应时,第二次关闭必须强制退出(否则窗口关不掉)"
    );
    // 用户点了取消:复位后应恢复「先弹确认框」的行为,
    // 不得因上一轮的置位标记把下一次关闭直接放行
    reset_close_request(&flag);
    assert!(
        !register_close_request(&flag),
        "取消退出后应回到确认流程,而不是下一次点击就退出"
    );
    assert!(flag.load(Ordering::SeqCst), "复位后应被本次请求重新置位");
}

#[cfg(windows)]
#[test]
fn takeover_requires_same_data_directory_and_explicit_health() {
    let expected = std::env::current_dir().unwrap();
    let valid = serde_json::json!({"ok": true, "data_dir": expected.join(".")});
    assert!(verify_instance_data_dir(&valid, &expected).is_ok());
    let other = serde_json::json!({"ok": true, "data_dir": expected.parent().unwrap()});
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
