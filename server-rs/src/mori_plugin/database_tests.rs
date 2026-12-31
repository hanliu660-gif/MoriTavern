use super::*;
use crate::mori_plugin::tests::{files, manifest};
use crate::utils::test_support::TempDataDir;

struct Fixture {
    _dir: TempDataDir,
    path: std::path::PathBuf,
    request: Value,
    key: Value,
}

fn fixture() -> Fixture {
    let dir = TempDataDir::new("mori-plugin-state");
    let path = dir.path().join("local");
    let db = open(&path).unwrap();
    let (library_id, _) = status(&db).unwrap();
    let mut mf = manifest();
    mf["permissions"] = json!(["storage"]);
    let p = package::from_files(&files(&mf, "mori.storage.set('n',1);")).unwrap();
    let info = install(
        &db,
        &json!({"libraryId":library_id,"expectedRevision":null}),
        &p,
        &p.archive().unwrap(),
    )
    .unwrap();
    let grant = json!({"libraryId":library_id,"id":mf["id"],"permissions":["storage"],"revision":info["revision"]});
    let enabled = mutate(&db, Operation::Enable, &grant, false).unwrap();
    let key = json!({"libraryId":library_id,"id":mf["id"],"revision":enabled["revision"]});
    let mut request = key.clone();
    request["event"] = json!({"type":"start"});
    request["context"] = json!({"appearance":{"theme":"wood","dark":false,"mobile":true}});
    Fixture {
        _dir: dir,
        path,
        key,
        request,
    }
}

#[test]
fn late_success_and_failure_never_cross_disable_uninstall_or_safe_mode() {
    for operation in [
        Operation::Disable,
        Operation::Uninstall,
        Operation::SafeMode,
    ] {
        let f = fixture();
        let mut connection = open(&f.path).unwrap();
        let job = begin(&connection, &f.request).unwrap();
        assert!(matches!(
            begin(&connection, &f.request),
            Err(Failure {
                status: StatusCode::TOO_MANY_REQUESTS,
                ..
            })
        ));
        let mut mutation = f.key.clone();
        match operation {
            Operation::Uninstall => mutation["deleteData"] = json!(false),
            Operation::SafeMode => {
                mutation =
                    json!({"libraryId":f.key["libraryId"],"enabled":true,"expectedSafeMode":false})
            }
            _ => (),
        }
        handle(operation, &f.path, &mutation).unwrap();
        let late = json!({"storage":{"s.late":true}});
        for outcome in [Ok(late), Err(bad("临时失败"))] {
            let rejected = finish(&mut connection, &f.request, job.epoch, outcome).unwrap_err();
            assert_eq!(rejected.status, StatusCode::CONFLICT);
        }
        let row = find(&connection, "case.test").unwrap().unwrap();
        assert_eq!(row.info["enabled"], false);
        assert_eq!(row.info["failures"], 0);
        assert_eq!(row.storage, json!({}));
    }
}

#[test]
fn libraries_are_independent_and_storage_failure_rolls_back_the_whole_receipt() {
    let a = fixture();
    let b = fixture();
    let mut conn = open(&a.path).unwrap();
    let other = open(&b.path).unwrap();
    assert_ne!(status(&conn).unwrap().0, status(&other).unwrap().0);
    assert_eq!(
        handle(Operation::Source, &a.path, &b.key)
            .unwrap_err()
            .status,
        StatusCode::CONFLICT
    );
    let first = begin(&conn, &a.request).unwrap();
    let _second = begin(&other, &b.request).unwrap();
    let mut failed = find(&conn, "case.test").unwrap().unwrap().info;
    failed["failures"] = json!(1);
    save_info(&conn, "case.test", &failed).unwrap();
    conn.execute_batch("CREATE TRIGGER fail_final BEFORE UPDATE OF info ON plugins BEGIN SELECT RAISE(ABORT,'offline'); END;").unwrap();
    let answer = json!({"storage":{"s.n":42}});
    let issue = finish(&mut conn, &a.request, first.epoch, Ok(answer.clone())).unwrap_err();
    assert_eq!(issue.status, StatusCode::INTERNAL_SERVER_ERROR);
    let before = find(&conn, "case.test").unwrap().unwrap();
    assert_eq!(before.storage, json!({}));
    assert_eq!(before.info["failures"], 1);
    conn.execute_batch("DROP TRIGGER fail_final").unwrap();
    finish(&mut conn, &a.request, first.epoch, Ok(answer)).unwrap();
    assert_eq!(
        finish(
            &mut conn,
            &a.request,
            first.epoch,
            Ok(json!({"storage":{}}))
        )
        .unwrap_err()
        .status,
        StatusCode::CONFLICT
    );
    let after = find(&conn, "case.test").unwrap().unwrap();
    assert_eq!(after.info["failures"], 0);
    assert_eq!(after.storage["s.n"], 42);
    assert_eq!(
        find(&other, "case.test").unwrap().unwrap().storage,
        json!({})
    );
}

#[test]
fn concurrent_state_changes_only_accept_one_copy_of_a_revision() {
    let f = fixture();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let disable = || {
            barrier.wait();
            handle(Operation::Disable, &f.path, &f.key)
        };
        let a = scope.spawn(disable);
        let b = scope.spawn(disable);
        let replies = [a.join().unwrap(), b.join().unwrap()];
        assert_eq!(replies.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            replies
                .iter()
                .filter(|r| matches!(
                    r,
                    Err(Failure {
                        status: StatusCode::CONFLICT,
                        ..
                    })
                ))
                .count(),
            1
        );
    });
}

#[test]
fn tampered_archive_cannot_run_and_future_database_is_not_recreated() {
    let f = fixture();
    let db = open(&f.path).unwrap();
    let other = package::from_files(&files(&manifest(), "throw new Error();")).unwrap();
    db.execute("UPDATE plugins SET current=?1", [other.archive().unwrap()])
        .unwrap();
    assert!(begin(&db, &f.request).is_err());
    db.pragma_update(None, "user_version", 2).unwrap();
    assert!(open(&f.path).is_err());
    assert_eq!(status(&db).unwrap().0, f.key["libraryId"]);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[cfg(unix)]
#[test]
fn aliases_to_user_files_are_not_followed_or_modified() {
    use std::os::unix::fs::symlink;
    let dir = TempDataDir::new("plugin-links");
    let original = dir.path().join("preserve");
    fs::write(&original, b"keep").unwrap();
    for name in [
        "library.sqlite3",
        "library.sqlite3-journal",
        "library.sqlite3-wal",
        "library.sqlite3-shm",
    ] {
        let folder = dir.path().join(name);
        fs::create_dir(&folder).unwrap();
        symlink(&original, folder.join(name)).unwrap();
        assert!(open(&folder).is_err());
        assert_eq!(fs::read(&original).unwrap(), b"keep");
    }
    let folder = dir.path().join("linked");
    symlink(dir.path(), &folder).unwrap();
    assert!(open(&folder).is_err());
    assert!(
        !dir.path().join("library.sqlite3").exists() || dir.path().join("library.sqlite3").is_dir()
    );
}

#[cfg(unix)]
#[test]
fn platform_alias_of_parent_resolves_to_the_same_private_library() {
    use std::os::unix::fs::symlink;
    let dir = TempDataDir::new("mori-platform-alias");
    let actual = dir.path().join("platform");
    let alias = dir.path().join("compat");
    fs::create_dir_all(&actual).unwrap();
    symlink(&actual, &alias).unwrap();
    let direct = open(&actual.join("mori-extensions-v1")).unwrap();
    let redirected = open(&alias.join("mori-extensions-v1")).unwrap();
    assert_eq!(status(&direct).unwrap(), status(&redirected).unwrap());
}

#[test]
fn previous_package_must_be_the_approved_copy_even_for_identical_manifest() {
    let f = fixture();
    let db = open(&f.path).unwrap();
    let current = find(&db, "case.test").unwrap().unwrap().info;
    let mut next = current["manifest"].clone();
    next["version"] = json!("1.1.0");
    let upgraded = package::from_files(&files(&next, "")).unwrap();
    let state = install(
        &db,
        &json!({"libraryId":f.key["libraryId"],"expectedRevision":current["revision"]}),
        &upgraded,
        &upgraded.archive().unwrap(),
    )
    .unwrap();
    let mut rollback = f.key.clone();
    rollback["revision"] = state["revision"].clone();
    let changed = package::from_files(&files(
        &current["manifest"],
        "mori.storage.set('new',true);",
    ))
    .unwrap();
    db.execute(
        "UPDATE plugins SET previous=?1",
        [changed.archive().unwrap()],
    )
    .unwrap();
    assert!(handle(Operation::Rollback, &f.path, &rollback).is_err());
    assert_eq!(
        find(&db, "case.test").unwrap().unwrap().info["manifest"]["version"],
        "1.1.0"
    );
}
