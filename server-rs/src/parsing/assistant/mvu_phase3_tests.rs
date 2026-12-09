#![cfg(test)]
use super::*;
use crate::parsing::world_book::WorldEntry;
use serde_json::{json, Map};

fn wb_entry(comment: &str, content: &str) -> WorldEntry {
    WorldEntry {
        id: 0,
        comment: comment.to_string(),
        keys: vec![],
        keys_secondary: vec![],
        regex: None,
        use_regex: false,
        content: content.to_string(),
        constant: false,
        enabled: false,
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

#[test]
fn initvar_real_yaml_sequences_vwd_tuples_multiline_merge_keys_and_meta_cleanup() {
    let yaml = r#"
<initvar>
```yaml
$meta:
  extensible: true
  strictSet: false
base_stats: &defaults
  hp: 100
  mp: 50
角色:
  <<: *defaults
  mp: 80
  好感度: [0, "初始"]
  标签: [友善, 谨慎]
  背包:
    - 木剑
    - 红药水
    - "$__META_EXTENSIBLE__$"
    - $arrayMeta: true
      $meta:
        extensible: true
  日记: |
    第一行记录
    第二行记录
  外貌: >-
    白色外套，
    淡蓝色发带
```
</initvar>
"#;
    let vars = collect_init_vars(&[wb_entry("[InitVar]", yaml)]);
    assert!(vars.tree().get("$meta").is_none(), "$meta 必须递归清除");
    assert_eq!(
        vars.get_value("角色.hp"),
        Some(&json!(100)),
        "merge key 继承 hp"
    );
    assert_eq!(
        vars.get_value("角色.mp"),
        Some(&json!(80)),
        "显式键覆盖 merge key"
    );
    assert_eq!(
        vars.get_value("角色.好感度"),
        Some(&json!([0, "初始"])),
        "VWD 二元组应保留为数组"
    );
    assert_eq!(
        vars.get_value("角色.标签"),
        Some(&json!(["友善", "谨慎"])),
        "行内数组应完整解析"
    );
    assert_eq!(
        vars.get_value("角色.背包"),
        Some(&json!(["木剑", "红药水"])),
        "YAML 序列应保留并移除 $arrayMeta 与 $__META_EXTENSIBLE__$"
    );
    assert_eq!(
        vars.get_value("角色.日记"),
        Some(&json!("第一行记录\n第二行记录\n")),
        "字面块标量 | 应保留换行"
    );
    assert_eq!(
        vars.get_value("角色.外貌"),
        Some(&json!("白色外套， 淡蓝色发带")),
        "折叠块标量 >- 应折叠并去尾换行"
    );
}

#[test]
fn initvar_json5_fallback_and_tab_indented_yaml() {
    let json5_raw = r#"
    // JSON5 风格注释
    {
      $meta: { extensible: true },
      情绪: ['平静', '初始'],
      金币: 25,
    }
    "#;
    let v1 = collect_init_vars(&[wb_entry("[initvar]", json5_raw)]);
    assert!(v1.tree().get("$meta").is_none());
    assert_eq!(v1.get_value("情绪"), Some(&json!(["平静", "初始"])));
    assert_eq!(v1.get_value("金币"), Some(&json!(25)));

    let tabbed_yaml = "主角:\n\t生命: 90\n\t道具:\n\t\t- 绳索\n\t\t- 火把";
    let v2 = collect_init_vars(&[wb_entry("[InitVar]", tabbed_yaml)]);
    assert_eq!(v2.get_value("主角.生命"), Some(&json!(90)));
    assert_eq!(v2.get_value("主角.道具"), Some(&json!(["绳索", "火把"])));
}

#[test]
fn initvar_tracks_initialized_lorebooks_and_skips_already_initialized() {
    let book_a = vec![wb_entry("[InitVar]", "hp: 100\nmana: 50")];
    let book_a_updated = vec![wb_entry("[InitVar]", "hp: 999\nextra_a: 1")];
    let book_b = vec![wb_entry("[InitVar]", "hp: 1\ngold: 200")];

    let mut stat_data = json!({});
    let mut initialized = Map::new();

    // 首次初始化 book_a
    let changed1 =
        collect_init_vars_for_lorebooks(&mut stat_data, &mut initialized, &[("BookA", &book_a)]);
    assert!(changed1);
    assert!(initialized.contains_key("BookA"));
    assert_eq!(stat_data, json!({ "hp": 100, "mana": 50 }));

    // 重跑 BookA（即便条目变化）必须跳过，且新书 BookB 以 existing-wins 合并
    let changed2 = collect_init_vars_for_lorebooks(
        &mut stat_data,
        &mut initialized,
        &[("BookA", &book_a_updated), ("BookB", &book_b)],
    );
    assert!(changed2);
    assert!(initialized.contains_key("BookB"));
    assert_eq!(stat_data["hp"], json!(100), "已有 hp 胜出且 BookA 跳过");
    assert!(
        stat_data.get("extra_a").is_none(),
        "已初始化 BookA 不应重跑"
    );
    assert_eq!(stat_data["gold"], json!(200), "新书 BookB 顶层键应补充");

    // 全部已初始化时再跑应返回 false
    let changed3 = collect_init_vars_for_lorebooks(
        &mut stat_data,
        &mut initialized,
        &[("BookA", &book_a), ("BookB", &book_b)],
    );
    assert!(!changed3);
}

#[test]
fn update_tag_alias_parses_jsonpatch_and_commands_without_truncating_plain_prose() {
    let text1 = "剧情A<Update><JSONPatch>[{\"op\":\"replace\",\"path\":\"/hp\",\"value\":42}]</JSONPatch></Update>剧情B";
    let (clean1, ops1) = parse_update_variable(text1);
    assert_eq!(clean1, "剧情A剧情B");
    assert_eq!(
        ops1,
        vec![PatchOp::Replace {
            path: "/hp".into(),
            value: json!(42),
            reason: None,
        }]
    );

    let text2 = "正文<update>_.set('mood', '开心');//微笑</update>";
    let (clean2, ops2) = parse_update_variable(text2);
    assert_eq!(clean2, "正文");
    assert_eq!(
        ops2,
        vec![PatchOp::Replace {
            path: "mood".into(),
            value: json!("开心"),
            reason: Some("微笑".into()),
        }]
    );

    // 孤立未闭合的普通英文说明 `<Update>` 不得误截断正文
    let prose = "请点击 <Update> 按钮保存配置，后续内容保持完整。";
    let (clean_prose, ops_prose) = parse_update_variable(prose);
    assert_eq!(clean_prose, prose);
    assert!(ops_prose.is_empty());

    // 被截断的真实 <Update><JSONPatch> 仍抢救有效条目并剥离残缺尾部
    let cut = "故事正文\n<Update><JSONPatch>[{\"op\":\"replace\",\"path\":\"/gold\",\"value\":88},{\"op\":\"replace\",\"path\":\"/x\",\"value\":\"截断";
    let (clean_cut, ops_cut) = parse_update_variable(cut);
    assert_eq!(clean_cut.trim(), "故事正文");
    assert_eq!(ops_cut.len(), 1);
}

#[test]
fn json_pointer_unescaping_and_literal_dots_in_keys_never_split() {
    assert_eq!(
        split_path("/NPC/Dr. Smith/hp"),
        vec!["NPC", "Dr. Smith", "hp"]
    );
    assert_eq!(
        split_path("/Dr. Smith"),
        vec!["Dr. Smith"],
        "单段 JSON Pointer 含点不得拆分"
    );
    assert_eq!(
        split_path("/a~1b"),
        vec!["a/b"],
        "单段 JSON Pointer 必须反转义 ~1"
    );
    assert_eq!(
        split_path("/a~0b"),
        vec!["a~b"],
        "单段 JSON Pointer 必须反转义 ~0"
    );
    assert_eq!(
        split_path("/a~01b/c~10d"),
        vec!["a~1b", "c/0d"],
        "RFC 6901 反转义顺序:先 ~1 后 ~0"
    );
    assert_eq!(
        split_path("/stat_data/NPC/Dr. Smith/hp"),
        vec!["NPC", "Dr. Smith", "hp"]
    );
    assert_eq!(
        split_path(r#"NPC["Dr. Smith"].hp"#),
        vec!["NPC", "Dr. Smith", "hp"]
    );
    assert_eq!(
        split_path("NPC['Dr. Smith'].hp"),
        vec!["NPC", "Dr. Smith", "hp"]
    );

    let mut vars = AssistantVars::from_value(json!({
        "NPC": {
            "Dr. Smith": { "hp": 100 }
        },
        "Dr. Who": { "age": 900 }
    }));
    let ops = parse_patch_array(&json!([
        { "op": "replace", "path": "/NPC/Dr. Smith/hp", "value": 65 },
        { "op": "replace", "path": "/Dr. Who/age", "value": 901 },
        { "op": "add", "path": "/a~1b/c~0d", "value": "escaped" }
    ]))
    .expect("应解析 JSON Patch");
    vars.apply_patches(&ops).unwrap();

    assert_eq!(vars.tree()["NPC"]["Dr. Smith"]["hp"], json!(65));
    assert!(
        vars.tree()["NPC"].get("Dr").is_none(),
        "绝不能错误拆分出 'Dr' 键"
    );
    assert_eq!(vars.tree()["Dr. Who"]["age"], json!(901));
    assert_eq!(vars.tree()["a/b"]["c~d"], json!("escaped"));
    assert_eq!(
        format_json_pointer(&split_path("/NPC/Dr. Smith/hp")),
        "/NPC/Dr. Smith/hp"
    );
    assert_eq!(format_json_pointer(&split_path("/a~1b/c~0d")), "/a~1b/c~0d");
}

#[test]
fn rfc6902_copy_and_test_ops_strict_and_lenient() {
    let mut vars = AssistantVars::from_value(json!({
        "hero": { "hp": 100, "bag": ["剑"] },
        "backup": {}
    }));
    let ops = parse_patch_array(&json!([
        { "op": "test", "path": "/hero/hp", "value": 100 },
        { "op": "copy", "from": "/hero/hp", "path": "/backup/hp" },
        { "op": "copy", "from": "/hero/bag/0", "path": "/hero/bag/-" },
        { "op": "replace", "path": "/hero/hp", "value": 80 }
    ]))
    .expect("应解析 copy/test");
    vars.apply_patches(&ops).unwrap();

    assert_eq!(vars.tree()["backup"]["hp"], json!(100));
    assert_eq!(vars.tree()["hero"]["bag"], json!(["剑", "剑"]));
    assert_eq!(vars.tree()["hero"]["hp"], json!(80));

    // 严格模式:test 失败必须回滚前序变更并返回 Err
    let failing_strict = parse_patch_array(&json!([
        { "op": "replace", "path": "/hero/hp", "value": 1 },
        { "op": "test", "path": "/backup/hp", "value": 999 },
        { "op": "replace", "path": "/backup/hp", "value": 0 }
    ]))
    .expect("应解析");
    assert!(vars.apply_patches(&failing_strict).is_err());
    assert_eq!(vars.tree()["hero"]["hp"], json!(80), "严格模式失败应回滚");
    assert_eq!(vars.tree()["backup"]["hp"], json!(100));

    // 宽容模式:test 失败必须中止后续补丁（RFC 6902 守卫语义）
    let failing_lenient = parse_patch_array(&json!([
        { "op": "test", "path": "/hero/hp", "value": 999 },
        { "op": "replace", "path": "/hero/hp", "value": 1 }
    ]))
    .expect("应解析");
    let (applied, warnings) = vars.apply_patches_lenient(&failing_lenient);
    assert_eq!(applied, 0);
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        vars.tree()["hero"]["hp"],
        json!(80),
        "test 失败后后续 replace 必须跳过"
    );

    // copy 源缺失返回 Err
    let missing_copy =
        parse_patch_array(&json!([{ "op": "copy", "from": "/no_such", "path": "/dst" }])).unwrap();
    assert!(vars.apply_patches(&missing_copy).is_err());
}

#[test]
fn compute_delta_data_tracks_changed_added_removed_and_vwd_leaves() {
    let before = json!({
        "hp": 100,
        "mood": "平静",
        "unchanged": "keep",
        "npc": {
            "好感度": [0, "初始"],
            "位置": "图书馆"
        },
        "obsolete": true
    });
    let after = json!({
        "hp": 85.0,
        "mood": "开心",
        "unchanged": "keep",
        "npc": {
            "好感度": [5, "初始"],
            "位置": "图书馆"
        },
        "new_item": "铜钥匙"
    });
    let delta = compute_delta_data(&before, &after);
    assert_eq!(
        delta,
        json!({
            "hp": "100->85",
            "mood": "平静->开心",
            "npc": {
                "好感度": "0->5"
            },
            "new_item": "铜钥匙",
            "obsolete": "true->null"
        })
    );
    assert_eq!(compute_delta_data(&before, &before), json!({}));
    assert_eq!(
        compute_delta_data(&json!({"n": 10}), &json!({"n": 10.0})),
        json!({})
    );
}
