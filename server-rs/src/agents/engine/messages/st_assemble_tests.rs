// ST 原生预设装配器单测(A1~A10 稀疏槽位 + ABSOLUTE 深度/order 降序翻转 + 覆写 + 作者注 + 禁用 main 占位)。
use std::collections::HashMap;

use crate::parsing::macros::MacroCtx;
use crate::parsing::st_preset::{parse_st_preset_native, AuthorNoteConfig};

use super::build::{CardTexts, PersonaTexts};
use super::st_assemble::{assemble_st_preset_with_opts, StAssembleInput};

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
        user_avatar_path: "",
        char_avatar_path: "",
        last_swipe_id: None,
        current_swipe_id: None,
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

    let (msgs, previews) = assemble_st_preset_with_opts(&input, &mut mctx, false);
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
        user_avatar_path: "",
        char_avatar_path: "",
        last_swipe_id: None,
        current_swipe_id: None,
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
    let (msgs, _) = assemble_st_preset_with_opts(&input, &mut mctx, false);
    let texts: Vec<&str> = msgs.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(texts, vec!["前置世界书", "自定义正文", "hi"]);
}

#[test]
fn hoist_places_static_rules_before_history_start_wrapper_and_slots_stay_ordered() {
    use super::inject::{insert_memory_slot_at, insert_recall_slot_at, insert_summary_slot_at};
    use super::st_assemble::{apply_static_post_hoist, find_history_boundary_start};

    let preset_json = r#"{
        "name": "带历史包裹层的ST预设",
        "prompts": [
            { "identifier": "main", "name": "主系统", "role": "system", "content": "核心世界观与叙事设定说明。", "system_prompt": true },
            { "identifier": "hist_open", "name": "（不要关）上下文构造-衔接", "role": "user", "content": "|用户|这些是历史记录w：\n------\n<<<|catgodml|historyStart>>>" },
            { "identifier": "hist_close", "name": "（不要关）上下文构造-闭合", "role": "user", "content": "<<<|catgodml|historyEnd>>>\n继续游戏" },
            { "identifier": "style_rule", "name": "文风与叙事细则", "role": "system", "content": "请始终使用细腻克制的文学描写，注重感官细节与人物心理刻画，严禁跳戏或重复前文句式，严格遵循角色卡性格设定展开剧情。" },
            { "identifier": "jailbreak", "name": "尾部破限", "role": "system", "content": "严格遵守自由创作原则。", "system_prompt": true },
            { "identifier": "prefill", "name": "预填", "role": "assistant", "content": "<think_nya>" }
        ],
        "prompt_order": [
            { "character_id": 100001, "order": [
                { "identifier": "main", "enabled": true },
                { "identifier": "hist_open", "enabled": true },
                { "identifier": "chatHistory", "enabled": true },
                { "identifier": "hist_close", "enabled": true },
                { "identifier": "style_rule", "enabled": true },
                { "identifier": "jailbreak", "enabled": true },
                { "identifier": "prefill", "enabled": true }
            ] }
        ]
    }"#;
    let doc = parse_st_preset_native(preset_json, None).unwrap();
    let history = vec![
        ("assistant".to_string(), "开场白：深夜客厅。".to_string()),
        ("user".to_string(), "继续".to_string()),
    ];
    let mut vars = HashMap::new();
    let mut mctx = MacroCtx {
        character_name: "矢车菊",
        character_description: "",
        user_name: "用户",
        user_description: "",
        personality: "",
        scenario: "",
        mes_example: "",
        user_input: "继续",
        history: &history,
        vars: &mut vars,
        assistant_vars: None,
        scopes: None,
        user_avatar_path: "",
        char_avatar_path: "",
        last_swipe_id: None,
        current_swipe_id: None,
    };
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
            user_name: "用户",
            user_description: "",
            block: None,
        },
        world_before: &[],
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

    let (mut msgs, mut previews) = assemble_st_preset_with_opts(&input, &mut mctx, false);
    let mut post_start = apply_static_post_hoist(&mut msgs, &mut previews, &doc).unwrap();
    let mut hist_start = find_history_boundary_start(&previews).unwrap();

    // 前置静态规则必须位于 historyStart 包裹之前，而非 historyStart 内部！
    let ids: Vec<&str> = previews.iter().map(|p| p.source_id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "main",
            "style_rule",
            "hist_open",
            "history-0",
            "history-1",
            "hist_close",
            "jailbreak",
            "prefill",
        ]
    );
    assert_eq!(hist_start, 2, "历史边界应在 hist_open 之前");
    assert_eq!(post_start, 5, "后置边界应在 hist_close 之前");

    // 摘要槽 / 长期记忆槽应落在静态前缀之后、hist_open 之前；召回槽应落在 hist_close/jailbreak/prefill 之前
    assert!(insert_summary_slot_at(
        &mut msgs,
        "早期摘要",
        Some(hist_start)
    ));
    hist_start += 1;
    post_start += 1;
    assert!(insert_memory_slot_at(
        &mut msgs,
        &["长期记忆A".to_string()],
        Some(hist_start),
    ));
    post_start += 1;
    assert!(insert_recall_slot_at(
        &mut msgs,
        &["相关召回B".to_string()],
        None,
        Some(post_start),
    ));

    let contents: Vec<&str> = msgs.iter().map(|m| m.content.as_str()).collect();
    let idx_rule = contents
        .iter()
        .position(|c| c.contains("文学描写"))
        .unwrap();
    let idx_summary = contents
        .iter()
        .position(|c| c.contains(super::inject::SUMMARY_SLOT_MARKER))
        .unwrap();
    let idx_mem = contents
        .iter()
        .position(|c| c.contains("【角色长期记忆】"))
        .unwrap();
    let idx_open = contents
        .iter()
        .position(|c| c.contains("historyStart"))
        .unwrap();
    let idx_hist_last = contents.iter().position(|c| *c == "继续").unwrap();
    let idx_recall = contents
        .iter()
        .position(|c| c.contains("【相关记忆召回】"))
        .unwrap();
    let idx_close = contents
        .iter()
        .position(|c| c.contains("historyEnd"))
        .unwrap();
    let idx_prefill = contents.iter().position(|c| *c == "<think_nya>").unwrap();

    assert!(idx_rule < idx_summary);
    assert!(idx_summary < idx_mem);
    assert!(idx_mem < idx_open);
    assert!(idx_open < idx_hist_last);
    assert!(idx_hist_last < idx_recall);
    assert!(idx_recall < idx_close);
    assert!(idx_close < idx_prefill);
}

#[test]
fn stabilize_at_depth_clamps_sliding_absolute_and_author_note_to_tail_zero() {
    use super::st_assemble::assemble_st_preset_with_opts;

    let preset_json = r#"{
        "name": "深度稳态测试",
        "prompts": [
            { "identifier": "main", "name": "主词", "role": "system", "content": "固定前缀", "system_prompt": true },
            { "identifier": "abs_d4", "name": "中段插入", "role": "system", "content": "SLIDING_D4", "injection_position": 1, "injection_depth": 4, "injection_order": 50 },
            { "identifier": "jailbreak", "name": "破限", "role": "system", "content": "TAIL_JB", "system_prompt": true }
        ],
        "prompt_order": [
            { "character_id": 100001, "order": [
                { "identifier": "main", "enabled": true },
                { "identifier": "chatHistory", "enabled": true },
                { "identifier": "abs_d4", "enabled": true },
                { "identifier": "jailbreak", "enabled": true }
            ] }
        ]
    }"#;
    let doc = parse_st_preset_native(preset_json, None).unwrap();
    let history = vec![
        ("assistant".to_string(), "H0".to_string()),
        ("user".to_string(), "H1".to_string()),
        ("assistant".to_string(), "H2".to_string()),
        ("user".to_string(), "H3".to_string()),
        ("assistant".to_string(), "H4".to_string()),
        ("user".to_string(), "H5".to_string()),
    ];
    let an = AuthorNoteConfig {
        enabled: true,
        content: "AN_D4".to_string(),
        depth: 4,
        role: "system".to_string(),
        interval: 1,
        position: "in_chat".to_string(),
    };
    let mut vars = HashMap::new();
    let mut mctx = MacroCtx {
        character_name: "C",
        character_description: "",
        user_name: "U",
        user_description: "",
        personality: "",
        scenario: "",
        mes_example: "",
        user_input: "H5",
        history: &history,
        vars: &mut vars,
        assistant_vars: None,
        scopes: None,
        user_avatar_path: "",
        char_avatar_path: "",
        last_swipe_id: None,
        current_swipe_id: None,
    };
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
        world_before: &[],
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
        chat_id: None,
        model: None,
        banned_hint: None,
        control_prompts: &[],
    };

    let (msgs, _) = assemble_st_preset_with_opts(&input, &mut mctx, true);
    let texts: Vec<&str> = msgs.iter().map(|m| m.content.as_str()).collect();
    // 整个 H0..H5 保持连续完整不插队！SLIDING_D4 与 AN_D4 均落在 H5 之后、TAIL_JB 之前
    assert_eq!(
        &texts[0..7],
        &["固定前缀", "H0", "H1", "H2", "H3", "H4", "H5"]
    );
    assert!(texts[7..].contains(&"SLIDING_D4"));
    assert!(texts[7..].contains(&"AN_D4"));
    assert_eq!(*texts.last().unwrap(), "TAIL_JB");
}
