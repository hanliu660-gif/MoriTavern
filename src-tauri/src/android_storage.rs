//! 只重开 0.5.4 的原资料库，不创建目录、不写入位置记录。
use std::path::{Component, Path};

pub(crate) fn check_existing_root(root: &Path) -> Result<(), String> {
    if !root.is_absolute()
        || root.components().any(|c| c == Component::ParentDir)
        || !matches!(
            root.file_name().and_then(|s| s.to_str()),
            Some("MoriTavern-Data" | "Kedai-Data")
        )
    {
        return Err("原资料库位置无效，未更换资料目录。".into());
    }
    for name in ["", "data", "outputs", "outputs/images", "imports"] {
        match root.join(name).symlink_metadata() {
            Ok(m) if m.is_dir() => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !matches!(name, "" | "data") => {
                ()
            }
            _ => return Err("无法访问原资料目录，未创建新库。".into()),
        }
    }
    if root
        .join("data/.migrated-to.json")
        .try_exists()
        .unwrap_or(true)
        || !root
            .join("data/kedai.db")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return Err("原资料库缺失或已迁出，未更换资料目录。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn only_reopen_an_existing_library() {
        let tmp = std::env::temp_dir().join(format!("mori-storage-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let root = tmp.join("MoriTavern-Data");
        assert!(check_existing_root(&root).is_err() && !root.exists());
        fs::create_dir_all(root.join("data")).unwrap();
        let file = root.join("data/kedai.db");
        fs::write(&file, []).unwrap();
        assert!(check_existing_root(&root).is_err());
        fs::write(&file, b"test").unwrap();
        assert!(check_existing_root(&root).is_ok());
        assert!(!root.join("outputs").exists());
        assert!(check_existing_root(&root.join("../MoriTavern-Data")).is_err());
        let legacy = tmp.join("Kedai-Data");
        fs::rename(&root, &legacy).unwrap();
        assert!(check_existing_root(&legacy).is_ok());
        fs::write(legacy.join("data/.migrated-to.json"), b"{}").unwrap();
        assert!(check_existing_root(&legacy).is_err());
        assert_eq!(fs::read(legacy.join("data/kedai.db")).unwrap(), b"test");
        fs::remove_dir_all(tmp).unwrap();
    }
}
