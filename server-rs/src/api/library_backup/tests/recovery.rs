use super::super::manual::{self, Platform};
use super::*;
use crate::{
    config::{test_config, AppConfig},
    data_location::{self, DataLocationPointer},
};

fn internal() -> (TempDataDir, AppConfig) {
    let home = TempDataDir::new("recover_user");
    let mut cfg = test_config();
    cfg.data_dir = home.join("data");
    cfg.data_location_managed = true;
    cfg.data_location_pointer = Some(home.join("data-location.json"));
    cfg.images_dir = cfg.data_dir.join("images");
    cfg.imports_dir = cfg.data_dir.join("imports");
    fs::create_dir(&cfg.data_dir).unwrap();
    (home, cfg)
}
#[test]
fn private_mobile_libraries_only_restore_in_place_without_enabling_jobs() {
    let (_home, mut cfg) = internal();
    let status = routes::android_capabilities(&cfg);
    assert_eq!(status["restore_supported"], true);
    assert_eq!(status["restore_mode"], "inline");
    assert_eq!(status["auto_supported"], false);
    cfg.imports_dir = cfg.data_dir.parent().unwrap().join("outside");
    assert_eq!(
        routes::android_capabilities(&cfg)["restore_supported"],
        false
    );
}
#[test]
fn fixed_paths_cannot_schedule_a_restore_that_needs_to_switch_roots() {
    let (home, mut c) = internal();
    c.data_location_managed = false;
    assert!(!new_root::available(&c, Platform::Windows));
    assert_eq!(
        manual::desktop_status(&c, Platform::Windows)["restore_supported"],
        false
    );
    let source = home.join("与指针相同的固定根");
    data_location::ensure_root_layout(&source).unwrap();
    let dirs = data_location::derived_paths(&source);
    fs::create_dir_all(&dirs.images_dir).unwrap();
    c.data_root = Some(source.clone());
    c.data_dir = dirs.data_dir;
    c.images_dir = dirs.images_dir;
    c.imports_dir = dirs.imports_dir;
    let path = c.data_location_pointer.as_ref().unwrap();
    data_location::write_pointer_to(path, &DataLocationPointer::new(source)).unwrap();
    for platform in [Platform::Linux, Platform::Windows] {
        let status = manual::desktop_status(&c, platform);
        assert_eq!(status["manual_export_supported"], true);
        assert_eq!(status["restore_supported"], false);
        assert!(!new_root::available(&c, platform));
    }
    assert!(new_root::stage(&c, b"unused", PASS).is_err());
    assert!(!c.data_dir.join(new_root::READY).exists());
}
#[test]
fn managed_windows_library_uses_a_new_root_without_enabling_jobs() {
    let (home, mut cfg) = internal();
    let check = |c: &AppConfig| manual::desktop_status(c, Platform::Windows);
    assert_eq!(check(&cfg)["restore_mode"], "new_root");
    assert_eq!(check(&cfg)["restore_supported"], true);
    assert_eq!(check(&cfg)["auto_supported"], false);
    cfg.data_location_pointer = None;
    assert_eq!(check(&cfg)["restore_supported"], false);
    cfg.data_location_pointer = Some(home.join("data/location.json"));
    assert_eq!(check(&cfg)["restore_supported"], false);
}
#[test]
fn selected_desktop_layout_requires_matching_pointer_before_restore() {
    let (home, mut cfg) = internal();
    let path = cfg.data_location_pointer.as_deref().unwrap();
    let source = home.join("故事源");
    data_location::ensure_root_layout(&source).unwrap();
    let dirs = data_location::derived_paths(&source);
    fs::create_dir_all(&dirs.images_dir).unwrap();
    cfg.data_root = Some(source.clone());
    cfg.data_dir = dirs.data_dir;
    cfg.images_dir = dirs.images_dir;
    cfg.imports_dir = dirs.imports_dir;
    for platform in [Platform::Windows, Platform::Linux] {
        assert_eq!(
            manual::desktop_status(&cfg, platform)["restore_supported"],
            false
        );
    }
    data_location::write_pointer_to(path, &DataLocationPointer::new(source)).unwrap();
    for platform in [Platform::Windows, Platform::Linux] {
        let status = manual::desktop_status(&cfg, platform);
        assert_eq!(status["restore_supported"], true);
        assert_eq!(status["restore_mode"], "new_root");
        assert_eq!(status["auto_supported"], false);
    }
    fs::write(path, b"{").unwrap();
    assert_eq!(
        manual::desktop_status(&cfg, Platform::Linux)["restore_supported"],
        false
    );
}

#[cfg(any(target_os = "linux", windows))]
fn selected() -> (TempDataDir, AppConfig) {
    let (home, mut c) = internal();
    let source = home.join("原库");
    data_location::ensure_root_layout(&source).unwrap();
    let dirs = data_location::derived_paths(&source);
    fs::create_dir_all(&dirs.images_dir).unwrap();
    c.data_root = Some(source.clone());
    c.data_dir = dirs.data_dir;
    c.images_dir = dirs.images_dir;
    c.imports_dir = dirs.imports_dir;
    fs::write(c.images_dir.join("before.png"), b"preserved").unwrap();
    let db = Db::open(&c.data_dir.join(DB), &c.data_dir).unwrap();
    drop(db);
    data_location::write_pointer_to(
        c.data_location_pointer.as_deref().unwrap(),
        &DataLocationPointer::new(source),
    )
    .unwrap();
    (home, c)
}

#[cfg(any(target_os = "linux", windows))]
#[tokio::test]
async fn switching_roots_verifies_new_media_rebases_assets_and_retains_old_library() {
    let (home, c) = selected();
    let src = sample();
    fs::create_dir_all(src.join("imports/nested")).unwrap();
    fs::write(src.join("imports/nested/entry"), b"fixture").unwrap();
    let package = create(&src, PASS).unwrap();
    let ptr = c.data_location_pointer.as_ref().unwrap();
    let old = fs::read(ptr).unwrap();
    let count = || fs::read_dir(home.path()).unwrap().count();
    let before = count();
    let staged = new_root::stage(&c, &package, PASS).unwrap();
    assert_eq!(staged.report.sessions, 1);
    drop(staged);
    assert_eq!(count(), before);
    let staged = new_root::stage(&c, &package, PASS).unwrap();
    new_root::schedule(&c, staged).unwrap();
    assert_eq!(fs::read(ptr).unwrap(), old);
    assert!(c.data_dir.join(new_root::READY).is_file());
    let state = initialize(c.clone()).unwrap();
    let next = &state.config;
    let scope = fs::read_to_string(next.data_dir.join(".mori-library-id")).unwrap();
    assert_eq!(uuid::Uuid::parse_str(&scope).unwrap().to_string(), scope);
    assert_eq!(
        next.data_root
            .as_ref()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
        format!("MoriTavern-Restored-{scope}")
    );
    assert!(!c.data_dir.join(".mori-library-id").exists());
    assert_ne!(next.data_dir, c.data_dir);
    assert_eq!(
        next.data_root.as_ref(),
        Some(&data_location::read_pointer_from(ptr).unwrap().root)
    );
    assert_eq!(
        fs::read(next.images_dir.join("test.png")).unwrap(),
        b"synthetic picture"
    );
    assert_eq!(
        fs::read(next.imports_dir.join("nested/entry")).unwrap(),
        b"fixture"
    );
    let connection = rusqlite::Connection::open(next.data_dir.join(DB)).unwrap();
    let card: String = connection
        .query_row("SELECT file_path FROM characters WHERE id='c'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(Path::new(&card), next.data_dir.join("characters/c.json"));
    assert_eq!(
        fs::read(c.images_dir.join("before.png")).unwrap(),
        b"preserved"
    );
    assert!(!c.data_dir.join(new_root::READY).exists());
    assert!(fs::read_dir(home.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("data-location.before-")
                && fs::read(e.path()).unwrap() == old
        }));
}

#[cfg(any(target_os = "linux", windows))]
#[tokio::test]
async fn changing_the_prepared_library_or_pointer_keeps_the_live_one() {
    let src = sample();
    let package = create(&src, PASS).unwrap();
    for modify_pointer in [false, true] {
        let (home, c) = selected();
        let ptr = c.data_location_pointer.as_deref().unwrap();
        let staged = new_root::stage(&c, &package, PASS).unwrap();
        new_root::schedule(&c, staged).unwrap();
        if modify_pointer {
            let mut value = data_location::read_pointer_from(ptr).unwrap();
            value.chosen_at = "changed".into();
            data_location::write_pointer_to(ptr, &value).unwrap();
        } else {
            let candidate = fs::read_dir(home.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .find(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("MoriTavern-Restored-")
                })
                .unwrap();
            fs::write(candidate.path().join("outputs/images/test.png"), b"changed").unwrap();
        }
        let previous = fs::read(ptr).unwrap();
        let state = initialize(c.clone()).unwrap();
        assert_eq!(state.config.data_dir, c.data_dir);
        assert_eq!(fs::read(ptr).unwrap(), previous);
        assert_eq!(
            fs::read(c.images_dir.join("before.png")).unwrap(),
            b"preserved"
        );
        assert!(!c.data_dir.join(new_root::READY).exists());
        assert!(c.data_dir.join(".mori-restore-failed").exists());
    }
}
