use super::*;
use crate::models::db::Db;
use crate::utils::test_support::TempDataDir;
use std::fs;

mod portable;
#[cfg(not(target_os = "android"))]
mod recovery;
const PASS: &[u8] = b"synthetic library example";
fn sample() -> TempDataDir {
    let root = TempDataDir::new("sample_library");
    let db = Db::open(&root.join("kedai.db"), &root).unwrap();
    db.write().execute_batch("INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('c','示例','示例','characters/c.json','{}','T');
    INSERT INTO sessions VALUES('s','c','样例对话','T','T');
    INSERT INTO messages(session_id,role,content,created_at) VALUES('s','user','窗边的一棵树','T');").unwrap();
    fs::create_dir_all(root.join("characters")).unwrap();
    fs::write(root.join("characters/c.json"), b"{}").unwrap();
    fs::create_dir_all(root.join("images")).unwrap();
    fs::write(root.join("images/test.png"), b"synthetic picture").unwrap();
    fs::write(root.join("settings.json"), b"{}").unwrap();
    root
}
#[test]
fn data_guard_new_archives_exclude_every_web_patch_directory() {
    let root = sample();
    for plugin_root in ["mori-extensions-v1", "MORI-EXTENSIONS-V1", "plugins"] {
        fs::create_dir_all(root.join(plugin_root)).unwrap();
        fs::write(root.join(plugin_root).join("plugin.js"), b"fixture").unwrap();
    }
    for name in ["active", "prev-old", "staging-new"] {
        let folder = root.join("web-patches").join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("index.html"), b"obsolete").unwrap();
    }
    let mut names = vec![];
    walk(&root, &root, &mut names, true).unwrap();
    assert!(names.iter().all(|name| !name.starts_with("web-patches/")));
    let backup = create(&root, PASS).unwrap();
    let restored = unpack(&root, &backup, PASS).unwrap();
    assert!(!restored.dir.path().join("web-patches").exists());
    for plugin_root in ["mori-extensions-v1", "MORI-EXTENSIONS-V1", "plugins"] {
        assert!(!restored.dir.path().join(plugin_root).exists());
        assert!(root.join(plugin_root).join("plugin.js").is_file());
    }
    assert!(root.join("web-patches/active/index.html").is_file());
}

#[test]
fn encrypts_and_preserves_library() {
    let root = sample();
    let bytes = create(&root, PASS).unwrap();
    assert!(!bytes.windows(6).any(|x| x == b"SQLite"));
    assert!(!bytes.windows(9).any(|x| x == b"synthetic"));
}

#[test]
fn android_manual_status_requires_local_writable_library() {
    let src = sample();
    let mut c = crate::config::test_config();
    c.data_dir = src.to_path_buf();
    let status = routes::android_status(&c).unwrap();
    assert_eq!(
        status,
        serde_json::json!({
            "supported": true, "native_download": true, "external_dirs": true,
            "enabled": false, "items": []
        })
    );
    c.images_dir = src.join("images");
    c.imports_dir = src.join("imports");
    assert_eq!(routes::android_status(&c).unwrap()["external_dirs"], false);
    c.host = "0.0.0.0".into();
    assert!(routes::android_status(&c).is_none());
    c.host = "localhost".into();
    c.data_dir = src.join(DB);
    assert!(routes::android_status(&c).is_none());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let alias = TempDataDir::new("android_lib_alias");
        c.data_dir = alias.join("link");
        symlink(&*src, &c.data_dir).unwrap();
        assert!(routes::android_status(&c).is_none());
        c.data_dir = alias.join("readonly");
        fs::create_dir(&c.data_dir).unwrap();
        fs::set_permissions(&c.data_dir, fs::Permissions::from_mode(0o500)).unwrap();
        assert!(routes::android_status(&c).is_none());
    }
}

#[test]
fn android_manual_download_is_private_and_linux_can_restore_main_library() {
    let src = sample();
    let app = TempDataDir::new("android_cache");
    let cache = app.join("updates");
    fs::create_dir(&cache).unwrap();
    let mut c = crate::config::test_config();
    c.data_dir = src.to_path_buf();
    c.images_dir = app.join("external_images");
    c.imports_dir = app.join("external_imports");
    for dir in [&c.images_dir, &c.imports_dir] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("external.txt"), b"external").unwrap();
    }
    let downloads = TempDataDir::new("mock_downloads");
    let saved = downloads.join("renamed.mori");
    let result = routes::android_export(
        &c,
        std::str::from_utf8(PASS).unwrap(),
        Some("downloads"),
        cache.to_str().unwrap(),
        |name, path| {
            let encrypted = Path::new(path);
            assert!(name.ends_with(".mori"));
            assert!(encrypted.starts_with(&*app));
            let scratch = encrypted.parent().unwrap();
            assert_ne!(scratch, &*app);
            assert!(scratch.join(DB).is_file());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(scratch.metadata().unwrap().permissions().mode() & 0o077, 0);
                assert_eq!(
                    encrypted.metadata().unwrap().permissions().mode() & 0o077,
                    0
                );
            }
            fs::copy(encrypted, &saved).unwrap();
            Ok("下载/MoriTavern/renamed.mori".to_owned())
        },
    )
    .unwrap();
    assert_eq!(
        result,
        serde_json::json!({
            "ok": true, "location": "下载/MoriTavern/renamed.mori", "file_name": "renamed.mori"
        })
    );
    assert_eq!(fs::read_dir(&*app).unwrap().count(), 3);
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&*downloads).unwrap().count(), 1);
    let bytes = fs::read(saved).unwrap();
    assert!(!bytes.windows(6).any(|s| s == b"SQLite"));
    let target = TempDataDir::new("linux_library");
    let stage = unpack(&target, &bytes, PASS).unwrap();
    assert_eq!(stage.report.messages, 1);
    assert_eq!(stage.report.sessions, 1);
    assert!(stage.dir.path().join("characters/c.json").is_file());
    assert!(!stage.dir.path().join("external_images").exists());
    assert!(!stage.dir.path().join("external_imports").exists());
    assert!(!stage.dir.path().join("images/external.txt").exists());
    assert!(!stage.dir.path().join("imports/external.txt").exists());
}

#[test]
fn android_manual_download_rejects_invalid_requests_and_cleans_failed_save() {
    let src = sample();
    let app = TempDataDir::new("android_failed_cache");
    let cache = app.join("updates");
    fs::create_dir(&cache).unwrap();
    let mut c = crate::config::test_config();
    c.data_dir = src.to_path_buf();
    let pass = std::str::from_utf8(PASS).unwrap();
    let export = |c: &crate::config::AppConfig, p: &str, dest: Option<&str>| {
        routes::android_export(c, p, dest, cache.to_str().unwrap(), |_, _| panic!())
    };
    assert!(export(&c, pass, None).is_err());
    assert!(export(&c, pass, Some("share")).is_err());
    assert!(export(&c, "short", Some("downloads")).is_err());
    c.host = "0.0.0.0".into();
    assert!(export(&c, pass, Some("downloads")).is_err());
    c.host = "::1".into();
    let error = routes::android_export(
        &c,
        pass,
        Some("downloads"),
        cache.to_str().unwrap(),
        |_, path| {
            assert!(Path::new(path).is_file());
            Err("sensitive native detail".to_owned())
        },
    )
    .unwrap_err();
    assert!(!error.contains("sensitive"));
    assert_eq!(fs::read_dir(&*app).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    assert!(src.join(DB).is_file());
    fs::remove_file(src.join("characters/c.json")).unwrap();
    assert!(export(&c, pass, Some("downloads")).is_err());
    assert_eq!(fs::read_dir(&*app).unwrap().count(), 1);
}

#[test]
fn roundtrip_into_empty_directory_and_protect_original() {
    let src = sample();
    let target = TempDataDir::new("restore_empty");
    let live = target.join("data");
    fs::create_dir(&live).unwrap();
    let mut config = crate::config::test_config();
    config.data_dir = live.clone();
    let extensions = config.extension_private_dir().unwrap();
    fs::create_dir_all(&extensions).unwrap();
    fs::write(extensions.join("local-draft.js"), b"local").unwrap();
    fs::create_dir_all(src.join("mori-extensions-v1")).unwrap();
    fs::write(src.join("mori-extensions-v1/foreign.js"), b"inadmissible").unwrap();
    fs::write(live.join("untouched"), b"old").unwrap();
    let source = rusqlite::Connection::open(src.join("kedai.db")).unwrap();
    source
        .execute(
            "INSERT INTO script_authorizations VALUES('c','synthetic','T')",
            [],
        )
        .unwrap();
    let bytes = create(&src, PASS).unwrap();
    assert_eq!(
        source
            .query_row("SELECT count(*) FROM script_authorizations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(source);
    let before = unpack(&live, &bytes, PASS).unwrap();
    assert_eq!(before.report.sessions, 1);
    assert_eq!(before.report.messages, 1);
    assert!(!live.join("kedai.db").exists());
    prepare(&live, before).unwrap();
    assert_eq!(fs::read(live.join("untouched")).unwrap(), b"old");
    assert!(!live.join(".mori-library-id").exists());
    let old = activate(&live).unwrap().unwrap();
    let id = fs::read_to_string(live.join(".mori-library-id")).unwrap();
    assert_eq!(uuid::Uuid::parse_str(&id).unwrap().to_string(), id);
    assert!(!old.join(".mori-library-id").exists());
    let mut exported = Vec::new();
    walk(&live, &live, &mut exported, true).unwrap();
    assert!(!exported.iter().any(|name| name == ".mori-library-id"));
    assert_eq!(
        fs::read(extensions.join("local-draft.js")).unwrap(),
        b"local"
    );
    assert!(!live.join("mori-extensions-v1").exists());
    assert!(!extensions.join("foreign.js").exists());
    assert!(old.join("untouched").exists());
    assert_eq!(
        fs::read(live.join("images/test.png")).unwrap(),
        b"synthetic picture"
    );
    let db = Db::open(&live.join("kedai.db"), &live).unwrap();
    assert_eq!(
        db.write()
            .query_row("SELECT count(*) FROM script_authorizations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    let ok:i64=db.write().query_row("SELECT count(*) FROM characters c JOIN sessions s ON s.character_id=c.id JOIN messages m ON m.session_id=s.id WHERE c.id='c' AND s.id='s' AND m.content='窗边的一棵树'",[],|r|r.get(0)).unwrap();
    assert_eq!(ok, 1);
    drop(db);
    rollback(&live, &old).unwrap();
    assert_eq!(
        fs::read(extensions.join("local-draft.js")).unwrap(),
        b"local"
    );
    assert!(live.join("untouched").exists());
    assert!(activate(&live).unwrap().is_none());
}
#[test]
fn bad_archives_never_replace_live_files() {
    let src = sample();
    let bytes = create(&src, PASS).unwrap();
    assert!(unpack(&src, &bytes, b"incorrect example password").is_err());
    for n in [0, 4, bytes.len() - 1] {
        assert!(unpack(&src, &bytes[..n], PASS).is_err());
    }
    for i in [0, 9, 45, bytes.len() - 1] {
        let mut b = bytes.clone();
        b[i] ^= 1;
        assert!(unpack(&src, &b, PASS).is_err());
    }
    for name in [
        "../x",
        "x//y",
        "x/./y",
        "x/../../y",
        "/absolute",
        "x\\a",
        "c:dir",
        ".mori-master.key",
        "kedai.db-wal",
        ".mori-backups/a",
        "a\0b",
    ] {
        assert!(!allowed(name), "{name}");
    }
    assert!(src.join("kedai.db").exists());
}
#[test]
fn incomplete_or_modified_stage_cannot_be_activated() {
    let src = sample();
    let target = TempDataDir::new("restore_pending");
    let bytes = create(&src, PASS).unwrap();
    let stage = unpack(&target, &bytes, PASS).unwrap();
    let path = stage.dir.path().to_owned();
    prepare(&target, stage).unwrap();
    fs::write(path.join("images/test.png"), b"changed").unwrap();
    assert!(activate(&target).is_err());
    assert!(!target.join("kedai.db").exists());
    fs::remove_file(src.join("characters/c.json")).unwrap();
    assert!(create(&src, PASS).is_err());
}
#[cfg(unix)]
#[test]
fn rejects_links() {
    let root = sample();
    std::os::unix::fs::symlink(root.join("settings.json"), root.join("other.json")).unwrap();
    assert!(create(&root, PASS).is_err());
}
