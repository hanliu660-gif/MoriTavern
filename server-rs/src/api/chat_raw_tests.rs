use super::*;

fn entry(
    comment: &str,
    keys: Vec<&str>,
    content: &str,
    constant: bool,
    use_regex: bool,
) -> crate::parsing::world_book::WorldEntry {
    crate::parsing::world_book::WorldEntry {
        id: 0,
        comment: comment.to_string(),
        keys: keys.into_iter().map(|s| s.to_string()).collect(),
        keys_secondary: Vec::new(),
        regex: None,
        use_regex,
        content: content.to_string(),
        constant,
        enabled: true,
        position: 0,
        depth: 4,
        scan_depth: None,
        order: 100,
        case_sensitive: false,
        sticky: 0,
        cooldown: 0,
        probability: 100,
        use_probability: false,
        role: None,
        decorators: Vec::new(),
        st: Default::default(),
    }
}

fn msg(role: &str, content: &str) -> GenerateRawMessage {
    GenerateRawMessage {
        role: role.to_string(),
        content: content.to_string(),
    }
}

#[test]
fn raw_inject_constant_head_triggered_before_last_user() {
    let entries = vec![
        entry("世界观", vec![], "吸血鬼世界观设定", true, false),
        entry(
            "🔗故事编写🔗",
            vec!["system log"],
            "<response_format_guidance>仅输出一个 JSON</response_format_guidance>",
            false,
            true,
        ),
        entry("无关条目", vec!["火车站"], "不应出现", false, false),
    ];
    let mut messages = vec![
        msg("system", "你是角色扮演模型"),
        msg(
            "assistant",
            "{\n\t\"thinking\": \"...\",\n\t\"context\": {}\n}\n/* system log(IGNORE the line): continue */",
        ),
        msg("user", "Read the xml tag `<user_input>`."),
    ];
    let injected = inject_worldbook_for_raw(&entries, &mut messages);
    assert_eq!(injected, vec!["世界观", "🔗故事编写🔗"]);
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[0].role, "system");
    assert!(messages[0].content.contains("吸血鬼世界观设定"));
    assert_eq!(messages[3].role, "system");
    assert!(messages[3].content.contains("response_format_guidance"));
    assert_eq!(messages[4].role, "user");
}

#[test]
fn raw_inject_no_hit_keeps_messages() {
    let mut e = entry("格式", vec!["system log"], "x", false, false);
    let entries = vec![e.clone()];
    let mut messages = vec![msg("user", "普通对话")];
    let injected = inject_worldbook_for_raw(&entries, &mut messages);
    assert!(injected.is_empty());
    assert_eq!(messages.len(), 1);
    e.enabled = false;
    let mut messages2 = vec![msg("user", "含 system log 字样")];
    assert!(inject_worldbook_for_raw(&[e], &mut messages2).is_empty());
    assert_eq!(messages2.len(), 1);
}

#[test]
fn raw_inject_scan_depth_window_not_entry_depth() {
    let mut e = entry("格式", vec!["system log"], "格式规范", false, false);
    e.depth = 1;
    let messages = vec![
        msg("user", "/* system log(IGNORE the line): */ 开场"),
        msg("user", "Read the xml tag `<user_input>`."),
    ];
    let mut first = messages.clone();
    assert_eq!(inject_worldbook_for_raw(&[e.clone()], &mut first).len(), 1);

    let mut narrow = entry("格式", vec!["system log"], "格式规范", false, false);
    narrow.scan_depth = Some(1);
    let mut only_tail = messages.clone();
    assert!(inject_worldbook_for_raw(&[narrow.clone()], &mut only_tail).is_empty());
    let mut all = narrow;
    all.scan_depth = Some(0);
    let mut all_msgs = messages;
    assert_eq!(inject_worldbook_for_raw(&[all], &mut all_msgs).len(), 1);
}

#[test]
fn raw_inject_vampire_card_format_entry_hits() {
    let mut format = entry(
        "[INS]🔗响应格式🔗[FORMAT]",
        vec!["system log"],
        "<response_format_guidance>有且仅有一个 JSON</response_format_guidance>",
        false,
        true,
    );
    format.depth = 1;
    let world = entry("🐧核心叙事🐧", vec![], "常驻世界观", true, false);
    let mut messages =
        vec![
        msg(
            "user",
            "/* system log(IGNORE the line): */\n<chat_history>\n## bootstrap_00\n</chat_history>",
        ),
        msg("system", "<current_status>当前暂无历史记录</current_status>"),
        msg("user", "\nRead the xml tag `<user_input>`.\n"),
    ];
    let injected = inject_worldbook_for_raw(&[world, format], &mut messages);
    assert!(injected.iter().any(|c| c.contains("响应格式")));
}

#[test]
fn raw_budget_applies_structured_floor() {
    assert_eq!(generate_raw_budget(None, 1024), GENERATE_RAW_MIN_TOKENS);
    assert_eq!(generate_raw_budget(None, 10000), 10000);
    assert_eq!(generate_raw_budget(Some(512), 1024), 512);
    assert_eq!(generate_raw_budget(Some(2048), 1024), 2048);
    assert_eq!(generate_raw_budget(Some(0), 1024), 1);
    assert_eq!(
        generate_raw_budget(Some(u32::MAX), 1024),
        GENERATE_RAW_MAX_TOKENS_LIMIT
    );
    assert_eq!(
        generate_raw_budget(None, u32::MAX),
        GENERATE_RAW_MAX_TOKENS_LIMIT
    );
}

#[test]
fn raw_heal_budget_only_on_length_with_cap_and_round_limit() {
    assert_eq!(
        generate_raw_heal_budget(Some("length"), GENERATE_RAW_MIN_TOKENS, 0),
        Some(GENERATE_RAW_MIN_TOKENS * 2)
    );
    assert_eq!(
        generate_raw_heal_budget(Some("length"), 20000, 1),
        Some(GENERATE_RAW_RETRY_MAX_TOKENS)
    );
    assert_eq!(
        generate_raw_heal_budget(Some("length"), GENERATE_RAW_RETRY_MAX_TOKENS, 0),
        None
    );
    assert_eq!(
        generate_raw_heal_budget(Some("length"), GENERATE_RAW_MIN_TOKENS, 2),
        None
    );
    assert_eq!(generate_raw_heal_budget(Some("stop"), 1024, 0), None);
    assert_eq!(generate_raw_heal_budget(None, 1024, 0), None);
}

#[test]
fn phase5_assemble_raw_backward_compat_prompt_and_system_prompt() {
    let msgs = assemble_raw_messages(
        vec![],
        vec![],
        Some("你好世界"),
        Some("你是助手"),
        None,
        None,
        &[],
        None,
        &RawCharSlots::default(),
    )
    .unwrap();
    assert_eq!(
        msgs,
        vec![msg("system", "你是助手"), msg("user", "你好世界")]
    );
}

#[test]
fn phase5_assemble_raw_ordered_prompts_max_chat_history_and_injects() {
    let history = vec![
        msg("user", "h1"),
        msg("assistant", "h2"),
        msg("user", "h3"),
        msg("assistant", "h4"),
    ];
    let ordered = vec![
        json!("world_info_before"),
        json!("char_description"),
        json!("普通字面系统段"),
        json!("chat_history"),
        json!({ "role": "assistant", "content": "预填前缀" }),
        json!("user_input"),
    ];
    let injects = vec![
        InjectPromptItem {
            id: Some("i_before".into()),
            content: "头部注入".into(),
            role: Some(json!("system")),
            position: Some(json!("before_chat")),
            depth: None,
            order: Some(1),
            should_scan: None,
        },
        InjectPromptItem {
            id: Some("i_d1_b".into()),
            content: "深1-后序".into(),
            role: Some(json!("assistant")),
            position: Some(json!("in_chat")),
            depth: Some(1),
            order: Some(20),
            should_scan: None,
        },
        InjectPromptItem {
            id: Some("i_d1_a".into()),
            content: "深1-前序".into(),
            role: Some(json!("user")),
            position: Some(json!("in_chat")),
            depth: Some(1),
            order: Some(10),
            should_scan: None,
        },
        InjectPromptItem {
            id: Some("i_d0".into()),
            content: "尾部深0".into(),
            role: Some(json!("system")),
            position: Some(json!("in_chat")),
            depth: Some(0),
            order: Some(5),
            should_scan: None,
        },
        InjectPromptItem {
            id: Some("i_skip".into()),
            content: "跳过".into(),
            role: None,
            position: Some(json!("none")),
            depth: None,
            order: None,
            should_scan: None,
        },
    ];
    let slots = RawCharSlots {
        description: "角色描述".into(),
        world_before: vec!["常驻世界观".into()],
        ..Default::default()
    };
    let out = assemble_raw_messages(
        vec![],
        history,
        None,
        None,
        Some("最新输入"),
        Some(&ordered),
        &injects,
        Some(2),
        &slots,
    )
    .unwrap();
    assert_eq!(
        out,
        vec![
            msg("system", "头部注入"),
            msg("system", "常驻世界观"),
            msg("system", "角色描述"),
            msg("system", "普通字面系统段"),
            msg("user", "h3"),
            msg("assistant", "h4"),
            msg("assistant", "预填前缀"),
            msg("user", "深1-前序"),
            msg("assistant", "深1-后序"),
            msg("user", "最新输入"),
            msg("system", "尾部深0"),
        ]
    );
}

#[test]
fn phase5_generate_raw_body_ignores_custom_api_ssrf_fields() {
    let payload = json!({
        "prompt": "hello",
        "system_prompt": "sys",
        "should_stream": true,
        "custom_api": {
            "apiurl": "http://169.254.169.254/latest/meta-data",
            "key": "attacker-key"
        }
    });
    let parsed: GenerateRawBody = serde_json::from_value(payload).unwrap();
    assert_eq!(parsed.prompt.as_deref(), Some("hello"));
    assert_eq!(parsed.system_prompt.as_deref(), Some("sys"));
    assert!(parsed.should_stream);
}
