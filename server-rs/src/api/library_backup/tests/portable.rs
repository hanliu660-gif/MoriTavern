use super::super::manual::{self, Platform};
use super::*;
use crate::config::AppConfig;

fn layouts() -> (TempDataDir, AppConfig) {
    let root = TempDataDir::new("manual-root");
    crate::data_location::ensure_root_layout(root.path()).unwrap();
    let dirs = crate::data_location::derived_paths(root.path());
    fs::create_dir_all(&dirs.images_dir).unwrap();
    let mut c = crate::config::test_config();
    c.data_root = Some(root.path().to_path_buf());
    c.data_dir = dirs.data_dir;
    c.images_dir = dirs.images_dir;
    c.imports_dir = dirs.imports_dir;
    (root, c)
}

#[test]
fn manual_capabilities_do_not_enable_restoration_or_scheduling() {
    let (_root, mut cfg) = layouts();
    let android = routes::android_capabilities(&cfg);
    assert_eq!(android["manual_export_supported"], true);
    assert_eq!(android["external_dirs"], true);
    assert_eq!(android["includes_external_dirs"], false);
    assert_eq!(android["restore_supported"], false);
    assert_eq!(android["auto_supported"], false);
    for platform in [Platform::Linux, Platform::Windows] {
        let status = manual::desktop_status(&cfg, platform);
        assert_eq!(status["manual_export_supported"], true);
        assert_eq!(status["supported"], false);
        assert_eq!(status["restore_supported"], false);
        assert_eq!(status["auto_supported"], false);
        assert_eq!(status["includes_external_dirs"], true);
        for k in ["restore_reason", "auto_reason"] {
            assert!(status[k].as_str().is_some_and(|s| !s.is_empty()));
        }
    }
    cfg.data_root = None;
    cfg.images_dir = cfg.data_dir.join("images");
    cfg.imports_dir = cfg.data_dir.join("imports");
    let windows = manual::desktop_status(&cfg, Platform::Windows);
    assert_eq!(windows["manual_export_supported"], true);
    assert_eq!(windows["restore_supported"], false);
    let linux = manual::desktop_status(&cfg, Platform::Linux);
    assert_eq!(linux["manual_export_supported"], true);
    assert_eq!(linux["auto_supported"], true);
    assert_eq!(linux["restore_supported"], true);
    cfg.host = "0.0.0.0".into();
    assert_eq!(
        manual::desktop_status(&cfg, Platform::Linux)["manual_export_supported"],
        false
    );
}

#[test]
fn derived_root_exports_media_as_legacy_files_and_never_walks_its_parent() {
    let (root, cfg) = layouts();
    let restored = TempDataDir::new("manual-stage");
    let db = Db::open(&cfg.data_dir.join(DB), &cfg.data_dir).unwrap();
    let name = "mori-art-0dbaab6d-8c94-45f2-b5af-4f84e8908512.png";
    fs::write(cfg.images_dir.join(name), b"picture").unwrap();
    fs::create_dir_all(cfg.imports_dir.join("书架")).unwrap();
    fs::write(cfg.imports_dir.join("书架/卡片.txt"), b"archive").unwrap();
    fs::write(root.join("outputs/foreign"), b"other output").unwrap();
    fs::write(root.join("private"), b"outside").unwrap();
    fs::create_dir_all(cfg.data_dir.join("images")).unwrap();
    fs::write(cfg.data_dir.join("images/old.png"), b"legacy").unwrap();
    let bytes = archive::create_manual(&cfg, PASS).unwrap();
    let stage = archive::unpack(restored.path(), &bytes, PASS).unwrap();
    let path = stage.dir.path();
    assert_eq!(
        fs::read(path.join("images").join(name)).unwrap(),
        b"picture"
    );
    assert_eq!(fs::read(path.join("images/old.png")).unwrap(), b"legacy");
    assert_eq!(
        fs::read(path.join("imports/书架/卡片.txt")).unwrap(),
        b"archive"
    );
    assert!(!path.join("outputs").exists());
    assert!(!path.join("private").exists());
    assert!(cfg.images_dir.join(name).is_file());
    drop(db);
}

#[test]
fn images_appear_on_first_use_but_referenced_pictures_must_not_be_silently_skipped() {
    let (_root, cfg) = layouts();
    let db = Db::open(&cfg.data_dir.join(DB), &cfg.data_dir).unwrap();
    fs::remove_dir(&cfg.images_dir).unwrap();
    assert!(manual::sources(&cfg).is_ok());
    db.write().execute_batch(r#"
      INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at) VALUES('x','角色','角色','x.json','{}','T');
      INSERT INTO sessions VALUES('s','x','示例','T','T');
      INSERT INTO messages(session_id,role,content,extra,created_at) VALUES('s','assistant','示例','{"generated_images":[{"items":[{"id":"old.png"}]}]}','T');
    "#).unwrap();
    assert!(manual::sources(&cfg).is_err());
}

#[test]
fn unknown_roots_invalid_names_and_aliases_cannot_enter_the_export() {
    let (root, mut c) = layouts();
    let images = c.images_dir.clone();
    for invalid in [
        root.join("other"),
        root.join("outputs"),
        root.join("data/images"),
        PathBuf::from("relative"),
    ] {
        c.images_dir = invalid;
        assert!(manual::sources(&c).is_err());
    }
    c.images_dir = images;
    let wrong = c.data_root.take();
    assert!(manual::sources(&c).is_err());
    c.data_root = wrong;
    fs::write(c.images_dir.join("file.PNG"), b"outside").unwrap();
    fs::create_dir_all(c.data_dir.join("images")).unwrap();
    for name in ["file.PNG", "File.png", "file.png."] {
        let duplicate = c.data_dir.join("images").join(name);
        fs::write(&duplicate, b"inside").unwrap();
        assert!(manual::sources(&c).is_err());
        assert_eq!(fs::read(&duplicate).unwrap(), b"inside");
        fs::remove_file(duplicate).unwrap();
    }
    fs::create_dir(c.data_dir.join("images/file.PNG")).unwrap();
    assert!(manual::sources(&c).is_err());
}

#[cfg(unix)]
#[test]
fn manual_rejects_symlinks_at_every_level() {
    use std::os::unix::fs::symlink;
    let (root, c) = layouts();
    let foreign = TempDataDir::new("external-folder");
    fs::write(foreign.join("secret.txt"), b"excluded").unwrap();
    symlink(foreign.join("secret.txt"), c.images_dir.join("file.png")).unwrap();
    assert!(manual::sources(&c).is_err());
    fs::remove_file(c.images_dir.join("file.png")).unwrap();
    fs::rename(root.join("outputs"), root.join("alternate")).unwrap();
    symlink(root.join("alternate"), root.join("outputs")).unwrap();
    assert!(manual::sources(&c).is_err());
    assert_eq!(
        manual::desktop_status(&c, Platform::Linux)["manual_export_supported"],
        false
    );
}
