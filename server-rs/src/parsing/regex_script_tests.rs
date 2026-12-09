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
        run_on_edit: false,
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

/// 禁用 / 空模式 / 无效正则跳过;空替换串按 ST 契约执行删除(与 apply_regex_scripts_with_options 口径一致)
#[test]
fn skips_invalid_scripts() {
    let disabled = script("A", "B", false, true);
    let empty_find = script("", "B", true, true);
    let bad_re = script("([", "B", true, true);
    let out = apply_regex_scripts("A", &[disabled, empty_find, bad_re]);
    assert_eq!(out, "A");

    let empty_repl = script("A", "", true, true);
    assert_eq!(apply_regex_scripts("A B", &[empty_repl]), " B");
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

    let ctx = Some(RegexMacroCtx::new("旅行者", "A.B+"));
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
        run_on_edit: false,
        enabled: true,
        min_depth: Some(1),
        max_depth: None,
        placement: vec![PLACEMENT_REASONING],
        trim_strings: vec![],
        substitute_regex: 1,
    };
    let macros = Some(RegexMacroCtx::new("旅人", "爱丽丝"));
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

/// Phase 4-1: 多字节 UTF-8 中文 + 4 字节 Emoji 覆盖 `replace_match_ci` 与推理块正则,零 char-boundary panic
#[test]
fn multibyte_chinese_and_emoji_in_reasoning_and_match_macro_never_panic() {
    let s1 = RegexScript {
        id: "r-utf8-1".into(),
        script_name: "中文与emoji包裹".into(),
        find_regex: "/秘密🌟(.*?)🔮/g".into(),
        replace_string: "✨【已处理:{{MATCH}}|$1】🎉".into(),
        markdown_only: false,
        prompt_only: true,
        run_on_edit: false,
        enabled: true,
        min_depth: None,
        max_depth: None,
        placement: vec![PLACEMENT_REASONING],
        trim_strings: vec!["🚀".into()],
        substitute_regex: 0,
    };
    let s2 = RegexScript {
        id: "r-utf8-2".into(),
        script_name: "短中文边界".into(),
        find_regex: "/测试/g".into(),
        replace_string: "🦊甲乙丙丁戊".into(),
        markdown_only: false,
        prompt_only: true,
        run_on_edit: false,
        enabled: true,
        min_depth: None,
        max_depth: None,
        placement: vec![PLACEMENT_REASONING],
        trim_strings: vec![],
        substitute_regex: 0,
    };
    let sample = "<think>前置🌟秘密🌟🚀核心内容🔮尾部测试</think>\n正文秘密🌟不变🔮";
    let out = apply_reasoning_regex_in_content(sample, &[s1, s2], 0, None);
    assert_eq!(
        out,
        "<think>前置🌟✨【已处理:秘密🌟核心内容🔮|核心内容】🎉尾部🦊甲乙丙丁戊</think>\n正文秘密🌟不变🔮"
    );
    // 穷举各种前导字节偏移确保 i+9 跨越 2/3/4 字节字符绝不 panic
    for prefix in ["a", "中", "🌟", "a中", "中🌟", "🌟中a", "一二三", "🎉🎊✨"] {
        let tpl = format!("{prefix}{{{{MaTcH}}}}{prefix}");
        let res = replace_match_ci(&tpl);
        assert_eq!(res, format!("{prefix}$0{prefix}"));
    }
}

/// Phase 4-2: `run_on_edit` serde 别名、ST 导入导出往返与 `is_edit: true` 过滤(对齐 ST engine.js:356-359)
#[test]
fn run_on_edit_serde_roundtrip_and_is_edit_filtering() {
    // 1) serde 反序列化兼容 snake_case / camelCase alias / 缺省 false
    let from_camel: RegexScript = serde_json::from_value(json!({
        "id": "e1",
        "script_name": "编辑触发",
        "find_regex": "/foo/g",
        "replace_string": "bar",
        "markdown_only": false,
        "prompt_only": true,
        "runOnEdit": true,
        "enabled": true
    }))
    .unwrap();
    assert!(from_camel.run_on_edit);

    let from_default: RegexScript = serde_json::from_value(json!({
        "id": "e2",
        "script_name": "默认不触发",
        "find_regex": "/foo/g",
        "replace_string": "bar",
        "markdown_only": false,
        "enabled": true
    }))
    .unwrap();
    assert!(!from_default.run_on_edit);

    // 2) normalize_script + ST 导出往返忠实保留 runOnEdit: true/false
    let st_raw = json!({
        "id": "e-st",
        "scriptName": "编辑钩子",
        "findRegex": "/OLD/g",
        "replaceString": "NEW",
        "placement": [1, 2],
        "disabled": false,
        "markdownOnly": false,
        "promptOnly": false,
        "runOnEdit": true
    });
    let norm = normalize_script(&st_raw).unwrap();
    assert!(norm.run_on_edit);
    let exported = to_st_regex_json(&norm);
    assert_eq!(exported["runOnEdit"], json!(true));
    assert_eq!(normalize_script(&exported).unwrap(), norm);

    // 3) is_edit = true 跳过 !run_on_edit; is_edit = false 两条均执行
    let mut edit_yes = script("/A/g", "X", true, false);
    edit_yes.run_on_edit = true;
    let mut edit_no = script("/B/g", "Y", true, false);
    edit_no.run_on_edit = false;
    let scripts = [edit_yes, edit_no];

    let on_edit = apply_regex_scripts_with_options(
        "A B",
        &scripts,
        RegexApplyOptions::for_edit(PLACEMENT_AI_OUTPUT, false, true, Some(0), None),
    );
    assert_eq!(
        on_edit, "X B",
        "is_edit=true 必须跳过 run_on_edit=false 的脚本"
    );

    let on_normal = apply_regex_scripts_with_options(
        "A B",
        &scripts,
        RegexApplyOptions::for_prompt(PLACEMENT_AI_OUTPUT, Some(0), None),
    );
    assert_eq!(on_normal, "X Y", "is_edit=false 两条均应执行");

    // 推理块同样尊重 is_edit
    let mut reason_no = script("/秘/g", "X", true, false);
    reason_no.placement = vec![PLACEMENT_REASONING];
    reason_no.run_on_edit = false;
    let reason_out = apply_reasoning_regex_in_content_with_options_and_depth(
        "<think>秘</think>",
        std::slice::from_ref(&reason_no),
        RegexApplyOptions::for_edit(PLACEMENT_REASONING, false, true, Some(0), None),
        |_, _| Some(0),
    );
    assert_eq!(reason_out, "<think>秘</think>");
}

/// Phase 4-3: `substitute_regex` (0/1/2)、`trim_strings` 与 `replace_string` 全量大小写不敏感只读宏展开
#[test]
fn substitute_regex_raw_escaped_and_trim_replace_full_macros() {
    let session_vars = HashMap::from([
        ("alt_pat".to_string(), "(?:红|蓝)药水".to_string()),
        ("literal_tok".to_string(), "A.B+[1]{2}".to_string()),
        ("shared".to_string(), "会话值".to_string()),
        ("trim_me".to_string(), "[废料]".to_string()),
        ("A.B+_secret".to_string(), "剑(EX)".to_string()),
    ]);
    let global_vars = HashMap::from([
        ("g_tag".to_string(), "全局[标]".to_string()),
        ("shared".to_string(), "全局值".to_string()),
        ("g_trim".to_string(), "<噪声>".to_string()),
    ]);
    let macros = Some(
        RegexMacroCtx::new("旅人.Pro", "A.B+")
            .with_session_vars(&session_vars)
            .with_global_vars(&global_vars),
    );

    // 1) substitute_regex = 0: 不展开 find_regex 中的宏
    let mut mode0 = script("/{{user}}/g", "HIT", true, false);
    mode0.substitute_regex = 0;
    assert_eq!(
        apply_prompt_regex_scripts(
            "{{user}} 旅人.Pro",
            std::slice::from_ref(&mode0),
            PLACEMENT_AI_OUTPUT,
            0,
            macros,
        ),
        "HIT 旅人.Pro"
    );

    // 2) substitute_regex = 1 (RAW): 大小写不敏感展开正则片段 + 保留 \{tag\} 字面花括号
    let mut mode1 = script(
        r"/\{pkg\}\s+({{getvar::alt_pat}})/g",
        "{{USER}}拿到[$1]-{{getvar::shared}}/{{getglobalvar::shared}}",
        true,
        false,
    );
    mode1.substitute_regex = 1;
    assert_eq!(
        apply_prompt_regex_scripts(
            "{pkg} 红药水 & {pkg} 蓝药水",
            std::slice::from_ref(&mode1),
            PLACEMENT_AI_OUTPUT,
            0,
            macros,
        ),
        "旅人.Pro拿到[红药水]-会话值/全局值 & 旅人.Pro拿到[蓝药水]-会话值/全局值"
    );

    // 3) substitute_regex = 2 (ESCAPED): 仅转义顶层宏值(含嵌套 {{getvar::{{char}}_secret}}),不破坏外围正则与前瞻
    let mut mode2 = script(
        r"/({{USER}}|{{CHAR}}|{{getvar::literal_tok}}|{{getglobalvar::g_tag}}|{{getvar::{{char}}_secret}})(?=\s*!)/g",
        "命中($1)",
        true,
        false,
    );
    mode2.substitute_regex = 2;
    let text = "旅人.Pro! 旅人XPro! A.B+! AXB+! A.B+[1]{2}! 全局[标]! 剑(EX)!";
    let res2 = apply_prompt_regex_scripts(
        text,
        std::slice::from_ref(&mode2),
        PLACEMENT_AI_OUTPUT,
        0,
        macros,
    );
    assert_eq!(
        res2,
        "命中(旅人.Pro)! 旅人XPro! 命中(A.B+)! AXB+! 命中(A.B+[1]{2})! 命中(全局[标])! 命中(剑(EX))!"
    );

    // 4) trim_strings + replace_string 全量宏展开(大小写不敏感 {{CHAR}}/{{getvar}}/{{getglobalvar}})
    let mut with_trims = script(
        r"/<item>([\s\S]*?)<\/item>/g",
        "归{{CHAR}}所有:[$1]-{{GETGLOBALVAR::g_tag}}",
        true,
        false,
    );
    with_trims.trim_strings = vec![
        "{{USER}}".into(),
        "{{getvar::trim_me}}".into(),
        "{{getglobalvar::g_trim}}".into(),
    ];
    let res3 = apply_prompt_regex_scripts(
        "<item>旅人.Pro[废料]圣剑<噪声></item>",
        std::slice::from_ref(&with_trims),
        PLACEMENT_AI_OUTPUT,
        0,
        macros,
    );
    assert_eq!(res3, "归A.B+所有:[圣剑]-全局[标]");
}

/// Phase 4-4: 无损破坏性正则(`!markdown_only && !prompt_only`)在提示词装配/显示/直接路径全量生效
#[test]
fn lossless_destructive_regex_runs_in_prompt_markdown_and_direct_paths() {
    let mut destructive = script("/RAW_SECRET/g", "CLEAN", true, false);
    destructive.prompt_only = false;
    let mut prompt_only = script("/P_ONLY/g", "P_DONE", true, false);
    prompt_only.prompt_only = true;
    let mut md_only = script("/M_ONLY/g", "M_DONE", true, true);
    md_only.prompt_only = false;
    let mut both_only = script("/BOTH/g", "B_DONE", true, true);
    both_only.prompt_only = true;

    let all = [destructive, prompt_only, md_only, both_only];
    let input = "RAW_SECRET P_ONLY M_ONLY BOTH";

    // 提示词装配: destructive + prompt_only + both_only 生效, md_only 跳过
    assert_eq!(
        apply_prompt_regex_scripts(input, &all, PLACEMENT_AI_OUTPUT, 0, None),
        "CLEAN P_DONE M_ONLY B_DONE"
    );
    // 显示层渲染: destructive + md_only + both_only 生效, prompt_only 跳过
    assert_eq!(
        apply_regex_scripts_with_options(
            input,
            &all,
            RegexApplyOptions::for_markdown(PLACEMENT_AI_OUTPUT, Some(0), None),
        ),
        "CLEAN P_ONLY M_DONE B_DONE"
    );
    // 直接路径(!is_markdown && !is_prompt): 仅 destructive (!markdown_only && !prompt_only) 生效
    assert_eq!(
        apply_regex_scripts_with_options(
            input,
            &all,
            RegexApplyOptions {
                placement: PLACEMENT_AI_OUTPUT,
                is_markdown: false,
                is_prompt: false,
                is_edit: false,
                depth: Some(0),
                macros: None,
            },
        ),
        "CLEAN P_ONLY M_ONLY BOTH"
    );
}
