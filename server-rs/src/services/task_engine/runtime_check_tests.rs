#![cfg(test)]
use super::*;

fn report(json: &str) -> ProbeReport {
    serde_json::from_str(json).expect("测试报告应为合法 JSON")
}

#[test]
fn inject_probe_uses_first_head_and_last_body() {
    let html = "<html><head><title>t</title></head><body>\
                <script>var s = '</body>';</script></body></html>";
    let out = inject_probe(html);
    let head_at = out.find(PROBE_MARKER).expect("尾部探针标记应存在");
    let prelude_at = out.find("window.__kv={errors").expect("头部探针应存在");
    assert!(prelude_at < head_at, "头部探针必须先于尾部探针");
    assert!(
        out.ends_with("</body></html>"),
        "尾部探针必须插在最后一个 </body> 之前: {out}"
    );
    assert_eq!(
        out.matches("</body>").count(),
        html.matches("</body>").count(),
        "不得凭空增加或删除 body 结束标签"
    );
    assert!(
        out.contains("'</body>'"),
        "脚本字符串里的 </body> 不得被破坏"
    );
}

#[test]
fn inject_probe_handles_missing_head_and_body() {
    let out = inject_probe("<!doctype html><div>hi</div>");
    assert!(out.starts_with("<script>"), "无 head 时头部探针放在最前");
    assert!(out.contains(PROBE_MARKER), "无 body 时尾部探针追加在末尾");
    assert!(out.ends_with("</script>"));
}

#[test]
fn extract_report_decodes_percent_encoded_utf8() {
    let json =
        r#"{"errors":[],"logs":[],"canvases":1,"namespaces":[{"name":"游戏入口","ready":true}]}"#;
    let encoded = encode_uri_component(json);
    let dom = format!("<html data-kedai-probe=\"{encoded}\"></html>");
    let decoded = extract_report(&dom).expect("应能解码探针属性");
    assert_eq!(decoded, json);
}

#[test]
fn extract_report_takes_last_attribute_and_ignores_others() {
    let dom = "<div data-kedai-probe=\"%7B%7D\"></div><html data-kedai-probe=\"%7B%22canvases%22%3A2%7D\"></html>";
    assert_eq!(extract_report(dom).as_deref(), Some(r#"{"canvases":2}"#));
    assert!(extract_report("<html></html>").is_none());
}

#[test]
fn percent_decode_rejects_truncated_escape() {
    assert!(percent_decode("%E4").is_none());
    assert_eq!(percent_decode("a%20b").as_deref(), Some("a b"));
}

#[test]
fn file_url_encodes_spaces_and_chinese() {
    let url = file_url(Path::new("D:/工作 区/index.html"));
    assert!(url.starts_with("file:///D:/"), "{url}");
    assert!(!url.contains(' '), "{url}");
    assert!(
        url.contains("%E5%B7%A5"),
        "中文必须按 UTF-8 百分号编码: {url}"
    );
}

/// 健康入口:ready=true、场景与地图非空 → 无问题且已判定。
#[test]
fn evaluate_healthy_entry_passes() {
    let rep = report(
        r#"{"errors":[],"logs":[],"canvases":1,"three":true,
            "namespaces":[{"name":"GameMain","ready":true,"sceneChildren":12,"mapSize":900,
            "rendererNull":false,"nulls":[],"getState":true,
            "state":{"ready":true,"sceneChildren":12,"mapSize":900}}]}"#,
    );
    let outcome = evaluate(&rep, "做一个 3D 空岛场景,单文件交付");
    assert!(outcome.verified, "{outcome:?}");
    assert!(outcome.issues.is_empty(), "{outcome:?}");
}

/// 入口未就绪 → 点名 ready=false(实测 `GameMain` 的 boot 抛错形态)。
#[test]
fn evaluate_flags_not_ready_entry() {
    let rep = report(
        r#"{"errors":[],"logs":[],"canvases":1,"three":true,
            "namespaces":[{"name":"GameMain","ready":false,"getState":true,
            "state":{"ready":false,"version":"1.0.0"}}]}"#,
    );
    let outcome = evaluate(&rep, "3D 场景");
    assert!(
        outcome
            .issues
            .iter()
            .any(|i| i.contains("GameMain.ready=false")),
        "{outcome:?}"
    );
    assert!(
        outcome
            .issues
            .iter()
            .any(|i| i.contains("getState().ready=false")),
        "{outcome:?}"
    );
}

/// 空场景 / 空地图 / renderer=null 都要点名,并保留命名空间名。
#[test]
fn evaluate_flags_empty_scene_map_and_null_renderer() {
    let rep = report(
        r#"{"errors":[],"canvases":1,"three":true,
            "namespaces":[{"name":"App","ready":true,"sceneChildren":0,"mapSize":0,
            "rendererNull":true,"nulls":["scene"],"getState":true,
            "state":{"meshes":0,"blocks":0}}]}"#,
    );
    let outcome = evaluate(&rep, "3D 场景");
    for needle in [
        "App.scene.children 为空",
        "世界数据为空(map.size=0)",
        "App.renderer 为 null",
        "App.scene 为 null",
        "getState().meshes=0",
        "getState().blocks=0",
    ] {
        assert!(
            outcome.issues.iter().any(|i| i.contains(needle)),
            "缺少「{needle}」: {outcome:?}"
        );
    }
}

/// 未捕获错误与入口错误日志都要进失败项;跨域屏蔽文案不暴露空消息。
#[test]
fn evaluate_flags_errors_and_console_errors() {
    let rep = report(
        r#"{"errors":[{"message":"Script error.","file":"","line":0},
            {"message":"boom","file":"app.js","line":9}],
            "logs":["缺少模块 BlockEngine"],"canvases":1}"#,
    );
    let outcome = evaluate(&rep, "3D 场景");
    assert!(
        outcome
            .issues
            .iter()
            .any(|i| i.contains("跨域脚本已屏蔽详情")),
        "{outcome:?}"
    );
    assert!(
        outcome
            .issues
            .iter()
            .any(|i| i.contains("boom") && i.contains("app.js:9")),
        "{outcome:?}"
    );
    assert!(
        outcome
            .issues
            .iter()
            .any(|i| i.contains("缺少模块 BlockEngine")),
        "{outcome:?}"
    );
}

/// 3D 目标但页面没有 canvas → 失败(渲染器根本没挂到 DOM)。
#[test]
fn evaluate_requires_canvas_for_3d_goal() {
    let rep = report(r#"{"errors":[],"canvases":0,"three":true,"namespaces":[]}"#);
    let outcome = evaluate(&rep, "用 Three.js 做一个 3D 场景");
    assert!(
        outcome
            .issues
            .iter()
            .any(|i| i.contains("没有 canvas 画布")),
        "{outcome:?}"
    );
}

/// 纯静态页没有任何可判定信号 → 未判定,不误判失败。
#[test]
fn evaluate_marks_signal_less_page_unverified() {
    let rep = report(r#"{"errors":[],"canvases":0,"three":false,"namespaces":[]}"#);
    let outcome = evaluate(&rep, "写一个说明页");
    assert!(!outcome.verified, "{outcome:?}");
    assert!(outcome.issues.is_empty(), "{outcome:?}");
    assert!(
        outcome
            .notes
            .iter()
            .any(|n| n.contains("未发现可判定的运行期信号")),
        "{outcome:?}"
    );
}

/// 外部 CDN 加载失败只记提示(离线环境的网络问题不是交付缺陷)。
#[test]
fn evaluate_treats_external_resource_failure_as_note() {
    let rep = report(
        r#"{"errors":[],"resourceErrors":["https://cdn.example.com/three.min.js"],
            "canvases":1,"three":false,"namespaces":[]}"#,
    );
    let outcome = evaluate(&rep, "写一个页面");
    assert!(outcome.issues.is_empty(), "{outcome:?}");
    assert!(
        outcome.notes.iter().any(|n| n.contains("外部资源加载失败")),
        "{outcome:?}"
    );
}

/// 问题条数有上限,超出部分折成提示(不无限拉长 error 文案)。
#[test]
fn evaluate_caps_issue_count() {
    let mut names = Vec::new();
    for i in 0..12 {
        names.push(format!(
            r#"{{"name":"App{i}","ready":false,"sceneChildren":0,"mapSize":0}}"#
        ));
    }
    let rep = report(&format!(
        r#"{{"errors":[],"canvases":1,"namespaces":[{}]}}"#,
        names.join(",")
    ));
    let outcome = evaluate(&rep, "3D 场景");
    assert_eq!(outcome.issues.len(), MAX_ISSUES);
    assert!(
        outcome.notes.iter().any(|n| n.contains("未展开")),
        "{outcome:?}"
    );
}

/// 探针副本的临时路径与注入后的行号不进入用户错误;真实文件位置保留。
#[test]
fn evaluate_hides_probe_copy_path_but_keeps_real_locations() {
    let rep = report(
        r#"{"errors":[
            {"message":"boom","file":"file:///C:/Users/x/AppData/Local/Temp/kedai-runtime-check-1-0/probe.html","line":30},
            {"message":"cdn boom","file":"https://cdn.example.com/app.js","line":7}],
            "canvases":1}"#,
    );
    let outcome = evaluate(&rep, "写一个页面");
    let joined = outcome.issues.join("\n");
    assert!(joined.contains("boom"), "{joined}");
    assert!(
        !joined.contains("kedai-runtime-check"),
        "不得泄露临时探针路径: {joined}"
    );
    assert!(
        joined.contains("cdn.example.com"),
        "真实文件位置应保留: {joined}"
    );
}

/// 真实浏览器手工用例(CI/测试构建不跑):
/// `cargo test runtime_probe_real_browser -- --ignored --nocapture`
#[tokio::test]
#[ignore = "需要本机安装 Edge/Chrome,手工验收运行期自检"]
async fn runtime_probe_real_browser() {
    let browser = browser_path().expect("本机应能找到 Edge/Chrome");
    let dir = std::env::temp_dir().join(format!("kedai-probe-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("创建手工用例目录失败");
    let healthy = r#"<!doctype html><html><head></head><body><canvas id="c" width="320" height="200"></canvas>
<script>
window.App={ready:false,scene:{children:[]},engine:{map:new Map()},renderer:{}};
window.App.scene.children.push({});
window.App.engine.map.set("0,0,0",1);
window.App.ready=true;
window.App.getState=function(){return {ready:true,sceneChildren:1,mapSize:1}};
</script></body></html>"#;
    std::fs::write(dir.join("ok.html"), healthy).expect("写健康用例失败");
    let outcome = probe_with(&browser, &dir, "ok.html", "3D 场景").await;
    assert!(outcome.verified, "{outcome:?}");
    assert!(outcome.issues.is_empty(), "{outcome:?}");

    let broken = r#"<!doctype html><html><head></head><body><script>
window.App={ready:false,scene:{children:[]},engine:{map:new Map()},renderer:null};
window.App.getState=function(){return {ready:false,sceneChildren:0,mapSize:0}};
</script></body></html>"#;
    std::fs::write(dir.join("bad.html"), broken).expect("写坏用例失败");
    let outcome = probe_with(&browser, &dir, "bad.html", "3D 场景").await;
    assert!(outcome.verified, "{outcome:?}");
    assert!(!outcome.issues.is_empty(), "{outcome:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn encode_uri_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'!'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
