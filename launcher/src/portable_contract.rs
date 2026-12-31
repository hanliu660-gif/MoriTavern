//! Packaging regressions can run offline on every host, without executing the application.
const GUI: &str = include_str!("main.rs");
const START: &str = include_str!("../../start.ps1");
const BUILD: &str = include_str!("../../tools/build-portable.ps1");
const PACK: &str = include_str!("../../tools/pack-7z.ps1");

#[test]
fn desktop_launch_does_not_select_a_legacy_or_incremental_build() {
    for src in [GUI, START, BUILD, PACK] {
        assert!(!src.contains("Kedai-portable"));
        assert!(!src.contains("com.kedai.app"));
        assert!(src.contains("Portable.ps1"));
    }
    assert!(!GUI.contains("launch_incremental_test"));
    assert!(!GUI.contains("src-tauri/target/release"));
    assert!(!GUI.contains("migrate_data_if_needed"));
    assert!(!GUI.contains("sqlite3"));
    assert!(GUI.contains("verified_desktop"));
    assert!(GUI.contains(r#".env("KEDAI_WEB_DIST", "")"#));
}

#[test]
fn both_start_modes_verify_the_selected_build_before_running_it() {
    assert!(!START.contains("Get-NewestServerExe"));
    assert!(!START.contains(r"target\debug\mori-server.exe"));
    assert!(START.contains("-TestOnly"));
    assert!(START.contains("Assert-MoriArtifact"));
    let dry = START.find("if ($DryRun)").unwrap();
    assert!(dry < START.find("Start-Process -FilePath").unwrap());
    assert!(dry < START.find(r#"& (Join-Path $Root "build.ps1")"#).unwrap());
}

#[test]
fn package_is_built_from_verified_files_not_a_used_directory() {
    assert!(BUILD.contains("New-MoriBuildStamp"));
    assert!(!BUILD.contains("MoriTavern*.old*"));
    assert!(!BUILD.contains("复制项目 data"));
    for file in [
        "MoriTavern.exe",
        "MoriTavern.exe.build.json",
        "LICENSE.txt",
        "README.txt",
    ] {
        assert!(PACK.contains(file), "{file}");
    }
    assert!(!PACK.contains("mori-server.exe"));
    assert!(PACK.contains("Assert-MoriArtifact"));
    assert!(PACK.contains("Push-Location -LiteralPath $stage"));
    assert!(PACK.contains("& $sevenZip t "));
    assert!(PACK.contains("& $bsdtar -tf "));
}
