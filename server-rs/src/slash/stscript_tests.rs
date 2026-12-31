use super::*;

fn run_script(script: &str) -> String {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    execute_stscript(&reg, script, &mut vars).expect("应执行成功")
}

#[test]
fn pipe_and_pipe_break_and_comments_work() {
    assert_eq!(
        run_script("/pass hello | /echo {{pipe}} world"),
        "hello world"
    );
    assert_eq!(run_script("/pass hello | /echo"), "hello");
    // || 断管清空管道
    assert_eq!(run_script("/pass hello || /echo [{{pipe}}]"), "[]");
    // 注释不破坏管道
    assert_eq!(
        run_script("/pass keep | // 行注释 | /* 块注释 *| /echo {{pipe}}!"),
        "keep!"
    );
}

#[test]
fn if_else_all_rules_and_operand_resolution() {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    let out = execute_stscript(
        &reg,
        "/let hp 80 | /if left=hp right=50 rule=gt else={: /pass low :} {: /pass high :}",
        &mut vars,
    )
    .unwrap();
    assert_eq!(out, "high");

    let out2 = execute_stscript(
        &reg,
        "/if left=abc right=ABCDEF rule=in {: /pass hit :} | /else {: /pass miss :}",
        &mut vars,
    )
    .unwrap();
    assert_eq!(out2, "hit");

    let out3 = execute_stscript(
        &reg,
        "/if left=1 right=2 rule=eq {: /pass yes :} | /else {: /pass fallback :}",
        &mut vars,
    )
    .unwrap();
    assert_eq!(out3, "fallback");
}

#[test]
fn while_reevaluates_condition_and_guards_at_100() {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    let out = execute_stscript(
        &reg,
        "/let i 0 | /while left=i right=5 rule=lt {: /incvar i :} | /getvar i",
        &mut vars,
    )
    .unwrap();
    assert_eq!(out, "5");

    // 无限循环默认 100 轮护栏自动中止
    let mut vars2 = ScopeVars::new();
    let capped = execute_stscript(
        &reg,
        "/let n 0 | /while left=1 right=1 rule=eq {: /incvar n :} | /getvar n",
        &mut vars2,
    )
    .unwrap();
    assert_eq!(capped, "100");
}

#[test]
fn times_injects_zero_based_index_and_break_only_exits_inner_loop() {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    // 外层 3 次,内层在 timesIndex==1 时 break → 外层照常完成 3 轮(总计 3 次累加)
    let out = execute_stscript(
        &reg,
        "/let total 0 | /times 3 {: /times 5 {: /if left={{timesIndex}} right=1 rule=eq {: /break :} | /incvar total :} :} | /getvar total",
        &mut vars,
    )
    .unwrap();
    assert_eq!(out, "3");
}

#[test]
fn run_closure_binds_named_params_and_abort_exits_all() {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    let out = execute_stscript(
        &reg,
        "/let greet {: /pass Hi {{getvar::who}}! :} | /run greet who=千夏",
        &mut vars,
    )
    .unwrap();
    assert_eq!(out, "Hi 千夏!");

    let aborted = execute_stscript(
        &reg,
        "/times 5 {: /if left={{timesIndex}} right=2 rule=eq {: /abort stopped :} :} | /echo never",
        &mut vars,
    )
    .unwrap();
    assert_eq!(aborted, "stopped");
}

#[test]
fn chat_and_global_vars_roundtrip_and_if_resolution() {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    let res = execute_stscript_with_context(
        &reg,
        "/setvar key=hp 10 | /addvar key=hp 5 | /incvar hp | /if left=hp right=15 rule=gt {: /getvar hp :}",
        &mut vars,
        &SlashEvalContext::default(),
    )
    .unwrap();
    assert_eq!(res.pipe, "16");
    assert_eq!(vars.chat_flat.get("hp").map(String::as_str), Some("16"));

    let res2 = execute_stscript_with_context(
        &reg,
        "/setglobalvar key=score 40 | /addglobalvar key=score 2 | /getglobalvar score",
        &mut vars,
        &SlashEvalContext::default(),
    )
    .unwrap();
    assert_eq!(res2.pipe, "42");
    assert_eq!(vars.read_scope(Scope::Global, "score"), Some(json!(42)));
}

#[test]
fn event_emit_captures_named_json_positional_and_piped_events() {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    let ctx = SlashEvalContext {
        character_name: "林晚".into(),
        user_name: "旅人".into(),
        initial_pipe: "seed".into(),
        ..Default::default()
    };
    let res = execute_stscript_with_context(
        &reg,
        "/event-emit event=ui_refresh data='{\"hp\":99}' | /echo {{char}}&{{user}}:{{pipe}} | /event-emit custom_evt",
        &mut vars,
        &ctx,
    )
    .unwrap();
    assert_eq!(res.pipe, "林晚&旅人:seed");
    assert_eq!(res.outputs, vec!["林晚&旅人:seed".to_string()]);
    assert_eq!(res.events.len(), 2);
    assert_eq!(res.events[0].name, "ui_refresh");
    assert_eq!(res.events[0].args, vec![json!({"hp": 99})]);
    assert_eq!(res.events[1].name, "custom_evt");
    assert_eq!(res.events[1].args, vec![json!("林晚&旅人:seed")]);
}

#[test]
fn failed_pipeline_discards_writes_and_reports_unknown_executed_command() {
    let reg = SlashRegistry::new();
    let mut vars = ScopeVars::new();
    for script in [
        "/setvar key=hp 42 | /does-not-exist | /echo no",
        "/setvar key=hp 42 | /if left=ok right=ok rule=eq {: /does-not-exist :} | /setvar key=hp 3",
        "/times 2 {: /setvar key=hp 42 | /does-not-exist :} | /getvar hp",
    ] {
        assert!(
            execute_stscript(&reg, script, &mut vars).is_none(),
            "不能静默成功"
        );
        assert_eq!(execute_stscript(&reg, "/getvar hp", &mut vars).unwrap(), "");
    }
    assert_eq!(
        execute_stscript(
            &reg,
            "/if left=ok right=no rule=eq {: /does-not-exist :} | /echo normal",
            &mut vars
        )
        .unwrap(),
        "normal"
    );
}
