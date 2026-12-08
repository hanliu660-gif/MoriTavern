use super::*;
use serde_json::json;

fn script(find: &str, repl: &str, enabled: bool, markdown_only: bool) -> RegexScript {
    RegexScript {
        id: "x".into(),
        script_name: "t".into(),
        find_regex: find.into(),
        replace_string: repl.into(),
        markdown_only,
        prompt_only: false,
        enabled,
        min_depth: None,
        max_depth: None,
        placement: default_legacy_placement(),
        substitute_regex: 0,
        trim_strings: Vec::new(),
    }
}

/// 从 extensions.regex_scripts 提取
#[test]
fn extracts_from_extensions() {
    let raw = json!({
        "extensions": {
            "regex_scripts": [
                { "id": "1", "scriptName": "状态栏", "findRegex": "/<StatusPlaceHolderImpl\\/>/g", "replaceString": "<div class=\"status\">状态</div>", "markdownOnly": true, "disabled": false },
                { "id": "2", "scriptName": "去除标记", "findRegex": "<UpdateVariable>[\\s\\S]*?</UpdateVariable>", "replaceString": "", "markdownOnly": true, "disabled": false }
            ]
        }
    });
    let scripts = extract_regex_scripts(&raw);
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0].script_name, "状态栏");
    assert!(scripts[0].markdown_only);
    assert!(scripts[0].enabled);
}

/// 楼层深度限制保留:wuwa 卡「删除远楼层开场标记」minDepth=2(只对远楼层生效),
/// 归一化丢弃它会使渲染层误删当前开场的占位符,主开场界面永远空白
#[test]
fn preserves_floor_depth_limits() {
    let raw = json!({
        "extensions": {
            "regex_scripts": [
                { "id": "1", "scriptName": "删除远楼层开场标记", "findRegex": "\\[角色创建与故事开场\\]", "replaceString": "", "markdownOnly": true, "disabled": false, "minDepth": 2, "maxDepth": null },
                { "id": "2", "scriptName": "蛇形键", "find_regex": "/A/g", "replace_string": "B", "markdown_only": true, "enabled": true, "min_depth": 3 }
            ]
        }
    });
    let scripts = extract_regex_scripts(&raw);
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0].min_depth, Some(2));
    assert_eq!(scripts[0].max_depth, None);
    assert_eq!(scripts[1].min_depth, Some(3));
}

/// V3 data.extensions 布局
#[test]
fn extracts_from_v3_data() {
    let raw = json!({
        "data": {
            "extensions": {
                "regex_scripts": [
                    { "id": "1", "scriptName": "s", "findRegex": "/A/g", "replaceString": "B", "markdownOnly": true, "disabled": false }
                ]
            }
        }
    });
    let scripts = extract_regex_scripts(&raw);
    assert_eq!(scripts.len(), 1);
}

/// JS 风格模式拆分
#[test]
fn splits_js_regex() {
    assert_eq!(
        split_js_regex("/<StatusPlaceHolderImpl\\/>/g").0,
        "<StatusPlaceHolderImpl\\/>"
    );
    assert_eq!(split_js_regex("/abc/i").1, "i");
    assert_eq!(split_js_regex("plain").0, "plain");
}

/// 占位符替换生效
#[test]
fn replaces_placeholder() {
    let s = script(
        r"/<StatusPlaceHolderImpl\s*\/?>/",
        "<b>状态</b>",
        true,
        true,
    );
    let out = apply_regex_scripts("你好 <StatusPlaceHolderImpl/> 再见", &[s]);
    assert_eq!(out, "你好 <b>状态</b> 再见");
}

/// 多脚本顺序替换
#[test]
fn applies_in_order() {
    let s1 = script("A", "B", true, true);
    let s2 = script("B", "C", true, true);
    // "A B" → s1(A→B) → "B B" → s2(B→C) → "C C"(顺序替换的自然结果)
    let out = apply_regex_scripts("A B", &[s1, s2]);
    assert_eq!(out, "C C");
}

/// 禁用 / 空替换串 / 无效正则跳过
#[test]
fn skips_invalid_scripts() {
    let disabled = script("A", "B", false, true);
    let empty_repl = script("A", "", true, true);
    let bad_re = script("([", "B", true, true);
    let out = apply_regex_scripts("A", &[disabled, empty_repl, bad_re]);
    assert_eq!(out, "A");
}

/// snake_case 键名兼容(部分导出器写 find_regex/replace_string/script_name/markdown_only,
/// 只认 camelCase 会把整批脚本静默丢弃 → 角色卡界面只有文字没有 HTML)
#[test]
fn extracts_snake_case_keys() {
    let raw = json!({
        "extensions": {
            "regex_scripts": [
                { "id": "1", "script_name": "状态栏", "find_regex": "/<StatusPlaceHolderImpl\\/>/g", "replace_string": "<div>状态</div>", "markdown_only": true, "disabled": false }
            ]
        }
    });
    let scripts = extract_regex_scripts(&raw);
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].script_name, "状态栏");
    assert_eq!(scripts[0].replace_string, "<div>状态</div>");
    assert!(scripts[0].markdown_only);
    assert!(scripts[0].enabled);
}

/// 混合键名:camelCase 优先,缺项回退 snake_case
#[test]
fn mixed_key_styles_fallback() {
    let raw = json!({
        "extensions": {
            "regex_scripts": [
                { "findRegex": "/A/g", "replace_string": "B" }
            ]
        }
    });
    let scripts = extract_regex_scripts(&raw);
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].find_regex, "/A/g");
    assert_eq!(scripts[0].replace_string, "B");
}

/// 归一化对**本机序列化形态**往返安全(全局正则库整库读写要经它重新归一):
/// `enabled: false` 必须保住——只认 `disabled` 会让停用条目在读—写往返后静默复活。
#[test]
fn serialized_script_roundtrip_keeps_enabled() {
    let s = script("A", "B", false, true);
    let value = serde_json::to_value(&s).unwrap();
    let back = normalize_script(&value).expect("本机形态应可归一");
    assert!(!back.enabled, "停用条目往返后不得复活");
    assert_eq!(back.find_regex, "A");
    assert_eq!(back.replace_string, "B");
    assert!(back.markdown_only);
    // 酒馆形态仍按 disabled 取反(旧口径零变化)
    let st_off = json!({ "findRegex": "/A/g", "replaceString": "B", "disabled": true });
    assert!(!normalize_script(&st_off).unwrap().enabled);
    let st_on = json!({ "findRegex": "/A/g", "replaceString": "B", "disabled": false });
    assert!(normalize_script(&st_on).unwrap().enabled);
}

/// promptOnly / prompt_only 字段归一化(供前端跳过仅注入提示词的脚本)
#[test]
fn preserves_prompt_only_flag() {
    let raw = json!({
        "extensions": {
            "regex_scripts": [
                { "findRegex": "/X/g", "replaceString": "Y", "markdownOnly": false, "promptOnly": true },
                { "find_regex": "/A/g", "replace_string": "B", "markdown_only": true, "prompt_only": false }
            ]
        }
    });
    let scripts = extract_regex_scripts(&raw);
    assert_eq!(scripts.len(), 2);
    assert!(scripts[0].prompt_only);
    assert!(!scripts[0].markdown_only);
    assert!(!scripts[1].prompt_only);
    assert!(scripts[1].markdown_only);
}

#[test]
fn prompt_regex_pipeline_handles_delete_depth_placement_captures_and_lookahead() {
    let raw = json!({
        "extensions": {
            "regex_scripts": [
                { "scriptName": "删变量", "findRegex": "/<UpdateVariable>[\\s\\S]*?<\\/UpdateVariable>/g", "replaceString": "", "promptOnly": true, "markdownOnly": false, "placement": [2] },
                { "scriptName": "10楼留总结", "findRegex": "/[\\s\\S]*?<summary>([\\s\\S]*?)<\\/summary>[\\s\\S]*/g", "replaceString": "摘要:$1", "promptOnly": true, "markdownOnly": false, "placement": [2], "minDepth": 10 },
                { "scriptName": "仅前端美化", "findRegex": "/正文/g", "replaceString": "<b>正文</b>", "promptOnly": false, "markdownOnly": true, "placement": [2] },
                { "scriptName": "前瞻去重", "findRegex": "/(啊)(?=啊)/g", "replaceString": "", "promptOnly": true, "markdownOnly": false, "placement": [2] }
            ]
        }
    });
    let scripts = extract_regex_scripts(&raw);
    let msg = "正文啊啊啊<UpdateVariable>x</UpdateVariable><summary>主角到达学院</summary>";
    // depth=2, assistant: 删变量 + 前瞻去重生效, 10楼留总结未到 minDepth, 仅前端美化跳过
    let d2 = apply_prompt_regex_scripts(msg, &scripts, PLACEMENT_AI_OUTPUT, 2, None);
    assert_eq!(d2, "正文啊<summary>主角到达学院</summary>");
    // depth=10, assistant: 10楼留总结生效且 $1 捕获组展开
    let d10 = apply_prompt_regex_scripts(msg, &scripts, PLACEMENT_AI_OUTPUT, 10, None);
    assert_eq!(d10, "摘要:主角到达学院");
    // depth=10, user: placement=[2] 不作用于用户输入
    let u10 = apply_prompt_regex_scripts(msg, &scripts, PLACEMENT_USER_INPUT, 10, None);
    assert_eq!(u10, msg);
}

/// ST 老数据迁移规则一(`regex.migration`):`MD_DISPLAY = 0` 剔除、单独 `[0]` 铺满 `[1,2,3,5,6]`、双 only 置真且幂等
#[test]
fn migrates_legacy_md_display_zero_solo_and_combined() {
    let solo = json!({
        "findRegex": "/<Status\\/>/g",
        "replaceString": "<b>状态</b>",
        "placement": [0],
        "markdownOnly": false,
        "promptOnly": false
    });
    let s_solo = normalize_script(&solo).expect("单独 [0] 应成功迁移");
    assert_eq!(s_solo.placement, vec![1, 2, 3, 5, 6]);
    assert!(s_solo.markdown_only, "[0] 迁移必须置 markdown_only=true");
    assert!(s_solo.prompt_only, "[0] 迁移必须置 prompt_only=true");
    // 往返幂等校验
    let roundtrip = normalize_script(&serde_json::to_value(&s_solo).unwrap()).unwrap();
    assert_eq!(roundtrip, s_solo);

    let combined = json!({
        "findRegex": "/A/g",
        "replaceString": "B",
        "placement": [0, 2],
        "markdownOnly": false,
        "promptOnly": false
    });
    let s_comb = normalize_script(&combined).expect("[0, 2] 应保留剩余有效项");
    assert_eq!(s_comb.placement, vec![PLACEMENT_AI_OUTPUT]);
    assert!(s_comb.markdown_only);
    assert!(s_comb.prompt_only);
}

/// ST 老数据迁移规则二(`regex.migration`):历史空号 `4`(原 `sendAs`)单独转 `[3]`(`SLASH_COMMAND`),混合则剔除 `4`
#[test]
fn migrates_legacy_send_as_four_solo_and_combined() {
    let solo_four = json!({
        "findRegex": "/foo/g",
        "replaceString": "bar",
        "promptOnly": true,
        "placement": [4]
    });
    let s_solo = normalize_script(&solo_four).expect("单独 [4] 应迁移为 [3]");
    assert_eq!(s_solo.placement, vec![PLACEMENT_SLASH_COMMAND]);
    assert_eq!(
        apply_prompt_regex_scripts(
            "foo",
            std::slice::from_ref(&s_solo),
            PLACEMENT_SLASH_COMMAND,
            0,
            None
        ),
        "bar"
    );
    assert_eq!(
        apply_prompt_regex_scripts(
            "foo",
            std::slice::from_ref(&s_solo),
            PLACEMENT_AI_OUTPUT,
            0,
            None
        ),
        "foo"
    );

    let mixed_four = json!({
        "findRegex": "/foo/g",
        "replaceString": "bar",
        "promptOnly": true,
        "placement": [2, 4]
    });
    let s_mixed = normalize_script(&mixed_four).expect("[2, 4] 应剔除空号 4");
    assert_eq!(s_mixed.placement, vec![PLACEMENT_AI_OUTPUT]);
    assert_eq!(
        apply_prompt_regex_scripts(
            "foo",
            std::slice::from_ref(&s_mixed),
            PLACEMENT_AI_OUTPUT,
            0,
            None
        ),
        "bar"
    );
    assert_eq!(
        apply_prompt_regex_scripts(
            "foo",
            std::slice::from_ref(&s_mixed),
            PLACEMENT_SLASH_COMMAND,
            0,
            None
        ),
        "foo"
    );

    // [0, 4] 级联迁移:先剔 0 剩 [4] 并置双 only,再将单独 [4] 迁为 [3]
    let zero_and_four = json!({
        "findRegex": "/foo/g",
        "replaceString": "bar",
        "placement": [0, 4]
    });
    let s_both = normalize_script(&zero_and_four).unwrap();
    assert_eq!(s_both.placement, vec![PLACEMENT_SLASH_COMMAND]);
    assert!(s_both.markdown_only && s_both.prompt_only);
}

/// `placement` 缺失/null(旧版 Kedai 兜底 `[1, 2]`)与显式空数组 `[]`(ST 契约:永不自动触发)严格区分且往返保真
#[test]
fn distinguishes_missing_placement_from_explicit_empty_placement() {
    let legacy_missing = json!({
        "findRegex": "/hello/g",
        "replaceString": "world",
        "promptOnly": true
    });
    let s_missing = normalize_script(&legacy_missing).unwrap();
    assert_eq!(
        s_missing.placement,
        vec![PLACEMENT_USER_INPUT, PLACEMENT_AI_OUTPUT]
    );
    assert_eq!(
        apply_prompt_regex_scripts(
            "hello",
            std::slice::from_ref(&s_missing),
            PLACEMENT_USER_INPUT,
            0,
            None
        ),
        "world"
    );
    assert_eq!(
        apply_prompt_regex_scripts(
            "hello",
            std::slice::from_ref(&s_missing),
            PLACEMENT_AI_OUTPUT,
            0,
            None
        ),
        "world"
    );
    assert_eq!(
        apply_prompt_regex_scripts(
            "hello",
            std::slice::from_ref(&s_missing),
            PLACEMENT_WORLD_INFO,
            0,
            None
        ),
        "hello"
    );
    // 直接 serde 反序列化旧 derived_json(无 placement 键)同样回退 [1, 2]
    let serde_legacy: RegexScript = serde_json::from_value(json!({
        "id": "old",
        "script_name": "旧派生列",
        "find_regex": "/hello/g",
        "replace_string": "world",
        "markdown_only": false,
        "enabled": true
    }))
    .unwrap();
    assert_eq!(
        serde_legacy.placement,
        vec![PLACEMENT_USER_INPUT, PLACEMENT_AI_OUTPUT]
    );

    // 显式空数组 placement: [] → 永不自动触发,且经序列化落盘往返后仍为 []
    let explicit_empty = json!({
        "findRegex": "/hello/g",
        "replaceString": "world",
        "promptOnly": true,
        "placement": []
    });
    let s_empty = normalize_script(&explicit_empty).unwrap();
    assert!(s_empty.placement.is_empty());
    for p in ALL_VALID_PLACEMENTS {
        assert_eq!(
            apply_prompt_regex_scripts("hello", std::slice::from_ref(&s_empty), p, 0, None),
            "hello",
            "空 placement 数组在位点 {p} 下不得自动触发"
        );
    }
    let wire = serde_json::to_value(&s_empty).unwrap();
    assert_eq!(
        wire["placement"],
        json!([]),
        "序列化必须显式保留空数组以防重读变回默认 [1,2]"
    );
    let rt_norm = normalize_script(&wire).unwrap();
    assert!(rt_norm.placement.is_empty());
    let rt_serde: RegexScript = serde_json::from_value(wire).unwrap();
    assert!(rt_serde.placement.is_empty());
}

/// 五个有效 `placement` 常量(1/2/3/5/6)与字符串数字旧字段(`substituteRegex: "2"`, `minDepth: "2"`/`-1`/`""`)兼容
#[test]
fn placement_constants_and_stringified_legacy_fields() {
    assert_eq!(ALL_VALID_PLACEMENTS, [1, 2, 3, 5, 6]);
    assert_eq!(PLACEMENT_MD_DISPLAY_LEGACY, 0);
    assert_eq!(PLACEMENT_USER_INPUT, 1);
    assert_eq!(PLACEMENT_AI_OUTPUT, 2);
    assert_eq!(PLACEMENT_SLASH_COMMAND, 3);
    assert_eq!(PLACEMENT_SEND_AS_LEGACY, 4);
    assert_eq!(PLACEMENT_WORLD_INFO, 5);
    assert_eq!(PLACEMENT_REASONING, 6);

    let raw = json!({
        "extensions": {
            "regex_scripts": [
                { "findRegex": "/{{char}}/g", "replaceString": "角色", "promptOnly": true, "placement": [5, 6], "substituteRegex": "2", "minDepth": "1" },
                { "findRegex": "/slash/g", "replaceString": "cmd", "promptOnly": true, "placement": [3], "minDepth": -1, "maxDepth": "" }
            ]
        }
    });
    let scripts = extract_regex_scripts(&raw);
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0].substitute_regex, 2);
    assert_eq!(scripts[0].min_depth, Some(1));
    assert_eq!(scripts[1].min_depth, None);
    assert_eq!(scripts[1].max_depth, None);

    let ctx = Some(RegexMacroCtx {
        user_name: "旅行者",
        char_name: "A.B+",
    });
    // substituteRegex="2"(ESCAPED):字面匹配 "A.B+",不把 '.' 当通配符匹配 "AXB+"
    assert_eq!(
        apply_prompt_regex_scripts("A.B+ AXB+", &scripts, PLACEMENT_WORLD_INFO, 1, ctx),
        "角色 AXB+"
    );
    assert_eq!(
        apply_prompt_regex_scripts("A.B+", &scripts, PLACEMENT_REASONING, 1, ctx),
        "角色"
    );
    assert_eq!(
        apply_prompt_regex_scripts("A.B+", &scripts, PLACEMENT_REASONING, 0, ctx),
        "A.B+",
        "depth=0 < minDepth=1 应跳过"
    );
    assert_eq!(
        apply_prompt_regex_scripts("slash", &scripts, PLACEMENT_SLASH_COMMAND, 0, ctx),
        "cmd"
    );
}

#[test]
fn export_st_regex_scripts_roundtrip_preserves_camel_case_fields() {
    let raw = json!({
        "id": "r-rt",
        "scriptName": "去思考标签",
        "findRegex": "/<think>[\\s\\S]*?<\\/think>/gi",
        "replaceString": "",
        "trimStrings": ["  "],
        "placement": [2, 6],
        "disabled": false,
        "markdownOnly": true,
        "promptOnly": false,
        "substituteRegex": 2,
        "minDepth": 1,
        "maxDepth": 5
    });
    let norm = normalize_script(&raw).expect("应成功归一");
    let exported = export_st_regex_scripts(std::slice::from_ref(&norm));
    let arr = exported.as_array().expect("导出应为数组");
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["scriptName"], "去思考标签");
    assert_eq!(arr[0]["findRegex"], "/<think>[\\s\\S]*?<\\/think>/gi");
    assert_eq!(arr[0]["disabled"], false);
    assert_eq!(arr[0]["markdownOnly"], true);
    assert_eq!(arr[0]["substituteRegex"], 2);
    assert_eq!(arr[0]["minDepth"], 1);
    assert_eq!(arr[0]["maxDepth"], 5);
    let reparsed = normalize_script(&arr[0]).expect("导出 JSON 应可无损回导");
    assert_eq!(reparsed, norm);
}

#[test]
fn reasoning_placement_transforms_inline_reasoning_blocks_without_touching_narrative() {
    let script = RegexScript {
        id: "r-reason".into(),
        script_name: "推理脱敏".into(),
        find_regex: "/{{char}}机密/g".into(),
        replace_string: "[已脱敏]".into(),
        markdown_only: false,
        prompt_only: true,
        enabled: true,
        min_depth: Some(1),
        max_depth: None,
        placement: vec![PLACEMENT_REASONING],
        trim_strings: vec![],
        substitute_regex: 1,
    };
    let macros = Some(RegexMacroCtx {
        user_name: "旅人",
        char_name: "爱丽丝",
    });
    let sample = "<think>这里有爱丽丝机密</think>\n正文中的爱丽丝机密不受影响\n<reasoning>另一段爱丽丝机密</reasoning>";
    let at_d1 = apply_reasoning_regex_in_content(sample, std::slice::from_ref(&script), 1, macros);
    assert_eq!(
        at_d1,
        "<think>这里有[已脱敏]</think>\n正文中的爱丽丝机密不受影响\n<reasoning>另一段[已脱敏]</reasoning>"
    );
    // depth=0 < min_depth=1 不触发
    let at_d0 = apply_reasoning_regex_in_content(sample, std::slice::from_ref(&script), 0, macros);
    assert_eq!(at_d0, sample);
}
