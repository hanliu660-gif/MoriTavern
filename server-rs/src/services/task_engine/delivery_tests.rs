#![cfg(test)]
use super::delivery_facts::{collect_calls, reset_collect_calls};
use super::*;
use crate::utils::test_support::TempDataDir;

fn complete(status: TaskStatus, error: Option<&str>) -> TaskTerminal {
    TaskTerminal::Complete {
        result: "产出正文".into(),
        status,
        error: error.map(str::to_string),
    }
}

fn status_of(terminal: &TaskTerminal) -> TaskStatus {
    match terminal {
        TaskTerminal::Complete { status, .. } => *status,
        _ => panic!("本用例只构造 Complete"),
    }
}

fn error_of(terminal: &TaskTerminal) -> Option<&str> {
    match terminal {
        TaskTerminal::Complete { error, .. } => error.as_deref(),
        _ => panic!("本用例只构造 Complete"),
    }
}

fn required(items: &[&str]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|p| (p.to_string(), "【主Agent-1】写分片".to_string()))
        .collect()
}

/// 门槛输入的最小构造:不含内容问题与截断(其余用例按需覆盖字段)。
fn gate_input<'a>(
    required: &'a [(String, String)],
    missing: &'a [String],
    changed: bool,
) -> DeliveryGateInput<'a> {
    DeliveryGateInput {
        required,
        missing,
        content_issues: &[],
        truncated: &[],
        changed,
    }
}

/// 门槛关闭(未绑定工作区/策略不给写工具)→ 逐字节原样。
#[test]
fn gate_disabled_is_untouched() {
    let (out, downgraded) = apply_file_delivery_gate(
        complete(TaskStatus::Done, None),
        false,
        &gate_input(&[], &[], false),
    );
    assert!(!downgraded);
    assert_eq!(status_of(&out), TaskStatus::Done);
}

/// TMR-3 弱门槛:未声明必需文件 + 本次零变更 → Partial +「未检测到文件变更」。
#[test]
fn weak_gate_without_declarations_downgrades_zero_change() {
    let (out, downgraded) = apply_file_delivery_gate(
        complete(TaskStatus::Done, None),
        true,
        &gate_input(&[], &[], false),
    );
    assert!(downgraded);
    assert_eq!(status_of(&out), TaskStatus::Partial);
    assert!(error_of(&out).unwrap().contains("未检测到文件变更"));
}

/// 声明齐全 + 有变更 → 原样(不因门槛误伤)。
#[test]
fn declared_files_present_with_change_passes() {
    let req = required(&["index.html", "parts/ui.js"]);
    let (out, downgraded) = apply_file_delivery_gate(
        complete(TaskStatus::Done, None),
        true,
        &gate_input(&req, &[], true),
    );
    assert!(!downgraded);
    assert_eq!(status_of(&out), TaskStatus::Done);
}

/// 声明齐全但本次零变更 → Partial(TMR-3 口径:本次没有产出)。
#[test]
fn declared_files_present_without_change_downgrades() {
    let req = required(&["index.html"]);
    let (out, downgraded) = apply_file_delivery_gate(
        complete(TaskStatus::Done, None),
        true,
        &gate_input(&req, &[], false),
    );
    assert!(downgraded);
    assert_eq!(status_of(&out), TaskStatus::Partial);
    assert!(error_of(&out).unwrap().contains("未检测到文件变更"));
}

/// 必需文件缺失 → Partial,原因点名缺失文件(即使本次改过别的文件)。
#[test]
fn missing_required_files_downgrades_even_with_changes() {
    let req = required(&["index.html", "parts/ui.js"]);
    let missing = vec!["parts/ui.js".to_string()];
    let (out, downgraded) = apply_file_delivery_gate(
        complete(TaskStatus::Done, None),
        true,
        &gate_input(&req, &missing, true),
    );
    assert!(downgraded);
    assert_eq!(status_of(&out), TaskStatus::Partial);
    let error = error_of(&out).unwrap();
    assert!(error.contains("缺少必需文件"), "{error}");
    assert!(error.contains("parts/ui.js"), "{error}");
}

/// 已是 Partial(如审计不过)时保留原原因,把缺失说明追加在后面,不覆盖。
#[test]
fn missing_note_appends_existing_reason() {
    let req = required(&["index.html"]);
    let missing = vec!["index.html".to_string()];
    let (out, downgraded) = apply_file_delivery_gate(
        complete(TaskStatus::Partial, Some("审计/终审未通过")),
        true,
        &gate_input(&req, &missing, false),
    );
    assert!(downgraded);
    let error = error_of(&out).unwrap();
    assert!(error.starts_with("审计/终审未通过"), "{error}");
    assert!(error.contains("缺少必需文件"), "{error}");
}

/// SKY-6 第 3 项:声明文件有未替换 `@@` 槽位 / 空文件 → 即使文件齐全且有变更
/// 也降 Partial,并在 error 里点名具体文件与问题。
#[test]
fn content_issues_downgrade_even_when_files_present() {
    let req = required(&["index.html", "parts/main.js"]);
    let missing: Vec<String> = Vec::new();
    let issues = vec![
        "index.html:含 3 行 @@ 未替换槽位".to_string(),
        "parts/main.js:文件为空(0B)".to_string(),
    ];
    let input = DeliveryGateInput {
        required: &req,
        missing: &missing,
        content_issues: &issues,
        truncated: &[],
        changed: true,
    };
    let (out, downgraded) =
        apply_file_delivery_gate(complete(TaskStatus::Done, None), true, &input);
    assert!(downgraded);
    assert_eq!(status_of(&out), TaskStatus::Partial);
    let error = error_of(&out).unwrap();
    assert!(error.contains("交付内容校验未通过"), "{error}");
    assert!(error.contains("index.html"), "{error}");
    assert!(error.contains("@@"), "{error}");
    assert!(error.contains("parts/main.js"), "{error}");
}

/// SKY-6 第 2 项:存在被守卫截断的步骤时,即便文件齐全且有变更也要降 Partial;
/// 已有「守卫截断」原因时不重复追加。
#[test]
fn truncated_steps_force_partial_without_duplicating_reason() {
    let req = required(&["index.html"]);
    let truncated = vec!["【主Agent-1】读分片".to_string()];
    let missing: Vec<String> = Vec::new();
    let input = DeliveryGateInput {
        required: &req,
        missing: &missing,
        content_issues: &[],
        truncated: &truncated,
        changed: true,
    };
    // 执行器已写原因:只降状态,不重复追加
    let (out, downgraded) = apply_file_delivery_gate(
        complete(
            TaskStatus::Done,
            Some("以下子目标未完成(守卫截断或预算收尾),成果可能不完整:主 Agent-1「读分片」"),
        ),
        true,
        &input,
    );
    assert!(downgraded);
    assert_eq!(status_of(&out), TaskStatus::Partial);
    assert_eq!(
        error_of(&out).unwrap().matches("守卫截断").count(),
        1,
        "已有原因不得重复追加: {}",
        error_of(&out).unwrap()
    );

    // 未来模式漏写原因:门槛补一条可解释说明
    let (out2, downgraded2) =
        apply_file_delivery_gate(complete(TaskStatus::Done, None), true, &input);
    assert!(downgraded2);
    assert_eq!(status_of(&out2), TaskStatus::Partial);
    assert!(error_of(&out2).unwrap().contains("以下子目标未完成"));
}

/// 门槛输入的两类原因会同时出现:文件缺失 + 内容问题 + 截断,用户能看到全貌。
#[test]
fn gate_input_notes_combine_all_reasons() {
    let req = required(&["index.html", "parts/ui.js"]);
    let missing = vec!["parts/ui.js".to_string()];
    let issues = vec!["index.html:含 1 行 @@ 未替换槽位".to_string()];
    let truncated = vec!["【主Agent-2】总装".to_string()];
    let input = DeliveryGateInput {
        required: &req,
        missing: &missing,
        content_issues: &issues,
        truncated: &truncated,
        changed: true,
    };
    let (out, downgraded) =
        apply_file_delivery_gate(complete(TaskStatus::Done, None), true, &input);
    assert!(downgraded);
    let error = error_of(&out).unwrap();
    assert!(error.contains("缺少必需文件"), "{error}");
    assert!(error.contains("交付内容校验未通过"), "{error}");
    assert!(error.contains("未完成"), "{error}");
    let event = delivery_event_detail(&input);
    assert!(event.contains("文件产物校验未通过"), "{event}");
    assert!(event.contains("parts/ui.js"), "{event}");
}

/// 非 Complete 终态一律不碰:Followup 可以只回答文字,Failed/Noop 本就不是成功。
#[test]
fn non_complete_terminals_are_untouched() {
    let req = required(&["index.html"]);
    let missing = vec!["index.html".to_string()];
    let input = gate_input(&req, &missing, false);
    let followup = TaskTerminal::Followup {
        error: None,
        msg_text: "只回答文字".into(),
        new_result: "结果".into(),
        status: TaskStatus::Done,
    };
    let (out, downgraded) = apply_file_delivery_gate(followup, true, &input);
    assert!(!downgraded);
    assert!(matches!(out, TaskTerminal::Followup { .. }));

    let failed = TaskTerminal::Failed {
        error: Some("连接失败".into()),
    };
    let (out, downgraded) = apply_file_delivery_gate(failed, true, &input);
    assert!(!downgraded);
    assert!(matches!(out, TaskTerminal::Failed { .. }));

    let noop = TaskTerminal::Noop;
    let (out, downgraded) = apply_file_delivery_gate(noop, true, &input);
    assert!(!downgraded);
    assert!(matches!(out, TaskTerminal::Noop));
}

/// 摘要:必需文件存在性、缺失清单、变更数、内容体检与截断清单。
#[test]
fn summarize_reports_required_changed_and_missing() {
    let dir = TempDataDir::new("delivery-summary");
    let ws = dir.join("ws");
    std::fs::create_dir_all(ws.join("parts")).expect("创建摘要测试工作区失败");
    std::fs::write(ws.join("index.html"), "<html></html>").expect("写摘要测试文件失败");

    let plan = vec![
        TaskStep {
            name: "【主Agent-1】写入口".into(),
            files: vec!["index.html".into(), "../escape.js".into()],
            ..TaskStep::default()
        },
        TaskStep {
            name: "【主Agent-2】写分片".into(),
            files: vec!["index.html".into(), "parts/ui.js".into()],
            ..TaskStep::default()
        },
    ];
    let summary = summarize(&plan, &ws, vec!["index.html".into()], 2, "");
    assert!(summary.checked, "有声明时 checked 应为 true");
    assert!(summary.workspace_available);
    assert_eq!(
        summary.required.len(),
        2,
        "必需文件应去重: {:?}",
        summary.required
    );
    assert_eq!(summary.required[0].path, "index.html");
    assert!(summary.required[0].exists);
    assert_eq!(summary.required[1].path, "parts/ui.js");
    assert!(!summary.required[1].exists);
    assert_eq!(summary.missing, vec!["parts/ui.js"]);
    assert_eq!(summary.changed, vec!["index.html"]);
    assert_eq!(summary.changed_count, 2);
    assert!(
        summary.content_issues.is_empty(),
        "缺文件交给 missing,不重复报"
    );
    assert!(summary.truncated.is_empty());
}

#[test]
fn summarize_reuses_one_fact_collection_for_all_declared_file_views() {
    let dir = TempDataDir::new("delivery-facts-once");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::write(ws.join("report.txt"), "ready\n").unwrap();
    let plan = vec![TaskStep {
        name: "写报告".into(),
        files: vec!["report.txt".into()],
        ..TaskStep::default()
    }];
    reset_collect_calls();
    let summary = summarize(&plan, &ws, vec!["report.txt".into()], 1, "");
    assert!(summary.required[0].exists);
    assert!(summary.missing.is_empty());
    assert!(summary.content_issues.is_empty());
    assert_eq!(
        collect_calls(),
        1,
        "一次详情摘要的缺失/内容/exists 应共享事实"
    );
}

/// SKY-6 第 3 项:内容体检抓到未替换 `@@` 槽位 / 空文件 / 仅空白;
/// 第 2 项:截断清单来自 plan 的 partial 步骤。
#[test]
fn summarize_reports_content_issues_and_truncated_steps() {
    let dir = TempDataDir::new("delivery-content");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).expect("创建内容体检工作区失败");
    std::fs::write(
        ws.join("index.html"),
        "<html>\n/*@@BODY@@*/\n/*@@UI@@*/\n</html>",
    )
    .expect("写占位模板失败");
    std::fs::write(ws.join("empty.js"), "").expect("写空文件失败");
    std::fs::write(ws.join("blank.css"), "  \n\t\n").expect("写空白文件失败");
    std::fs::write(ws.join("ok.js"), "export const ok = 1;\n").expect("写健康文件失败");

    let plan = vec![TaskStep {
        name: "【主Agent-1】总装".into(),
        status: TaskStepStatus::Partial,
        files: vec![
            "index.html".into(),
            "empty.js".into(),
            "blank.css".into(),
            "ok.js".into(),
        ],
        ..TaskStep::default()
    }];
    let summary = summarize(&plan, &ws, vec!["index.html".into()], 1, "");
    assert_eq!(
        summary.content_issues,
        vec![
            "index.html:含 2 行 @@ 未替换槽位".to_string(),
            "empty.js:文件为空(0B)".to_string(),
            "blank.css:文件仅含空白".to_string(),
        ],
        "内容体检顺序与声明顺序一致,健康文件不误报"
    );
    assert_eq!(
        summary.truncated,
        vec!["【主Agent-1】总装".to_string()],
        "partial 步骤应进截断清单"
    );
}

/// 工作区不可访问 → 不制造假缺失(摘要只标记 workspace_available=false)。
#[test]
fn summarize_does_not_fake_missing_when_workspace_unavailable() {
    let dir = TempDataDir::new("delivery-unavailable");
    let ws = dir.join("missing-ws");
    let plan = vec![TaskStep {
        name: "【主Agent-1】写入口".into(),
        files: vec!["index.html".into()],
        ..TaskStep::default()
    }];
    let summary = summarize(&plan, &ws, Vec::new(), 0, "");
    assert!(!summary.workspace_available);
    assert!(summary.missing.is_empty(), "不可访问时不得判缺失");
    assert!(
        summary.content_issues.is_empty(),
        "不可访问时不得做内容体检"
    );
    assert!(!summary.required[0].exists);
}

/// SKY-1 确定性部分:命名导入未被目标文件导出必须进入内容体检(终态门槛同源)。
#[test]
fn content_issues_include_static_wiring_mismatch() {
    let dir = TempDataDir::new("delivery-wiring");
    let ws = dir.join("ws");
    std::fs::create_dir_all(ws.join("parts")).expect("创建接线测试工作区失败");
    std::fs::write(ws.join("parts/a.js"), "export const A = 1;\n").expect("写分片失败");
    std::fs::write(
        ws.join("index.html"),
        "<html><script type=\"module\">import { B } from './parts/a.js';</script></html>",
    )
    .expect("写入口失败");

    let issues = content_issues(
        &ws,
        &required(&["index.html", "parts/a.js"]),
        "接线一致性用例",
    );
    assert!(
        issues.iter().any(|i| i.contains("index.html")
            && i.contains("B")
            && i.contains("未被目标文件导出")),
        "应报告未导出的命名导入: {issues:?}"
    );
}

/// ALGO-6:内容体检对文本只读一次,`@@` 计数与空白判定必须与旧双读口径一致。
#[test]
fn content_issues_single_read_matches_placeholder_and_blank_checks() {
    let dir = TempDataDir::new("delivery-single-read");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).expect("创建内容体检工作区失败");
    std::fs::write(
        ws.join("slots.html"),
        "<div>@@name@@</div>\n<section>@@age@@</section>\n",
    )
    .expect("写槽位文件失败");
    std::fs::write(ws.join("blank.txt"), " \n\t\n").expect("写空白文件失败");
    std::fs::write(ws.join("ok.txt"), "ready\n").expect("写正常文件失败");

    let issues = content_issues(&ws, &required(&["slots.html", "blank.txt", "ok.txt"]), "");
    assert!(
        issues
            .iter()
            .any(|i| i.contains("slots.html") && i.contains("2 行 @@")),
        "应报告 2 行未替换槽位: {issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|i| i.contains("blank.txt") && i.contains("仅含空白")),
        "应报告仅含空白: {issues:?}"
    );
    assert!(
        !issues.iter().any(|i| i.contains("ok.txt")),
        "正常文本不得误报: {issues:?}"
    );
}

/// SKY-4:单文件目标仍外链本地分片 → 内容体检失败;健康内联不误伤。
#[test]
fn content_issues_single_file_policy_flags_local_refs_only_for_single_file_goals() {
    let dir = TempDataDir::new("delivery-single");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).expect("创建单文件测试工作区失败");
    std::fs::write(ws.join("a.js"), "export const A = 1;\n").expect("写分片失败");
    std::fs::write(
        ws.join("external.html"),
        "<html><script src=\"./a.js\"></script></html>",
    )
    .expect("写外链入口失败");
    std::fs::write(
        ws.join("inline.html"),
        "<html><script type=\"module\">const A = 1;</script></html>",
    )
    .expect("写内联入口失败");

    let single = content_issues(
        &ws,
        &required(&["external.html", "inline.html", "a.js"]),
        "最终只交付一个 HTML 文件",
    );
    assert!(
        single
            .iter()
            .any(|i| i.contains("单文件交付不得引用本地外部资源")),
        "单文件目标必须拦截本地外链: {single:?}"
    );
    assert!(
        !single.iter().any(|i| i.contains("inline.html")),
        "健康内联入口不应被误伤: {single:?}"
    );

    let multi = content_issues(
        &ws,
        &required(&["external.html", "inline.html", "a.js"]),
        "普通多文件项目",
    );
    assert!(multi.is_empty(), "非单文件目标不应拦截本地外链: {multi:?}");
}

/// SKY-8:单步磁盘事实检查——缺失/0B/空白/`@@`/非法路径逐项报告;
/// 齐全文件为空问题;工作区不可访问返回 None(不制造假 partial)。
#[test]
fn step_files_unmet_reports_missing_empty_placeholder_and_unavailable_workspace() {
    let dir = TempDataDir::new("step-files");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).expect("创建工作区失败");
    std::fs::write(ws.join("ok.txt"), "hello").expect("写健康文件失败");
    std::fs::write(ws.join("empty.txt"), "").expect("写空文件失败");
    std::fs::write(ws.join("blank.txt"), "  \n\t\n").expect("写空白文件失败");
    std::fs::write(ws.join("slot.txt"), "a\n/*@@MAIN@@*/\n").expect("写槽位文件失败");

    assert_eq!(
        step_files_unmet(&ws, &["ok.txt".to_string()]),
        Some(Vec::new()),
        "齐全且内容健康的声明文件不应有问题"
    );
    let files: Vec<String> = [
        "ok.txt",
        "missing.txt",
        "empty.txt",
        "blank.txt",
        "slot.txt",
        "../escape.txt",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let issues = step_files_unmet(&ws, &files).expect("工作区存在应可判定");
    for needle in [
        "missing.txt:文件缺失",
        "empty.txt:文件为空(0B)",
        "blank.txt:文件仅含空白",
        "slot.txt:含 1 行 @@ 未替换槽位",
        "../escape.txt:非法声明路径",
    ] {
        assert!(
            issues.iter().any(|i| i.contains(needle)),
            "应报告「{needle}」: {issues:?}"
        );
    }
    assert!(
        !issues.iter().any(|i| i.contains("ok.txt")),
        "健康文件不应被误伤: {issues:?}"
    );

    let unavailable = ws.join("not-a-dir");
    assert_eq!(
        step_files_unmet(&unavailable, &files),
        None,
        "工作区不可访问时必须返回 None(无法判定),不得制造缺失"
    );
}

/// SKY-8:单文件目标只把最后一个 HTML 当交付必需项;中间模板/分片不进必需清单。
#[test]
fn required_from_plan_for_single_file_picks_last_html_entry() {
    let step = |name: &str, files: &[&str]| TaskStep {
        name: name.into(),
        goal: String::new(),
        status: TaskStepStatus::Pending,
        result: String::new(),
        node_id: None,
        files: files.iter().map(|s| s.to_string()).collect(),
    };
    let plan = vec![
        step("shell", &["src/shell.html"]),
        step("inline", &["index.html", "parts/a.js"]),
    ];
    assert_eq!(required_from_plan(&plan).len(), 3, "全量口径不变");
    let single =
        required_from_plan_for_goal(&plan, "最终只交付一个 HTML 文件(自包含 index.html)");
    assert_eq!(single.len(), 1, "单文件目标只认最终入口: {single:?}");
    assert_eq!(single[0].0, "index.html");
    let multi = required_from_plan_for_goal(&plan, "普通多文件项目");
    assert_eq!(multi.len(), 3, "非单文件目标仍检查全部声明文件");
}

/// ALGO-2:重复声明按「首次出现胜出」去重,返回顺序保持首次出现顺序。
#[test]
fn required_from_plan_dedupes_and_keeps_first_owner() {
    let step = |name: &str, files: &[&str]| TaskStep {
        name: name.into(),
        goal: String::new(),
        status: TaskStepStatus::Pending,
        result: String::new(),
        node_id: None,
        files: files.iter().map(|s| s.to_string()).collect(),
    };
    let plan = vec![
        step("A", &["a.js", "b.js", "a.js"]),
        step("B", &["a.js", "c.js", "b.js"]),
    ];
    assert_eq!(
        required_from_plan(&plan),
        vec![
            ("a.js".to_string(), "A".to_string()),
            ("b.js".to_string(), "A".to_string()),
            ("c.js".to_string(), "B".to_string()),
        ],
        "去重必须保留首次声明与其 owner,且顺序不变"
    );
}

/// SKY-1 交付卫生:根目录未声明的 `_*`/临时后缀文件进提示清单;
/// 已声明文件、子目录与正常产物不误伤。
#[test]
fn hygiene_lists_scratch_files_and_skips_declared() {
    let dir = TempDataDir::new("delivery-hygiene");
    let ws = dir.join("ws");
    std::fs::create_dir_all(ws.join("parts")).expect("创建工作区失败");
    std::fs::write(ws.join("index.html"), "<html>ok</html>").expect("写入口失败");
    std::fs::write(ws.join("_check.js"), "console.log(1)").expect("写临时脚本失败");
    std::fs::write(ws.join("_declared.js"), "window.A=1;").expect("写声明文件失败");
    std::fs::write(ws.join("notes.orig"), "old").expect("写备份文件失败");
    std::fs::write(ws.join("readme.md"), "说明").expect("写正常文件失败");

    let required = required(&["index.html", "_declared.js"]);
    let issues = hygiene_issues(&ws, &required);
    assert!(
        issues.iter().any(|i| i.contains("_check.js")),
        "临时脚本应被提示: {issues:?}"
    );
    assert!(
        issues.iter().any(|i| i.contains("notes.orig")),
        "备份后缀应被提示: {issues:?}"
    );
    assert!(
        !issues.iter().any(|i| i.contains("_declared.js")),
        "已声明文件不得误伤: {issues:?}"
    );
    assert!(
        !issues
            .iter()
            .any(|i| i.contains("readme.md") || i.contains("index.html")),
        "正常产物不得误伤: {issues:?}"
    );
    assert!(
        !issues.iter().any(|i| i.contains("parts")),
        "子目录不得误伤: {issues:?}"
    );

    let summary = summarize(
        &[TaskStep {
            name: "写入口".into(),
            files: vec!["index.html".into(), "_declared.js".into()],
            ..TaskStep::default()
        }],
        &ws,
        vec!["index.html".into()],
        1,
        "",
    );
    assert_eq!(summary.hygiene_issues, issues, "交付摘要与直接调用同源");
}

/// SKY-1 运行期闸门的入口选择:声明入口优先;solo 未声明时回退根目录,
/// `index.html` 优先,其次最大的根级 HTML;子目录模板不参与。
#[test]
fn pick_single_file_entry_prefers_declared_then_index_then_largest() {
    let dir = TempDataDir::new("delivery-entry");
    let ws = dir.join("ws");
    std::fs::create_dir_all(ws.join("src")).expect("创建工作区失败");
    std::fs::write(ws.join("index.html"), "<html>small</html>").expect("写入口失败");
    std::fs::write(ws.join("other.html"), "<html>medium-body-medium</html>")
        .expect("写次入口失败");
    std::fs::write(
        ws.join("src/shell.html"),
        format!("<html>{}</html>", "x".repeat(256)),
    )
    .expect("写模板失败");

    assert_eq!(
        pick_single_file_entry(&ws, &required(&["src/shell.html"])),
        Some("src/shell.html".to_string()),
        "规划器声明的入口优先"
    );
    assert_eq!(
        pick_single_file_entry(&ws, &[]),
        Some("index.html".to_string()),
        "未声明时 index.html 优先"
    );

    std::fs::remove_file(ws.join("index.html")).expect("删除入口失败");
    assert_eq!(
        pick_single_file_entry(&ws, &[]),
        Some("other.html".to_string()),
        "无 index 时取最大的根级 HTML,不得选中子目录模板"
    );
}
