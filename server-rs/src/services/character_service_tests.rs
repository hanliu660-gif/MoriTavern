#![cfg(test)]

use super::*;
use crate::models::db::Db;
use crate::utils::test_support::TempDataDir;

#[test]
fn detail_reports_a_matching_script_generation_and_rejects_bad_metadata() {
    let dir = TempDataDir::new("character-script-generation");
    let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
    let svc = CharacterService::new(db.clone(), dir.path().to_path_buf());
    db.write()
        .execute_batch(
            "INSERT INTO characters(id,name,chara_name,description,file_path,data_raw,created_at)
        VALUES ('c','c','c','','','{}','time'), ('old','old','old','','','{}','time');",
        )
        .unwrap();
    assert!(svc.get_with_script_generation("missing").unwrap().is_none());
    assert!(svc
        .get_with_script_generation("c")
        .unwrap()
        .unwrap()
        .1
        .is_empty());
    let mut conn = db.write();
    let tx = conn.transaction().unwrap();
    crate::migration::reset_imported_script_trust(&tx, &["c".into()]).unwrap();
    tx.commit().unwrap();
    let (card, generation) = svc.get_with_script_generation("c").unwrap().unwrap();
    assert_eq!(card.id, "c");
    assert!(uuid::Uuid::parse_str(&generation).is_ok());
    assert!(svc
        .get_with_script_generation("old")
        .unwrap()
        .unwrap()
        .1
        .is_empty());
    conn.execute(
        "UPDATE backfill_meta SET value=x'80' WHERE key='script-trust-v1:c'",
        [],
    )
    .unwrap();
    assert!(svc.get_with_script_generation("c").is_err());
}

#[test]
fn list_uses_cached_fields_and_falls_back_without_returning_the_raw_card() {
    let dir = TempDataDir::new("char-list-cache");
    let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
    let svc = CharacterService::new(db.clone(), dir.path().to_path_buf());
    for (n, derived) in [r#"{"first_mes":"命中"}"#, "{}", "  {} ", "[]", "bad", ""]
        .iter()
        .enumerate()
    {
        db.write().execute(
            "INSERT INTO characters(id,name,chara_name,description,file_path,data_raw,created_at,derived_json) \
             VALUES (?1,'角色','角色','','',?2,?1,?3)",
            params![format!("c{n}"), r#"{"first_mes":"原始","scenario":"必须保留"}"#, derived],
        ).unwrap();
    }
    let cards = svc.list();
    assert_eq!(cards.len(), 6);
    for (n, card) in cards.iter().rev().enumerate() {
        assert_eq!(card.id, format!("c{n}"));
        assert!(card.data_raw.is_none());
        assert_eq!(
            card.first_mes.as_deref(),
            Some(if n == 0 { "命中" } else { "原始" })
        );
        assert_eq!(
            svc.get(&card.id).unwrap().data_raw.unwrap()["scenario"],
            "必须保留"
        );
    }
}

#[test]
fn data_guard_legacy_paths_never_read_or_delete_an_online_previous_copy() {
    let old = TempDataDir::new("guard-old-characters");
    let current = TempDataDir::new("guard-new-characters");
    let db = Arc::new(Db::open(&current.join("kedai.db"), &current).unwrap());
    let svc = CharacterService::new(db.clone(), current.to_path_buf());
    let old_card = old.join("c.json");
    let old_avatar = old.join("c.png");
    std::fs::write(&old_card, b"old card").unwrap();
    std::fs::write(&old_avatar, b"old avatar").unwrap();
    let card = current.join("characters/c.json");
    let avatar = current.join("avatars/c.png");
    std::fs::write(&card, b"current card").unwrap();
    std::fs::write(&avatar, b"current avatar").unwrap();
    db.write()
        .execute(
            "INSERT INTO characters(id,name,chara_name,file_path,avatar_path,data_raw,created_at)
         VALUES ('c','c','c',?1,?2,'{}','T')",
            params![old_card.to_str(), old_avatar.to_str()],
        )
        .unwrap();
    let extracted = resolve_existing_file(&current, "avatars", old_avatar.to_str().unwrap());
    assert!(svc.delete("c"));
    assert!(old_card.is_file() && old_avatar.is_file());
    assert_eq!(extracted, Some(avatar.clone()));
    assert!(!card.exists() && !avatar.exists());
    assert!(resolve_existing_file(&current, "avatars", old_avatar.to_str().unwrap()).is_none());
}

#[test]
fn delete_cleans_up_files_after_data_dir_relocation() {
    let dir = TempDataDir::new("char-relocated-del");
    let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
    let svc = CharacterService::new(db.clone(), dir.path().to_path_buf());
    let card_file = dir.join("characters").join("c1.json");
    let avatar_file = dir.join("avatars").join("c1.png");
    std::fs::write(&card_file, r#"{"name":"阿绫"}"#).unwrap();
    std::fs::write(&avatar_file, b"png").unwrap();

    db.write()
        .execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at) \
             VALUES ('c1', 'aling', '阿绫', '', 'Z:\\old\\data\\characters\\c1.json', '/old/data/avatars/c1.png', '{}', '2026-12-04')",
            [],
        )
        .unwrap();

    assert!(svc.delete("c1"));
    assert!(!card_file.exists(), "搬移后的角色卡文件应按 basename 清理");
    assert!(!avatar_file.exists(), "搬移后的头像文件应按 basename 清理");
}

#[test]
fn update_with_tags_and_duplicate_preserve_card_and_avatar() {
    let dir = TempDataDir::new("char-tags-dup");
    let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
    let svc = CharacterService::new(db.clone(), dir.path().to_path_buf());
    let av_file = dir.join("avatars").join("c1.png");
    std::fs::write(&av_file, b"fake-png").unwrap();

    db.write()
        .execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at) \
             VALUES ('c1', 'siren', '塞壬', '海之歌者', 'c1.json', ?1, '{\"name\":\"塞壬\",\"description\":\"海之歌者\",\"data\":{\"name\":\"塞壬\"}}', '2026-12-04')",
            params![av_file.to_string_lossy()],
        )
        .unwrap();

    let tags = vec!["奇幻".into(), "  深海  ".into(), "奇幻".into(), "".into()];
    let updated = svc
        .update_with_tags("c1", None, None, None, None, Some(&tags))
        .unwrap();
    let raw = updated.data_raw.unwrap();
    assert_eq!(raw["tags"], serde_json::json!(["奇幻", "深海"]));
    assert_eq!(raw["data"]["tags"], serde_json::json!(["奇幻", "深海"]));

    let copied = svc.duplicate("c1").unwrap().unwrap();
    assert_ne!(copied.id, "c1");
    assert_eq!(copied.chara_name, "塞壬（副本）");
    assert_eq!(copied.description, "海之歌者");
    let copied_av = copied.avatar_path.expect("副本应继承头像文件");
    assert!(Path::new(&copied_av).is_file());
}
