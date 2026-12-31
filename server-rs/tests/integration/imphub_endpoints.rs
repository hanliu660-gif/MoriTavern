// API 集成测试 · IMPHUB 批新增端点(2026-10-09):
//   全局正则库 GET/PUT /api/regex-scripts(⑥)
//   插件批量导入/导出/移动 POST /api/plugins/tools/{import,move} + GET /api/plugins/tools/export(⑦)
//   流程移动 POST /api/agent-flows/move
//   综合导出 GET /api/export/bundle?mode=(bundle v1 信封与模式取段)
//
// 与既有集成测试同款:mock 连接器 + 进程级临时数据目录 + 免鉴权;
// 测试辅助函数已收敛到 `tests/common`(2026-10-25 C-2E);每个测试文件仍是独立测试二进制。
// 本文件内的用例共享同一个 app 与数据目录,故**改目录/改库的用例必须 `test_lock()` 串行**
// (与 api_misc_assets.rs 同款文件内串行锁)。

use crate::common;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{send_json, test_app, test_lock_ref as test_lock};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tokio::sync::RwLockWriteGuard;
use tower::ServiceExt;

async fn lock() -> RwLockWriteGuard<'static, ()> {
    test_lock().write().await
}

/// 原始 body 文本(综合导出要断言**键序**,解析成 Value 会丢序:serde_json 的 Map 是 BTreeMap)
async fn send_raw(app: &axum::Router, method: &str, path: &str) -> (StatusCode, String) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

// ==================== ⑥ 全局正则库 ====================

/// 整体读写 + 宽进口径:canonical(snake_case)/酒馆(camelCase)两种键名都收,
/// 取不到查找模式的条目跳过并计数;`enabled:false` 必须往返保住(不得被归一复活)
#[tokio::test]
async fn regex_scripts_roundtrip_and_lenient_import() {
    let app = test_app();
    let _guard = lock().await;

    let (status, body) = send_json(app, "GET", "/api/regex-scripts", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["scripts"], json!([]), "初始库应为空: {body}");

    let (status, body) = send_json(
        app,
        "PUT",
        "/api/regex-scripts",
        json!({ "scripts": [
            { "id": "g1", "script_name": "停用条目", "find_regex": "/<P\\/>/g",
              "replace_string": "<b>x</b>", "markdown_only": true, "enabled": false },
            { "id": "g2", "scriptName": "酒馆形态", "findRegex": "/A/g",
              "replaceString": "B", "markdownOnly": true, "disabled": false },
            { "id": "bad", "replace_string": "只有替换体" }
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 2);
    assert_eq!(body["skipped"], 1, "缺查找模式的条目应跳过并计数: {body}");

    let (status, body) = send_json(app, "GET", "/api/regex-scripts", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let scripts = body["scripts"].as_array().unwrap();
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0]["script_name"], "停用条目");
    assert_eq!(
        scripts[0]["enabled"], false,
        "停用条目往返后不得复活: {body}"
    );
    assert_eq!(
        scripts[1]["find_regex"], "/A/g",
        "camelCase 应被归一: {body}"
    );
    assert_eq!(scripts[1]["script_name"], "酒馆形态");

    // 裸数组形态同样收(手改文件/旧导入件的宽容度)
    let (status, body) = send_json(
        app,
        "PUT",
        "/api/regex-scripts",
        json!([{ "id": "solo", "find_regex": "A", "replace_string": "B" }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);
}

// ==================== 综合导出 bundle ====================

/// 导出仅包含酒馆配置；旧版角色扮演参数与默认路径一致。
#[tokio::test]
async fn export_bundle_has_only_tavern_configuration() {
    let app = test_app();
    let _guard = lock().await;
    for route in ["/api/export/bundle", "/api/export/bundle?mode=roleplay"] {
        let (status, text) = send_raw(app, "GET", route).await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.starts_with(r#"{"ok":true,"bundle":{"kedai_import_bundle":1,"#));
        let envelope: Value = serde_json::from_str(&text).unwrap();
        let bundle = &envelope["bundle"];
        assert!(bundle.get("app_mode").is_none());
        assert_eq!(bundle["generator"]["app"], "kedai");
        assert!(bundle["generator"]["version"].is_string());
        let parts = &bundle["sections"];
        assert_eq!(parts.as_object().unwrap().len(), 3);
        assert_eq!(parts["preset_entries"]["format"], "kedai_inject");
        assert!(parts["prompts"]["system"].is_string());
        assert!(parts["regex_scripts"].is_array());
        for retired in ["plugins", "flows", "skills"] {
            assert!(parts.get(retired).is_none());
        }
        let pos = |key: &str| text.find(&format!("\"{key}\"")).unwrap();
        assert!(pos("preset_entries") < pos("prompts"));
        assert!(pos("prompts") < pos("regex_scripts"));
    }
    let (status, body) = send_raw(app, "GET", "/api/export/bundle?mode=task").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!body.contains("preset_entries"));
}

/// §2.1.3 段内归一:导出件里 floors 按 order 排序并**重编为 0..n**
/// (归一收在导出侧,导入侧才能对任意来源的 floors 直接用 order 当展示序)
#[tokio::test]
async fn export_bundle_normalizes_floor_order() {
    let app = test_app();
    let _guard = lock().await;

    common::seed_archived_prompts(json!({
        "mode": "complex",
        "simple": {},
        "floors": [
            { "id": "b", "name": "后", "content": "B", "role": "system",
              "position": "system", "depth": 0, "enabled": true, "order": 5 },
            { "id": "a", "name": "前", "content": "A", "role": "system",
              "position": "system", "depth": 0, "enabled": true, "order": 1 }
        ]
    }));

    let (status, text) = send_raw(app, "GET", "/api/export/bundle?mode=roleplay").await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_str(&text).unwrap();
    let section = &v["bundle"]["sections"]["preset_entries"];
    assert_eq!(section["format"], "kedai_inject", "判别位恒 kedai 注入形态");
    let floors = section["floors"].as_array().expect("导出件应含 floors");
    assert_eq!(floors.len(), 2);
    assert_eq!(floors[0]["name"], "前", "应按 order 排序: {text}");
    assert_eq!(floors[0]["order"], 0, "order 应重编为 0..n: {text}");
    assert_eq!(floors[1]["name"], "后");
    assert_eq!(floors[1]["order"], 1);
}
