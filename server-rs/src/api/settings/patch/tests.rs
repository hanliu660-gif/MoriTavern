use serde_json::{json, Value};

use super::{apply, PatchError};
use crate::config::test_config;
use crate::services::settings_service::RuntimeSettings;

fn settings() -> RuntimeSettings {
    RuntimeSettings::from_config(&test_config())
}

fn body(value: Value) -> super::super::UpdateSettingsBody {
    serde_json::from_value(value).expect("测试 patch 应能反序列化")
}

fn snapshot(s: &RuntimeSettings) -> Value {
    serde_json::to_value(s).expect("设置应可序列化")
}

fn apply_err(patch: Value) -> PatchError {
    let mut s = settings();
    apply(&mut s, &body(patch)).expect_err("该字段应被判为非法")
}

#[test]
fn roleplay_patch_writes_flat_fields() {
    let mut s = settings();
    let out = apply(
        &mut s,
        &body(json!({
            "default_temperature": 0.5,
            "max_tool_rounds": 7,
            "memory_inject_limit": 0,
            "undo_enabled": false,
        })),
    )
    .expect("合法 patch 应通过");

    assert!(out.cleared_key_ids.is_empty());
    assert_eq!(s.default_temperature, 0.5);
    assert_eq!(s.max_tool_rounds, 7);
    assert_eq!(s.memory_inject_limit, 0);
    assert!(!s.undo_enabled);
    // roleplay 写入不得在 task 覆盖层留下影子值
    assert!(snapshot(&s).get("task").is_none());
}

#[test]
fn retired_targets_and_fields_cannot_redirect_writes() {
    use super::super::unsupported_target;
    assert!(!unsupported_target(None));
    assert!(!unsupported_target(Some("roleplay")));
    assert!(unsupported_target(Some("task")));
    assert!(unsupported_target(Some("unexpected")));
    let mut s = settings();
    let before = snapshot(&s);
    apply(
        &mut s,
        &body(json!({
            "task": {"default_temperature": 1.43},
            "task_team_budget_secs": 30,
            "exec_enabled": true,
            "mcp_enabled": true,
            "authorization_mode": "bypass",
            "vision_screenshot_enabled": true,
            "skill_progressive_disclosure": false
        })),
    )
    .unwrap();
    assert_eq!(snapshot(&s), before);
    let projected = super::super::projection::settings_json(&s);
    for field in [
        "task",
        "task_team_budget_secs",
        "exec_enabled",
        "mcp_enabled",
        "authorization_mode",
        "vision_screenshot_enabled",
        "skill_progressive_disclosure",
    ] {
        assert!(
            projected.get(field).is_none(),
            "{field} unexpected in settings"
        );
    }
}

#[test]
fn invalid_values_are_rejected_with_field_name() {
    let cases = [
        (json!({ "default_temperature": 2.5 }), "default_temperature"),
        (json!({ "default_top_p": -0.1 }), "default_top_p"),
        (json!({ "max_context_tokens": 1024 }), "max_context_tokens"),
        (json!({ "mvu_vars_position": "top" }), "mvu_vars_position"),
        (json!({ "preset_tail_role": "system" }), "preset_tail_role"),
        (
            json!({ "reflect_advice_role": "system" }),
            "reflect_advice_role",
        ),
        (json!({ "max_tool_rounds": 0 }), "max_tool_rounds"),
        (
            json!({ "session_budget_action": "ignore" }),
            "session_budget_action",
        ),
        (json!({ "embedding_dim": 15 }), "embedding_dim"),
        // C-2B 收口的 6 个「静默忽略」字段:现在必须是 400 + 点名字段
        (json!({ "compaction_mode": "always" }), "compaction_mode"),
        (
            json!({ "compaction_keep_recent": 1 }),
            "compaction_keep_recent",
        ),
        (
            json!({ "compaction_snip_bytes": 1_048_577 }),
            "compaction_snip_bytes",
        ),
        (json!({ "memory_inject_limit": 51 }), "memory_inject_limit"),
        (
            json!({ "memory_inject_char_budget": 20_001 }),
            "memory_inject_char_budget",
        ),
        (
            json!({ "memory_max_entries": 10_001 }),
            "memory_max_entries",
        ),
    ];

    for (patch, field) in cases {
        let err = apply_err(patch);
        assert_eq!(err.field, field, "错误必须点名具体字段");
        assert!(
            err.message.contains(field),
            "用户文案应包含字段名:{field} -> {}",
            err.message
        );
    }
}

#[test]
fn empty_patch_leaves_settings_untouched() {
    let mut s = settings();
    let before = snapshot(&s);
    let out = apply(&mut s, &body(json!({}))).expect("空 patch 应通过");
    assert!(out.cleared_key_ids.is_empty());
    assert_eq!(snapshot(&s), before, "缺省字段不得覆盖既有值");
}

#[test]
fn connection_patch_collects_explicit_clear_ids() {
    let mut s = settings();
    let first = s.connections[0].clone();
    let mut second = first.clone();
    second.id = "second".to_string();
    second.name = "第二套".to_string();
    second.api_key = "old-second".to_string();
    s.connections.push(second);

    let out = apply(
        &mut s,
        &body(json!({
            "connections": [
                { "id": first.id, "clear_api_key": true },
                { "id": "second", "api_key": "new-second" }
            ]
        })),
    )
    .expect("合法连接数组应通过");

    assert_eq!(out.cleared_key_ids, vec![first.id.clone()]);
    let saved_first = s
        .connections
        .iter()
        .find(|p| p.id == first.id)
        .expect("第一套连接仍在");
    assert!(saved_first.api_key.is_empty(), "显式清空应生效");
    let saved_second = s
        .connections
        .iter()
        .find(|p| p.id == "second")
        .expect("第二套连接仍在");
    assert_eq!(saved_second.api_key, "new-second");
}
