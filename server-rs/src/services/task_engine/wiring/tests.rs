#![cfg(test)]
use super::*;

fn temp_workspace(tag: &str) -> PathBuf {
    let ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("系统时间应晚于 epoch")
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("kedai-wiring-{tag}-{}-{ns}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时工作区失败");
    dir
}

#[test]
fn single_file_requested_handles_positive_and_negated_phrases() {
    assert!(single_file_requested(
        "交付一个可直接双击运行的单文件 3D 交互场景 index.html"
    ));
    assert!(single_file_requested(
        "Final delivery: one Single-File HTML"
    ));
    assert!(single_file_requested("最终只交付一个 HTML 文件"));
    assert!(!single_file_requested("拆成多个文件维护,不要单文件交付"));
    assert!(!single_file_requested("普通多文件项目"));
}

#[test]
fn extract_exports_handles_multi_declarators_and_export_star() {
    let text = "export const a = 1, b = 2;\nexport const { c, d: e } = obj;\n\
                export function f() {}\nexport * from './x.js';\nexport default init;";
    let got = extract_exports(text);
    for name in ["a", "b", "c", "e", "f", "*", "default"] {
        assert!(
            got.iter().any(|g| g == name),
            "应提取导出名「{name}」: {got:?}"
        );
    }
}

#[test]
fn commented_out_imports_are_ignored() {
    let text = "// import { missing } from './a.js'\n/* import { alsoMissing } from './b.js' */\nconst x = 1;";
    assert!(parse_imports(text).is_empty(), "注释里的伪导入不得参与判定");
}

#[test]
fn named_import_mismatch_is_reported() {
    let ws = temp_workspace("mismatch");
    std::fs::create_dir_all(ws.join("parts")).unwrap();
    std::fs::write(
        ws.join("parts/a.js"),
        "export function generateSubIslands() {}\nexport const createSubIslands = 1;\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("main.js"),
        "import { buildSubIslands } from './parts/a.js';\nbuildSubIslands();\n",
    )
    .unwrap();
    let issues = wiring_issues(&ws, &["main.js".into(), "parts/a.js".into()], "");
    assert!(
        issues.iter().any(|i| i.contains("main.js")
            && i.contains("buildSubIslands")
            && i.contains("未被目标文件导出")),
        "应点名未导出的导入名: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn missing_module_and_asset_are_reported() {
    let ws = temp_workspace("missing");
    std::fs::write(
        ws.join("main.js"),
        "import { x } from './parts/missing.js';\nexport const y = 1;\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("index.html"),
        "<html><script src=\"./missing.js\"></script></html>",
    )
    .unwrap();
    let issues = wiring_issues(&ws, &["main.js".into(), "index.html".into()], "");
    assert!(
        issues
            .iter()
            .any(|i| i.contains("main.js") && i.contains("不存在的模块")),
        "应报告缺失模块: {issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|i| i.contains("index.html") && i.contains("不存在")),
        "应报告缺失的本地资源: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn healthy_wiring_and_export_star_are_not_flagged() {
    let ws = temp_workspace("healthy");
    std::fs::write(ws.join("a.js"), "export const A = 1;\n").unwrap();
    std::fs::write(ws.join("b.js"), "export * from './a.js';\n").unwrap();
    std::fs::write(
        ws.join("main.js"),
        "import { A } from './a.js';\nimport * as all from './b.js';\nimport './side.js';\n",
    )
    .unwrap();
    std::fs::write(ws.join("side.js"), "console.log(1);\n").unwrap();
    let issues = wiring_issues(
        &ws,
        &[
            "main.js".into(),
            "a.js".into(),
            "b.js".into(),
            "side.js".into(),
        ],
        "",
    );
    assert!(issues.is_empty(), "健康接线不得误伤: {issues:?}");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn html_inline_module_imports_are_checked() {
    let ws = temp_workspace("html-inline");
    std::fs::write(ws.join("a.js"), "export const A = 1;\n").unwrap();
    std::fs::write(
        ws.join("index.html"),
        r#"<html><script type="module">import { B } from './a.js';</script></html>"#,
    )
    .unwrap();
    let issues = wiring_issues(&ws, &["index.html".into(), "a.js".into()], "");
    assert!(
        issues.iter().any(|i| i.contains("index.html")
            && i.contains("B")
            && i.contains("未被目标文件导出")),
        "HTML 内联脚本的导入也必须核对: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn single_file_flags_local_refs_and_relative_imports() {
    let ws = temp_workspace("single");
    std::fs::write(ws.join("a.js"), "export const A = 1;\n").unwrap();
    std::fs::write(
        ws.join("index.html"),
        r#"<html><link rel="stylesheet" href="./a.css" />
<script src="./a.js"></script>
<script type="module">import { A } from './a.js'; console.log(A);</script></html>"#,
    )
    .unwrap();
    std::fs::write(ws.join("a.css"), "body{}\n").unwrap();
    let issues = wiring_issues(
        &ws,
        &["index.html".into(), "a.js".into(), "a.css".into()],
        "最终只交付一个 HTML 文件",
    );
    assert!(
        issues
            .iter()
            .any(|i| i.contains("不得引用本地外部资源 ./a.js")),
        "单文件交付不得外链本地脚本: {issues:?}"
    );
    assert!(
        issues
            .iter()
            .any(|i| i.contains("不得在脚本内导入本地模块 ./a.js")),
        "单文件交付不得相对导入本地模块: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn single_file_allows_cdn_and_data_urls() {
    let ws = temp_workspace("single-cdn");
    std::fs::write(
        ws.join("index.html"),
        r#"<html><script type="importmap">{"imports":{"three":"https://cdn/x.js"}}</script>
<script type="module">import * as THREE from "https://cdn/x.js";</script>
<img src="data:image/png;base64,AA==" /></html>"#,
    )
    .unwrap();
    let issues = wiring_issues(&ws, &["index.html".into()], "单文件交付");
    assert!(
        issues.is_empty(),
        "CDN 与 data URL 不算本地外链: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn default_import_requires_default_export() {
    let ws = temp_workspace("default");
    std::fs::write(ws.join("a.js"), "export const A = 1;\n").unwrap();
    std::fs::write(ws.join("main.js"), "import init from './a.js';\n").unwrap();
    let issues = wiring_issues(&ws, &["main.js".into(), "a.js".into()], "");
    assert!(
        issues.iter().any(|i| i.contains("default")),
        "缺少 default 导出应被报告: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

/// 展示口径会把导出名截断到 24 个;接线判定必须用完整集合,否则大模块的合法
/// 导入（第 25 个之后）会被误判成「未导出」。
#[test]
fn large_module_import_is_not_truncated_for_wiring() {
    let ws = temp_workspace("large-module");
    let exports: String = (0..40)
        .map(|i| format!("export const N{i} = {i};\n"))
        .collect();
    std::fs::write(ws.join("a.js"), exports).unwrap();
    std::fs::write(ws.join("main.js"), "import { N39 } from './a.js';\n").unwrap();
    let issues = wiring_issues(&ws, &["main.js".into(), "a.js".into()], "");
    assert!(
        issues.is_empty(),
        "大模块的合法导入不得被展示截断误伤: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn unresolved_exports_are_skipped_instead_of_guessed() {
    // 目标文件导出形态识别不了(CommonJS):不制造假失败。
    let ws = temp_workspace("cjs");
    std::fs::write(ws.join("a.js"), "module.exports = { A: 1 };\n").unwrap();
    std::fs::write(ws.join("main.js"), "import { A } from './a.js';\n").unwrap();
    let issues = wiring_issues(&ws, &["main.js".into(), "a.js".into()], "");
    assert!(
        issues.is_empty(),
        "识别不了的导出形态应跳过名字比对: {issues:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
}

/// SKY-8:落盘前的单文件文本检查——本地外链/相对 import 拦截,CDN/data 放行。
#[test]
fn single_file_text_issues_rejects_local_refs_and_relative_imports() {
    let clean = "<html><script>window.A=1;</script><script src=\"https://cdn.example/x.js\"></script></html>";
    assert!(single_file_text_issues("index.html", clean).is_empty());

    let local_ref = "<html><script src=\"./parts/a.js\"></script></html>";
    let issues = single_file_text_issues("index.html", local_ref);
    assert!(
        issues
            .iter()
            .any(|i| i.contains("单文件交付不得引用本地外部资源")),
        "{issues:?}"
    );

    let relative_import =
        "<html><script type=\"module\">import { A } from './a.js';</script></html>";
    let issues = single_file_text_issues("index.html", relative_import);
    assert!(
        issues
            .iter()
            .any(|i| i.contains("单文件交付不得在脚本内导入本地模块")),
        "{issues:?}"
    );

    let commented =
        "<html><!-- <script src=\"./a.js\"></script> --><script>window.A=1;</script></html>";
    assert!(
        single_file_text_issues("index.html", commented).is_empty(),
        "HTML 注释里的外链不得误伤"
    );
}

fn texts(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(rel, text)| (rel.to_string(), text.to_string()))
        .collect()
}

/// SKY-1:入口 `requireGlobal('BlockEngine')` vs 上游只导出 `MC_BLOCK_ENGINE`
/// ——静态判定必须点名两侧名字(不靠审计自由文本)。
#[test]
fn global_wiring_flags_renamed_global_lookup() {
    let issues = global_wiring_issues(&texts(&[
        (
            "parts/main.js",
            "var BlockEngine = requireGlobal('BlockEngine');",
        ),
        (
            "parts/block-engine.js",
            "global.MC_BLOCK_ENGINE = API;\nglobal.MC = global.MC || {};",
        ),
    ]));
    assert!(
        issues
            .iter()
            .any(|i| i.contains("requireGlobal('BlockEngine')")
                && i.contains("MC_BLOCK_ENGINE")
                && i.contains("命名不一致")),
        "{issues:?}"
    );
}

/// 生产者/消费者同名(即使分处两文件)不得误报。
#[test]
fn global_wiring_accepts_matching_global() {
    let issues = global_wiring_issues(&texts(&[
        (
            "index.html",
            "<script>window.BlockEngine = Engine;</script>",
        ),
        (
            "parts/main.js",
            "var e = requireGlobal('BlockEngine'); e.addBlock();",
        ),
    ]));
    assert!(issues.is_empty(), "{issues:?}");
}

/// 完全没导出 → 报「工作区未导出该全局」(与命名不一致区分)。
#[test]
fn global_wiring_flags_missing_global() {
    let issues = global_wiring_issues(&texts(&[(
        "parts/main.js",
        "var m = requireGlobal('MissingThing');",
    )]));
    assert!(
        issues
            .iter()
            .any(|i| i.contains("MissingThing") && i.contains("未导出该全局")),
        "{issues:?}"
    );
}

/// CDN 全局(THREE)与浏览器内置属性不算工作区导出缺失。
#[test]
fn global_wiring_ignores_ambient_and_builtin_globals() {
    let issues = global_wiring_issues(&texts(&[(
        "parts/main.js",
        "var t = requireGlobal('THREE');\nwindow.innerWidth; window.location.href; window.THREE;",
    )]));
    assert!(issues.is_empty(), "{issues:?}");
}

/// 注释里的示例与 `==` 比较不得被当成生产者/消费者。
#[test]
fn global_wiring_ignores_comments_and_comparisons() {
    let issues = global_wiring_issues(&texts(&[(
        "parts/main.js",
        "// window.Ghost = 1;\nif (window.Ghost == null) { requireGlobal('Ghost'); }",
    )]));
    assert!(
        issues
            .iter()
            .any(|i| i.contains("Ghost") && i.contains("未导出该全局")),
        "比较不是赋值,仍应报未导出: {issues:?}"
    );
    assert!(
        !issues.iter().any(|i| i.contains("注释")),
        "不得出现注释噪声: {issues:?}"
    );
}

/// `window.X` 读取与已导出名字相近但仍不同 → 报命名不一致。
#[test]
fn global_wiring_flags_read_name_mismatch() {
    let issues = global_wiring_issues(&texts(&[
        ("parts/main.js", "var e = window.BlockEngine;"),
        ("parts/engine.js", "global.MC_BLOCK_ENGINE = API;"),
    ]));
    assert!(
        issues
            .iter()
            .any(|i| i.contains("读取 window.BlockEngine") && i.contains("MC_BLOCK_ENGINE")),
        "{issues:?}"
    );
}

/// HTML 正文里的撇号不能破坏脚本扫描;内联脚本里的全局仍然参与判定。
#[test]
fn global_wiring_scans_inline_scripts_of_html() {
    let issues = global_wiring_issues(&texts(&[(
        "index.html",
        "<html><body><p>don't panic</p><script>var a = requireGlobal('Absent');</script></body></html>",
    )]));
    assert!(issues.iter().any(|i| i.contains("Absent")), "{issues:?}");
}

/// 落盘前的单文件检查也消费全局命名规则(模型手写内联时提前反馈)。
#[test]
fn single_file_text_issues_include_global_naming() {
    let html =
        "<html><script>global.MC_APP = {};\nvar a = requireGlobal('App');</script></html>";
    let issues = single_file_text_issues("index.html", html);
    assert!(
        issues
            .iter()
            .any(|i| i.contains("requireGlobal('App')") && i.contains("MC_APP")),
        "{issues:?}"
    );
}
