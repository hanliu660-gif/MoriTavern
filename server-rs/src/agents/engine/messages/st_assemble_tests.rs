// ST 原生预设装配器单测(A1~A10 稀疏槽位 + ABSOLUTE 深度/order 降序翻转 + 覆写 + 作者注 + 禁用 main 占位)。
use std::collections::HashMap;

use crate::parsing::macros::MacroCtx;
use crate::parsing::st_preset::{parse_st_preset_native, AuthorNoteConfig};

use super::build::{CardTexts, PersonaTexts};
use super::st_assemble::{assemble_st_preset, StAssembleInput};

#[test]
fn assembles_sparse_slots_depth_order_flip_override_and_prefill() {
    let preset_json = r#"{
        "name": "全特性原生预设",
        "prompts": [
            { "identifier": "main", "name": "主词", "role": "system", "content": "默认主词", "system_prompt": true },
            { "identifier": "jailbreak", "name": "后置指令", "role": "system", "content": "预设后置", "system_prompt": true },
            { "identifier": "depth_hi", "name": "高序深度", "role": "system", "content": "ORDER_200", "injection_position": 1, "injection_depth": 1, "injection_order": 200 },
            { "identifier": "depth_lo", "name": "低序深度", "role": "system", "content": "ORDER_50", "injection_position": 1, "injection_depth": 1, "injection_order": 50 },
            { "identifier": "prefill", "name": "破限预填", "role": "assistant", "content": "好的，我将继续：", "injection_position": 0 }
        ],
        "prompt_order": [
            { "character_id": 100001, "order": [
                { "identifier": "worldInfoBefore", "enabled": true },
                { "identifier": "main", "enabled": true },
                { "identifier": "charDescription", "enabled": true },
                { "identifier": "chatHistory", "enabled": true },
                { "identifier": "depth_hi", "enabled": true },
                { "identifier": "depth_lo", "enabled": true },
                { "identifier": "jailbreak", "enabled": true },
                { "identifier": "prefill", "enabled": true }
            ] }
        ]
    }"#;
    let doc = parse_st_preset_native(preset_json, None).unwrap();
    let history = vec![
        ("user".to_string(), "第一句".to_string()),
        ("assistant".to_string(), "回复一".to_string()),
        ("user".to_string(), "最新提问".to_string()),
    ];
    let mut vars = HashMap::new();
    let mut mctx = MacroCtx {
        character_name: "林晚",
        character_description: "剑客",
        user_name: "旅人",
        user_description: "行者",
        personality: "沉稳",
        scenario: "雪山",
        mes_example: "",
        user_input: "最新提问",
        history: &history,
        vars: &mut vars,
        assistant_vars: None,
        scopes: None,
    };
    let an = AuthorNoteConfig {
        enabled: true,
        content: "作者注：保持冷峻文风".to_string(),
        depth: 0,
        role: "system".to_string(),
        interval: 1,
        position: "in_chat".to_string(),
    };
    let world_before = vec!["世界书前置设定".to_string()];
    let input = StAssembleInput {
        doc: &doc,
        card: CardTexts {
            description: "角色描述正文",
            personality: "沉稳",
            scenario: "雪山",
            mes_example: "",
        },
        card_system_prompt: Some("卡覆写({{original}})"),
        card_post_history: None,
        persona: PersonaTexts {
            user_name: "旅人",
            user_description: "行者",
            block: None,
        },
        world_before: &world_before,
        world_after: &[],
        world_em_top: &[],
        world_em_bottom: &[],
        world_an_top: &[],
        world_an_bottom: &[],
        world_at_depth: &[],
        world_outlets: None,
        author_note: Some(&an),
        history: &history,
        history_images: &[],
        chat_id: Some("s1"),
        model: Some("test-model"),
        banned_hint: None,
        control_prompts: &[],
    };

    let (msgs, previews) = assemble_st_preset(&input, &mut mctx);
    let summary: Vec<(&str, &str)> = msgs
        .iter()
        .map(|m| (m.role.as_str(), m.content.as_str()))
        .collect();

    assert_eq!(
        summary,
        vec![
            ("system", "世界书前置设定"),
            ("system", "卡覆写(默认主词)"),
            ("system", "角色描述正文"),
            ("user", "第一句"),
            ("assistant", "回复一"),
            ("system", "ORDER_50"),
            ("system", "ORDER_200"),
            ("user", "最新提问"),
            ("system", "作者注：保持冷峻文风"),
            ("system", "预设后置"),
            ("assistant", "好的，我将继续："),
        ]
    );
    assert_eq!(previews.len(), msgs.len());
    assert_eq!(previews[1].source_id, "main");
    assert_eq!(previews[8].source_id, "authorNote");
    assert_eq!(previews[10].source_id, "prefill");
}

#[test]
fn disabled_main_preserves_slot_order_without_shifting() {
    let preset_json = r#"{
        "name": "禁用主词验证",
        "prompts": [
            { "identifier": "main", "name": "主词", "role": "system", "content": "不应出现", "system_prompt": true },
            { "identifier": "custom1", "name": "自定义", "role": "system", "content": "自定义正文" }
        ],
        "prompt_order": [
            { "character_id": 100001, "order": [
                { "identifier": "worldInfoBefore", "enabled": true },
                { "identifier": "main", "enabled": false },
                { "identifier": "custom1", "enabled": true },
                { "identifier": "chatHistory", "enabled": true }
            ] }
        ]
    }"#;
    let doc = parse_st_preset_native(preset_json, None).unwrap();
    let history = vec![("user".to_string(), "hi".to_string())];
    let mut vars = HashMap::new();
    let mut mctx = MacroCtx {
        character_name: "A",
        character_description: "",
        user_name: "U",
        user_description: "",
        personality: "",
        scenario: "",
        mes_example: "",
        user_input: "hi",
        history: &history,
        vars: &mut vars,
        assistant_vars: None,
        scopes: None,
    };
    let wb = vec!["前置世界书".to_string()];
    let input = StAssembleInput {
        doc: &doc,
        card: CardTexts {
            description: "",
            personality: "",
            scenario: "",
            mes_example: "",
        },
        card_system_prompt: None,
        card_post_history: None,
        persona: PersonaTexts {
            user_name: "U",
            user_description: "",
            block: None,
        },
        world_before: &wb,
        world_after: &[],
        world_em_top: &[],
        world_em_bottom: &[],
        world_an_top: &[],
        world_an_bottom: &[],
        world_at_depth: &[],
        world_outlets: None,
        author_note: None,
        history: &history,
        history_images: &[],
        chat_id: None,
        model: None,
        banned_hint: None,
        control_prompts: &[],
    };
    let (msgs, _) = assemble_st_preset(&input, &mut mctx);
    let texts: Vec<&str> = msgs.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(texts, vec!["前置世界书", "自定义正文", "hi"]);
}
