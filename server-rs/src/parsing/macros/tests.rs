// 宏与变量引擎单测:覆盖原有 Kedai 行为回归 + ST 嵌套/条件/scoped/18变量/简写/三级add/pick/original 契约。
use std::collections::HashMap;

use serde_json::json;

use crate::parsing::assistant::AssistantVars;
use crate::parsing::scopes::{Scope, ScopeVars};

use super::*;

fn ctx<'a>(history: &'a [(String, String)], vars: &'a mut HashMap<String, String>) -> MacroCtx<'a> {
    MacroCtx {
        character_name: "林晚",
        character_description: "温柔的女剑客",
        user_name: "旅人",
        user_description: "来自北方的旅人",
        user_input: "",
        personality: "冷静沉着",
        scenario: "雪山相遇",
        mes_example: "「你来了。」她握紧剑柄。",
        history,
        vars,
        assistant_vars: None,
        scopes: None,
        user_avatar_path: "",
        char_avatar_path: "",
        last_swipe_id: None,
        current_swipe_id: None,
    }
}

#[test]
fn expands_basic_macros_and_case_insensitivity() {
    let history = vec![
        ("user".to_string(), "你好".to_string()),
        ("assistant".to_string(), "你好,旅人".to_string()),
    ];
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    let out = expand_macros(
        "{{CHAR}}对{{User}}说:{{newline}}性格{{personality}},场景{{scenario}},用户{{persona}}/<BOT>/<USER>",
        &mut c,
    );
    assert!(out.contains("林晚对旅人说"));
    assert!(out.contains('\n'));
    assert!(out.contains("性格冷静沉着"));
    assert!(out.contains("场景雪山相遇"));
    assert!(out.contains("用户来自北方的旅人"));
    assert!(out.contains("/林晚/旅人"));
}

#[test]
fn expands_mes_example_and_card_aliases() {
    let history = Vec::new();
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    let out = expand_macros(
        "raw={{mes_example}};st={{mesExamples}};desc={{description}};block={{mes_example_block}}",
        &mut c,
    );
    assert!(out.contains("raw=「你来了。」她握紧剑柄。"), "{out}");
    assert!(out.contains("st=「你来了。」她握紧剑柄。"), "{out}");
    assert!(out.contains("desc=温柔的女剑客"), "{out}");
    assert!(
        out.contains("block=【对话示例】\n「你来了。」她握紧剑柄。"),
        "{out}"
    );

    c.mes_example = "";
    assert_eq!(expand_macros("x{{mes_example_block}}y", &mut c), "xy");
}

#[test]
fn expands_history_and_st_compat_macros() {
    let history = vec![
        ("user".to_string(), "第一条用户消息".to_string()),
        ("assistant".to_string(), "角色回复".to_string()),
        ("user".to_string(), "最新的用户消息".to_string()),
    ];
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    c.user_input = "当前输入";
    let out = expand_macros(
        "last={{lastMessage}};lu={{lastUserMessage}};lc={{lastCharMessage}};first={{firstMessage}};lid={{lastMessageId}};range={{allChatRange}};in={{input}};idle=[{{idle}}]",
        &mut c,
    );
    assert!(out.contains("last=最新的用户消息"), "{out}");
    assert!(out.contains("lu=最新的用户消息"), "{out}");
    assert!(out.contains("lc=角色回复"), "{out}");
    assert!(out.contains("first=第一条用户消息"), "{out}");
    assert!(out.contains("lid=2"), "{out}");
    assert!(out.contains("range=0-2"), "{out}");
    assert!(out.contains("in=当前输入"), "{out}");
    assert!(out.contains("idle=[]"), "{out}");
}

#[test]
fn random_roll_and_deterministic_pick() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    for _ in 0..20 {
        assert_eq!(expand_macros("{{random:5,5}}", &mut c), "5");
    }
    for _ in 0..20 {
        let v: i64 = expand_macros("{{roll:1d6}}", &mut c).parse().unwrap();
        assert!((1..=6).contains(&v));
        let v2: i64 = expand_macros("{{roll 1d20-10}}", &mut c).parse().unwrap();
        assert!((-9..=10).contains(&v2));
    }
    for _ in 0..20 {
        let out = expand_macros("{{random::红,蓝,绿}}", &mut c);
        assert!(["红", "蓝", "绿"].contains(&out.as_str()));
    }
    // 确定性 pick:同会话、同文本、同偏移多次调用恒相等;不同偏移可分布
    let ext = MacroExt {
        chat_id: Some("session-42"),
        ..Default::default()
    };
    let tpl = "A={{pick::甲::乙::丙::丁::戊}} B={{pick::甲::乙::丙::丁::戊}}";
    let first = expand_macros_with_ext(tpl, &mut c, &ext, false);
    for _ in 0..10 {
        assert_eq!(expand_macros_with_ext(tpl, &mut c, &ext, false), first);
    }
}

#[test]
fn st_three_tier_add_inc_dec_and_18_variable_macros() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut sv = ScopeVars::new();
    let mut c = ctx(&history, &mut vars);
    c.scopes = Some(&mut sv);

    // 1) local: setvar/getvar/addvar(数值加 + 字符串拼 + 数组 push)/incvar/decvar/hasvar/deletevar
    let out = expand_macros(
        "A{{setvar::count::3}}B{{getvar::count}}|{{addvar::count::+1}}c={{getvar::count}}|inc={{incvar::count}}|dec={{decvar::count}}",
        &mut c,
    );
    assert_eq!(out, "AB3|c=4|inc=5|dec=4");

    // 级 2:非数字字符串拼接("5" + "apples" = "5apples", "true" + "1" = "true1")
    let out2 = expand_macros(
        "{{setvar::s::5}}{{addvar::s::apples}}{{getvar::s}}|{{setvar::b::true}}{{addvar::b::1}}{{getvar::b}}",
        &mut c,
    );
    assert_eq!(out2, "5apples|true1");

    // 级 1:数组 push 先于数字判定,且 push 不做类型转换([1,2] + "3" -> [1,2,"3"])
    let out3 = expand_macros(
        "{{setvar::arr::[1,2]}}{{addvar::arr::3}}{{getvar::arr}}",
        &mut c,
    );
    assert_eq!(out3, "[1,2,\"3\"]");

    // incvar 对非数字字符串尾追加 "1";decvar 尾追加 "-1";未定义自增为 1
    let out4 = expand_macros(
        "{{setvar::w::abc}}{{incvar::w}}|{{setvar::w2::abc}}{{decvar::w2}}|{{incvar::fresh}}",
        &mut c,
    );
    assert_eq!(out4, "abc1|abc-1|1");

    // hasvar / deletevar / setvarkey / getvarkey
    let out5 = expand_macros(
        "{{hasvar::count}}/{{hasvar::missing}}{{deletevar::count}}/{{varexists::count}}|{{setvarkey::bag::sword::iron}}{{getvarkey::bag::sword}}",
        &mut c,
    );
    assert_eq!(out5, "true/false/false|iron");

    // global 9 宏完整闭环(写入 Scope::Global)
    let out6 = expand_macros(
        "{{setglobalvar::gold::10}}{{addglobalvar::gold::5}}{{getglobalvar::gold}}|{{incglobalvar::gold}}|{{decglobalvar::gold}}|{{hasglobalvar::gold}}{{deleteglobalvar::gold}}|{{hasglobalvar::gold}}|{{setglobalvarkey::cfg::lang::zh}}{{getglobalvarkey::cfg::lang}}",
        &mut c,
    );
    assert_eq!(out6, "15|16|15|true|false|zh");
}

#[test]
fn strict_args_preserves_invalid_macro_verbatim() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    // setvar 缺第二参数 → strictArgs 拒绝并原样保留
    let out = expand_macros("before {{setvar::only_one}} after", &mut c);
    assert_eq!(out, "before {{setvar::only_one}} after");
    assert!(!c.vars.contains_key("only_one"));
    // 未知宏保留外壳,但内部嵌套宏已求值
    let out2 = expand_macros("{{unknownMacro::{{char}}}}", &mut c);
    assert_eq!(out2, "{{unknownMacro::林晚}}");
}

#[test]
fn nested_macros_and_three_arg_syntaxes() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    vars.insert("林晚_心情".into(), "欣喜".into());
    let mut c = ctx(&history, &mut vars);

    // 嵌套内层先解
    assert_eq!(expand_macros("{{getvar::{{char}}_心情}}", &mut c), "欣喜");
    // 空格单参
    assert_eq!(expand_macros("{{getvar 林晚_心情}}", &mut c), "欣喜");
    assert_eq!(
        expand_macros("{{reverse Hello World}}", &mut c),
        "dlroW olleH"
    );
    // 单冒号 legacy:整段为一参,不切 ::
    assert_eq!(expand_macros("{{reverse:abc::def}}", &mut c), "fed::cba");
    // 反斜杠转义与三连花括号
    assert_eq!(
        expand_macros(r"{{{char}}} 与 \{{user\}}", &mut c),
        "{林晚} 与 {{user}}"
    );
}

#[test]
fn conditional_if_is_delayed_and_handles_nested_else() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    vars.insert("flag".into(), "true".into());
    vars.insert("zero".into(), "0".into());
    vars.insert("off_v".into(), "off".into());
    vars.insert("no_v".into(), "no".into());
    vars.insert("hp".into(), "25".into());
    let mut c = ctx(&history, &mut vars);

    // 关键契约:延迟求值,未命中分支里的 setvar 绝不执行!
    let out = expand_macros(
        "{{if .flag}}{{setvar::ran::then}}真支{{else}}{{setvar::ran::else}}假支{{/if}}|ran={{getvar::ran}}",
        &mut c,
    );
    assert_eq!(out, "真支|ran=then");

    // 假支命中时真支 setvar 不执行
    let out2 = expand_macros(
        "{{if !.flag}}{{setvar::ran2::then}}真{{else}}{{setvar::ran2::else}}假{{/if}}|ran2={{getvar::ran2}}",
        &mut c,
    );
    assert_eq!(out2, "假|ran2=else");

    // falsy 全集:"0" / "off" / "no" / "" / "false" 均判假
    assert_eq!(
        expand_macros(
            "{{if .zero}}Y{{else}}N{{/if}}{{if .off_v}}Y{{else}}N{{/if}}{{if .no_v}}Y{{else}}N{{/if}}{{if .missing}}Y{{else}}N{{/if}}",
            &mut c,
        ),
        "NNNN"
    );

    // 裸零参宏名作条件 + 比较运算 + 嵌套 if/else(顶层 else 不被内层误切)
    let out3 = expand_macros(
        "{{if personality}}{{if .hp >= 20}}高血{{else}}低血{{/if}}{{else}}无性格{{/if}}",
        &mut c,
    );
    assert_eq!(out3, "高血");

    // 内联形式 {{if::cond::then::else}}
    assert_eq!(
        expand_macros("{{if::.hp < 10::危急::安全}}", &mut c),
        "安全"
    );
}

#[test]
fn scoped_trim_dedent_preserve_flag_and_trim_macro() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);

    // ST 两步 trim + dedent(以第一非空行 4 空格为基准)
    let block = "{{setvar::doc}}\n    # 标题\n      子项\n    内容\n{{/setvar}}{{getvar::doc}}";
    assert_eq!(expand_macros(block, &mut c), "# 标题\n  子项\n内容");

    // # 保留空白标志关闭 trim + dedent
    let keep = "{{#setvar::raw}}\n    保留缩进\n{{/setvar}}[{{getvar::raw}}]";
    assert_eq!(expand_macros(keep, &mut c), "[\n    保留缩进\n]");

    // {{trim}} 后处理器剥离两侧换行
    assert_eq!(
        expand_macros("第一段\n\n{{trim}}\n\n第二段", &mut c),
        "第一段第二段"
    );
}

#[test]
fn variable_shorthands_operators_and_coalescing() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);

    // = / += / -= / ++ / --
    let out = expand_macros(
        "{{.score = 10}}{{.score += 5}}{{.score}}|{{.score++}}|{{.score -= 3}}{{.score}}|{{.score--}}",
        &mut c,
    );
    assert_eq!(out, "15|16|13|12");

    // || 与 ?? 的关键区别:已存在但为 "0" 时,|| 返回默认值,?? 返回 "0" 本身
    c.vars.insert("z".into(), "0".into());
    assert_eq!(expand_macros("{{.z || fallback}}", &mut c), "fallback");
    assert_eq!(expand_macros("{{.z ?? fallback}}", &mut c), "0");
    assert_eq!(expand_macros("{{.absent ?? fallback}}", &mut c), "fallback");

    // 比较运算
    assert_eq!(
        expand_macros("{{.score == 12}}/{{.score > 20}}", &mut c),
        "true/false"
    );
}

#[test]
fn original_consumed_once_and_outlet_and_pipe() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    let mut outlets = HashMap::new();
    outlets.insert("lore".into(), "龙族古史".into());
    let ext = MacroExt {
        original: Some("预设原词"),
        outlets: Some(&outlets),
        pipe: Some("管道数据"),
        model: Some("gpt-4o"),
        ..Default::default()
    };
    let out = expand_macros_with_ext(
        "1=[{{original}}] 2=[{{original}}] out=[{{outlet::lore}}] pipe=[{{pipe}}] m=[{{model}}]",
        &mut c,
        &ext,
        false,
    );
    assert_eq!(
        out,
        "1=[预设原词] 2=[] out=[龙族古史] pipe=[管道数据] m=[gpt-4o]"
    );
}

#[test]
fn comment_macro_removes_line() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    assert_eq!(
        expand_macros("第一行\n{{//这是一条注释}}\n第三行", &mut c),
        "第一行\n第三行"
    );
    assert_eq!(
        expand_macros("第一行\n  {{// 注释 }}  \n第三行", &mut c),
        "第一行\n第三行"
    );
    assert_eq!(expand_macros("前{{//注释}}后", &mut c), "前后");
    assert_eq!(expand_macros("前{{//注释}}\n下", &mut c), "前\n下");
    assert_eq!(expand_macros("{{//注释}}后", &mut c), "后");
}

#[test]
fn scopes_sync_and_readonly_preserves_mutations() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut av = AssistantVars::from_value(json!({ "hp": 10 }));
    let mut sv = ScopeVars::new();
    sv.sync_chat_tree(&av);
    let mut c2 = ctx(&history, &mut vars);
    c2.assistant_vars = Some(&mut av);
    c2.scopes = Some(&mut sv);
    let out = expand_macros(
        "{{setvar::hp::25}}a={{getvar::hp}}|{{addvar::hp::5}}b={{getvar::hp}}|{{setvar::tag::hi}}c={{get_chat_variable::tag}}|{{addvar::tag::!}}d={{get_chat_variable::tag}}",
        &mut c2,
    );
    assert_eq!(out, "a=25|b=30|c=\"hi\"|d=\"hi!\"");

    // readonly 展开 {{char}}/{{user}} 但绝不执行 setvar/addvar/incvar/简写赋值
    let ro = expand_macros_readonly(
        "你好{{user}},我是{{char}}{{setvar::hp::999}}{{addvar::tag::X}}{{.tag = BAD}}{{//note}}!",
        &mut c2,
    );
    assert_eq!(
        ro,
        "你好旅人,我是林晚{{setvar::hp::999}}{{addvar::tag::X}}{{.tag = BAD}}!"
    );
    assert_eq!(av.get_value("hp"), Some(&json!(30.0)));
    assert_eq!(vars.get("tag").map(String::as_str), Some("hi!"));
}

#[test]
fn scoped_variable_macros_preserved() {
    let history: Vec<(String, String)> = Vec::new();
    let mut vars = HashMap::new();
    let mut sv = ScopeVars::new();
    sv.with_scope(Scope::Global, "", json!({ "g": "全局" }));
    sv.with_scope(Scope::Character, "", json!({ "c": "角色" }));
    sv.with_scope(Scope::Preset, "", json!({ "p": "预设" }));
    sv.chat_tree = AssistantVars::from_value(json!({ "ct": "树" }));
    sv.chat_flat.insert("cf".into(), "扁平".into());
    sv.set_message_scope_id(Some("9".into()));
    sv.with_scope(Scope::Message, "9", json!({ "m": "消息" }));

    let mut c = ctx(&history, &mut vars);
    c.scopes = Some(&mut sv);
    let out = expand_macros(
        "g={{get_global_variable::g}}|c={{get_character_variable::c}}|p={{get_preset_variable::p}}|m={{get_message_variable::m}}|ct={{get_chat_variable::ct}}|cf={{get_chat_variable::cf}}",
        &mut c,
    );
    assert_eq!(
        out,
        "g=\"全局\"|c=\"角色\"|p=\"预设\"|m=\"消息\"|ct=\"树\"|cf=\"扁平\""
    );
    let mut c2 = ctx(&history, &mut vars);
    c2.scopes = Some(&mut sv);
    assert_eq!(
        expand_macros("[{{get_message_variable::ct}}]", &mut c2),
        "[\"树\"]"
    );
    let mut c3 = ctx(&history, &mut vars);
    c3.scopes = Some(&mut sv);
    assert_eq!(
        expand_macros(
            "[{{get_global_variable::nope}}]{{get_script_variable::x}}{{get_extension_variable::y}}",
            &mut c3,
        ),
        "[]{{get_script_variable::x}}{{get_extension_variable::y}}"
    );
    let mut c4 = ctx(&history, &mut vars);
    c4.scopes = Some(&mut sv);
    let out4 = expand_macros("[{{format_global_variable::g}}]", &mut c4);
    assert!(out4.contains("\"全局\""), "out4: {out4}");
}

#[test]
fn card_field_macros_expand_inner_char_user_with_cycle_guard() {
    let history = vec![];
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    c.character_name = "Hogwarts RPG";
    c.user_name = "千夏";
    c.character_description = "{{char}} 为 {{user}} 主持魔法学院；防自递归：{{description}}";
    c.personality = "<BOT> 严谨而温和，面向 <USER>";
    let ext = MacroExt {
        original: Some("原词属于 {{char}} 与 {{user}}"),
        ..Default::default()
    };
    let out = expand_macros_with_ext(
        "D={{description}}|P={{personality}}|O={{original}}",
        &mut c,
        &ext,
        false,
    );
    assert!(
        out.contains("D=Hogwarts RPG 为 千夏 主持魔法学院"),
        "out: {out}"
    );
    assert!(
        out.contains("P=Hogwarts RPG 严谨而温和，面向 千夏"),
        "out: {out}"
    );
    assert!(
        out.contains("O=原词属于 Hogwarts RPG 与 千夏"),
        "out: {out}"
    );
    assert!(
        !out.contains("{{char}}") && !out.contains("{{user}}"),
        "out: {out}"
    );
}

#[test]
fn phase5_datetimeformat_moment_tokens_literals_and_chrono_fallback() {
    use chrono::TimeZone;
    let dt = chrono::FixedOffset::east_opt(8 * 3600)
        .unwrap()
        .with_ymd_and_hms(2026, 4, 7, 14, 5, 9)
        .unwrap();
    assert_eq!(
        format_datetime_with(&dt, "YYYY-MM-DD HH:mm:ss"),
        "2026-04-07 14:05:09"
    );
    assert_eq!(
        format_datetime_with(&dt, "YY/M/D h:mm A a"),
        "26/4/7 2:05 PM pm"
    );
    assert_eq!(
        format_datetime_with(&dt, "MMMM MMM dddd ddd hh:mm Z ZZ"),
        "April Apr Tuesday Tue 02:05 +08:00 +0800"
    );
    assert_eq!(
        format_datetime_with(&dt, "YYYY-[Year]-MM [at] H:mm"),
        "2026-Year-04 at 14:05"
    );
    // 兼容已有 chrono `%` 格式串
    assert_eq!(
        format_datetime_with(&dt, "%Y/%m/%d %H:%M"),
        "2026/04/07 14:05"
    );
    // 经 expand_macros 端到端校验 {{datetimeformat::...}}
    let history = vec![];
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);
    let out = expand_macros("{{datetimeformat::YYYY-[fixed]-MM}}", &mut c);
    assert!(out.contains("-fixed-"), "应展开字面量与年份: {out}");
    assert!(
        !out.contains("YYYY") && !out.contains('['),
        "不应残留 Moment token: {out}"
    );
}

#[test]
fn phase5_scoped_trim_and_block_comments_preserve_inline_forms() {
    let history = vec![];
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);

    // Scoped trim: 不应泄漏 {{/trim}}
    assert_eq!(
        expand_macros("A[{{trim}}\n  hello {{char}}  \n{{/trim}}]B", &mut c),
        "A[hello 林晚]B"
    );
    // Inline trim 仍 100% 保留(剥离两侧换行)
    assert_eq!(expand_macros("A\n\n{{trim}}\n\nB", &mut c), "AB");

    // Scoped block comment {{//}}...{{///}}: 整段清除且不泄漏正文或 {{///}}
    assert_eq!(
        expand_macros(
            "前{{//}}秘密注释 {{setvar::leaked::1}} 嵌套{{/trim}} 后文{{///}}后",
            &mut c
        ),
        "前后"
    );
    assert!(
        !c.vars.contains_key("leaked"),
        "注释块内部宏不应被求值产生副作用"
    );
    // Inline comment {{// inline}} 仍 100% 保留
    assert_eq!(expand_macros("左{{// 单行注释}}右", &mut c), "左右");
}

#[test]
fn phase5_random_and_pick_delimiters_escaping_and_numeric_ranges() {
    let history = vec![];
    let mut vars = HashMap::new();
    let mut c = ctx(&history, &mut vars);

    // 单冒号 `::` 分隔选项
    for _ in 0..20 {
        let r = expand_macros("{{random:甲::乙}}", &mut c);
        assert!(r == "甲" || r == "乙", "single-colon :: split: {r}");
    }
    let p1 = expand_macros("{{pick:甲::乙::丙}}", &mut c);
    let p2 = expand_macros("{{pick:甲::乙::丙}}", &mut c);
    assert_eq!(p1, p2);
    assert!(["甲", "乙", "丙"].contains(&p1.as_str()), "pick: {p1}");

    // `\,` 转义逗号保留字面逗号
    for _ in 0..20 {
        let r = expand_macros("{{random:a\\,b,c}}", &mut c);
        assert!(r == "a,b" || r == "c", "escaped comma: {r}");
    }

    // `{{random::1,10}}` (双冒号) 必须作为 2 候选列表 ["1", "10"]，绝不抽到 2..=9
    for _ in 0..40 {
        let r = expand_macros("{{random::1,10}}", &mut c);
        assert!(
            r == "1" || r == "10",
            "double-colon {{random::1,10}} 应为二选一: {r}"
        );
    }

    // 单冒号纯数字范围仍兼容保留(0..10 半开区间)
    for _ in 0..20 {
        let v: i64 = expand_macros("{{random:10}}", &mut c).parse().unwrap();
        assert!((0..10).contains(&v), "got {v}");
    }
}

#[test]
fn phase5_missing_macros_avatars_quoted_vars_greeting_and_swipe_ids() {
    let history = vec![
        ("assistant".to_string(), "你好".to_string()),
        ("user".to_string(), "嗨".to_string()),
    ];
    let mut vars = HashMap::new();
    let mut avars = AssistantVars::from_value(json!({
        "state": {
            "name": "Alice \"Wonder\"",
            "hp": 95,
            "$meta": "secret_internal",
            "nested": {
                "$hidden": 1,
                "label": "line1\nline2"
            }
        }
    }));
    let mut sv = ScopeVars::new();
    sv.set_message_scope_id(Some("m1".to_string()));
    sv.with_scope(
        Scope::Message,
        "m1",
        json!({ "m": { "title": "Hello: World", "$skip": true } }),
    );
    sv.write(Scope::Chat, "c.city", json!("雾港"));
    sv.write(Scope::Chat, "c.$tmp", json!(1));
    sv.with_scope(Scope::Character, "", json!({ "ch": { "role": "剑士" } }));
    sv.with_scope(Scope::Preset, "", json!({ "pr": { "style": "古典" } }));
    sv.with_scope(Scope::Global, "", json!({ "gl": { "ver": "5.0" } }));

    let alts = vec!["备用开场1".to_string(), "备用开场2".to_string()];
    let mut c = ctx(&history, &mut vars);
    c.assistant_vars = Some(&mut avars);
    c.scopes = Some(&mut sv);
    c.user_avatar_path = "/api/avatars/user.png";
    c.char_avatar_path = "/api/avatars/char.png";
    c.current_swipe_id = Some(2);
    c.last_swipe_id = Some(3);

    let ext = MacroExt {
        char_depth_prompt: Some("角色深度提示正文"),
        char_first_message: Some("默认开场白"),
        alternate_greetings: &alts,
        last_generation_type: Some("regenerate"),
        idle_duration: Some("5 minutes"),
        first_displayed_message_id: Some(4),
        ..Default::default()
    };

    let out = expand_macros_with_ext(
        concat!(
            "ua={{userAvatarPath}}|ca={{charAvatarPath}}|",
            "ban=[{{banned::禁词}}]|dp={{charDepthPrompt}}|",
            "g0={{greeting::0}}|g1={{greeting::1}}|g2={{greeting::2}}|g9={{greeting::9}}|",
            "gen={{lastGenerationType}}|idle={{idleDuration}}|firstId={{firstDisplayedMessageId}}|",
            "td={{timeDiff::2026-01-01T10:00:00Z::2026-01-01T12:00:00Z}}|",
            "sw={{currentSwipeId}}/{{lastSwipeId}}"
        ),
        &mut c,
        &ext,
        false,
    );
    assert!(out.contains("ua=/api/avatars/user.png"), "{out}");
    assert!(out.contains("ca=/api/avatars/char.png"), "{out}");
    assert!(out.contains("ban=[]"), "{out}");
    assert!(out.contains("dp=角色深度提示正文"), "{out}");
    assert!(out.contains("g0=默认开场白"), "{out}");
    assert!(out.contains("g1=备用开场1"), "{out}");
    assert!(out.contains("g2=备用开场2"), "{out}");
    assert!(out.contains("g9=|"), "{out}");
    assert!(out.contains("gen=regenerate"), "{out}");
    assert!(out.contains("idle=5 minutes"), "{out}");
    assert!(out.contains("firstId=4"), "{out}");
    assert!(out.contains("td=2 hours"), "{out}");
    assert!(out.contains("sw=2/3"), "{out}");

    // 5 个 format_*_variable_quoted 宏: YAML 双引号字符串 + 剔除 $ 键 + 保留行首缩进
    let q_tpl = concat!(
        "msg:\n  {{format_message_variable_quoted::m}}\n",
        "chat:\n  {{format_chat_variable_quoted::c}}\n",
        "char:\n  {{format_character_variable_quoted::ch}}\n",
        "preset:\n  {{format_preset_variable_quoted::pr}}\n",
        "global:\n  {{format_global_variable_quoted::gl}}\n",
        "tree:\n  {{format_chat_variable_quoted::state}}"
    );
    let q_out = expand_macros_with_ext(q_tpl, &mut c, &ext, false);
    assert!(q_out.contains("title: \"Hello: World\""), "{q_out}");
    assert!(
        !q_out.contains("$skip")
            && !q_out.contains("$tmp")
            && !q_out.contains("$meta")
            && !q_out.contains("$hidden"),
        "应剔除 $ 前缀键: {q_out}"
    );
    assert!(q_out.contains("city: \"雾港\""), "{q_out}");
    assert!(q_out.contains("role: \"剑士\""), "{q_out}");
    assert!(q_out.contains("style: \"古典\""), "{q_out}");
    assert!(q_out.contains("ver: \"5.0\""), "{q_out}");
    assert!(
        q_out.contains("name: \"Alice \\\"Wonder\\\"\""),
        "双引号应转义: {q_out}"
    );
    assert!(
        q_out.contains("\n  hp: 95"),
        "后续行应继承行首 2 空格缩进: {q_out}"
    );

    // extract_swipe_ids_from_extra 1-based (last_swipe_id, current_swipe_id) 校验
    let extra = json!({ "swipes": ["v1", "v2", "v3"], "swipe_id": 1 });
    assert_eq!(extract_swipe_ids_from_extra(&extra), (Some(3), Some(2)));
}
