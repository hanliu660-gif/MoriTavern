use super::*;
use std::io::Write;

fn write_minimal_st_zip(path: &Path) {
    let mut f = fs::File::create(path).unwrap();
    let name = b"data/default-user/settings.json";
    let body = b"{}";
    // Local file header (stored, method 0)
    let mut lfh = Vec::new();
    lfh.extend_from_slice(&0x04034b50u32.to_le_bytes());
    lfh.extend_from_slice(&20u16.to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(&0u32.to_le_bytes());
    lfh.extend_from_slice(&(body.len() as u32).to_le_bytes());
    lfh.extend_from_slice(&(body.len() as u32).to_le_bytes());
    lfh.extend_from_slice(&(name.len() as u16).to_le_bytes());
    lfh.extend_from_slice(&0u16.to_le_bytes());
    lfh.extend_from_slice(name);
    lfh.extend_from_slice(body);
    let cd_off = lfh.len() as u32;
    let mut cd = Vec::new();
    cd.extend_from_slice(&0x02014b50u32.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&(body.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(body.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(name);
    let mut eocd = Vec::new();
    eocd.extend_from_slice(&0x06054b50u32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&1u16.to_le_bytes());
    eocd.extend_from_slice(&1u16.to_le_bytes());
    eocd.extend_from_slice(&(cd.len() as u32).to_le_bytes());
    eocd.extend_from_slice(&cd_off.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    // Pad to >512 bytes with ZIP comment
    let pad = 600u16;
    let len = eocd.len();
    eocd[len - 2..len].copy_from_slice(&pad.to_le_bytes());
    eocd.extend(std::iter::repeat_n(b' ', pad as usize));
    f.write_all(&lfh).unwrap();
    f.write_all(&cd).unwrap();
    f.write_all(&eocd).unwrap();
}

#[test]
fn detects_mobile_tt_sd_st_dirs_nested_extract_and_backup_zip() {
    let dir = crate::utils::test_support::TempDataDir::new("st-mobile-detect");
    let root = dir.path();

    // 1. TT dir under Download/TauriTavern
    let tt = root
        .join("Download")
        .join("TauriTavern")
        .join("data")
        .join("default-user");
    fs::create_dir_all(tt.join("characters")).unwrap();
    // 2. SD dir under SillyDroid
    let sd = root.join("SillyDroid").join("data").join("default-user");
    fs::create_dir_all(sd.join("worlds")).unwrap();
    // 3. ST dir under Documents/SillyTavern
    let st = root
        .join("Documents")
        .join("SillyTavern")
        .join("data")
        .join("default-user");
    fs::create_dir_all(st.join("chats")).unwrap();
    // 4. Nested extracted dir Download/酒馆导出/SillyTavern/data/alice
    let nested = root
        .join("Download")
        .join("酒馆导出")
        .join("SillyTavern")
        .join("data")
        .join("alice");
    fs::create_dir_all(nested.join("characters")).unwrap();
    // 5. Local SillyDroid backup ZIP under Download/
    let zip_path = root.join("Download").join("SillyDroid-2026-backup.zip");
    write_minimal_st_zip(&zip_path);
    // 6. Unrelated non-tavern ZIP & MoriTavern own dir must be ignored
    fs::write(
        root.join("Download").join("random-photos.zip"),
        vec![0u8; 1024],
    )
    .unwrap();
    fs::create_dir_all(root.join("Download").join("MoriTavern-Data").join("data")).unwrap();

    let found = detect_st_installs_in_mobile_roots(&[root.to_path_buf()]);
    let paths: Vec<String> = found
        .iter()
        .map(|x| x.root_path.replace('\\', "/"))
        .collect();
    assert!(
        paths.iter().any(|p| p.ends_with("/Download/TauriTavern")),
        "missing TT: {paths:?}"
    );
    assert!(
        paths.iter().any(|p| p.ends_with("/SillyDroid")),
        "missing SD: {paths:?}"
    );
    assert!(
        paths.iter().any(|p| p.ends_with("/Documents/SillyTavern")),
        "missing ST: {paths:?}"
    );
    assert!(
        paths.iter().any(|p| p.ends_with("/酒馆导出/SillyTavern")),
        "missing nested ST: {paths:?}"
    );
    assert!(
        found.iter().any(
            |x| x.layout == "backup-zip" && x.root_path.ends_with("SillyDroid-2026-backup.zip")
        ),
        "missing backup-zip: {found:?}"
    );
    assert!(
        !paths.iter().any(|p| p.contains("MoriTavern-Data")),
        "should ignore MoriTavern-Data"
    );
}
