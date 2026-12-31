use super::*;
use crate::parsing::world_book::WorldEntry;

#[test]
fn dna_avatar_uses_current_library_only() {
    use crate::utils::test_support::TempDataDir;
    let old = TempDataDir::new("dna-old");
    let current = TempDataDir::new("dna-current");
    let previous = old.join("portrait.png");
    let local = current.join("avatars/portrait.png");
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::write(&previous, b"\x89PNG\r\n\x1a\nold avatar").unwrap();
    let stored = previous.to_str();
    assert!(load_character_avatar_ref(&current, stored, "test").is_none());
    let png = b"\x89PNG\r\n\x1a\ncurrent avatar";
    std::fs::write(&local, png).unwrap();
    let avatar = load_character_avatar_ref(&current, stored, "test").unwrap();
    assert_eq!(
        avatar.data_url,
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        )
    );
    #[cfg(unix)]
    {
        std::fs::remove_file(&local).unwrap();
        std::os::unix::fs::symlink(&previous, &local).unwrap();
        assert!(load_character_avatar_ref(&current, stored, "test").is_none());
    }
}

#[test]
fn spend_requires_a_quote_even_if_old_client_says_confirmed() {
    let direct: DirectGenerateInput = serde_json::from_value(json!({
        "prompt": "sky", "confirmed_spend": true
    }))
    .unwrap();
    let message: GenerateMessageInput = serde_json::from_value(json!({
        "session_id": "example", "message_id": 1, "confirmed_spend": true
    }))
    .unwrap();
    assert!(!direct.confirmed_spend);
    assert!(!message.confirmed_spend);
}

fn mk_wb(comment: &str, keys: &[&str], content: &str, enabled: bool) -> WorldEntry {
    serde_json::from_value(json!({
        "id": 1,
        "comment": comment,
        "keys": keys,
        "content": content,
        "constant": false,
        "enabled": enabled,
        "position": 0
    }))
    .unwrap()
}

#[test]
fn worldbook_selector_prioritizes_scene_and_appearance_and_skips_empty() {
    assert!(select_relevant_worldbook_excerpt(&[], "any", 500).is_empty());
    let entries = vec![
        mk_wb("历史年表", &["纪元"], "三百年前建立的古代帝国历史。", true),
        mk_wb("停用设定", &["矢车菊"], "不应出现", false),
        mk_wb(
            "矢车菊外貌",
            &["矢车菊"],
            "银白色长发配矢车菊花饰，天蓝色眼眸。",
            true,
        ),
        mk_wb("苏天晴特征", &["苏天晴"], "粉红高马尾，血色竖瞳。", true),
    ];
    let out = select_relevant_worldbook_excerpt(&entries, "苏天晴托着腮看前辈", 120);
    assert!(out.starts_with("苏天晴特征:"));
    assert!(out.contains("矢车菊外貌:"));
    assert!(!out.contains("停用设定"));
}

#[test]
fn decisions_require_exactly_the_original_number_and_choice() {
    use super::{AnalyzeComfyBody, ImageSubmission};
    let parse = |value| serde_json::from_value::<ImageSubmission<AnalyzeComfyBody>>(value);
    assert!(matches!(
        parse(serde_json::json!({"confirmation_id":"a","confirmed_spend":false})),
        Ok(ImageSubmission::Decision { .. })
    ));
    assert!(matches!(
        parse(serde_json::json!({"use_llm":false})),
        Ok(ImageSubmission::Prepare(_))
    ));
    for body in [
        serde_json::json!({"confirmation_id":"a","confirmed_spend":true,"workflow_json":"changed"}),
        serde_json::json!({"confirmation_id":"a"}),
        serde_json::json!({"confirmation_id":" ","confirmed_spend":true}),
        serde_json::json!({"confirmation_id":"a","confirmed_spend":"yes"}),
        serde_json::json!({"confirmation_id":null,"confirmed_spend":true}),
        serde_json::json!({"confirmation_id":true,"confirmed_spend":false}),
        serde_json::json!({"confirmation_id":"a","confirmed_spend":null}),
    ] {
        assert!(parse(body).is_err());
    }
    for body in [
        r#"{"confirmation_id":"a","confirmation_id":"b","confirmed_spend":true}"#,
        r#"{"confirmation_id":"a","confirmed_spend":true,"confirmed_spend":false}"#,
    ] {
        assert!(serde_json::from_str::<ImageSubmission<AnalyzeComfyBody>>(body).is_err());
    }
}
