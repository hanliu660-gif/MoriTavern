// API 集成测试 · 工具权限派生与鉴权 / 轮次上限 / 并行调用 / custom 白名单与严格步。
//
// 本文件由原 `tests/api_integration.rs`（137KB / 62 用例）按 `/api/*` 路由域拆分而来
// （QUALITY-FIX Q1-2,2026-09-27）：纯移动、不改行为。**拆分的实质收益是测试隔离**——
// `tests/` 下每个 `.rs` 是独立测试进程，`build_test_app()` 的 `DATA_DIR`
// （`%TEMP%\kedai-test-<pid>`）与 `OnceLock` 单例 app 随文件独立，原先「同进程共享
// settings.json / 设置覆盖层 / 流程库」的顺序耦合由此消失（既有 flake `TEST-ISO-1` 正是这一土壤）。
// **别再把它们合回一个文件。**
//
// 测试辅助函数已收敛到 `tests/common`(2026-10-25 C-2E):`test_app` / `send_json` /
// `test_lock` / `wait_terminal` 只保留一份实现;每个测试文件 `mod common;` 仍编译为
// 独立测试二进制,进程级 app 与串行锁语义不变。`test_lock()` 仍只在本二进制内串行。
//
// 共用前提：与 Node 版 `server/tests/api.test.ts` 对齐；mock 连接器 + 临时数据目录 + 免鉴权。

use crate::common;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{send_json, test_app, test_lock_with_prompt_isolation as test_lock};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn upload_character(app: &axum::Router, name: &str) -> (StatusCode, Value) {
    // 构造 multipart 表单:字段 file
    let body = format!(
        "--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/json\r\n\r\n{}\r\n--BOUND--\r\n",
        json!({
            "spec": "chara_card_v2",
            "spec_version": "1.0",
            "name": "测试角色",
            "description": "测试描述",
            "first_mes": "你好,我是测试角色",
            "custom_field": { "unknown": true }
        })
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/characters/upload")
        .header("content-type", "multipart/form-data; boundary=BOUND")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// 以指定 agent_mode 发送消息,解析 SSE 事件列表
async fn sse_events(
    app: &axum::Router,
    sid: &str,
    cid: &str,
    message: &str,
    agent_mode: &str,
) -> Vec<Value> {
    let req = Request::builder()
        .method("POST")
        .uri("/api/chat/send")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "session_id": sid,
                "character_id": cid,
                "message": message,
                "agent_mode": agent_mode,
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "chat/send 应 200");
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).to_string();
    text.split("\n\n")
        .filter_map(|block| {
            let block = block.trim();
            if block.is_empty() {
                return None;
            }
            let data_line = block.lines().find(|l| l.starts_with("data: "))?;
            serde_json::from_str(&data_line[6..]).ok()
        })
        .collect()
}

/// M1:max_tool_rounds 设置读写与校验——默认 32、PUT 后回读一致、非法值(0/201)被拒绝。
#[tokio::test]
async fn settings_max_tool_rounds_roundtrip_and_validation() {
    let _guard = test_lock().await;
    let app = test_app();
    // 默认 32
    let (_, s) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(s["max_tool_rounds"], json!(32), "默认应为 32: {s}");
    // 合法值 5
    let (status, s) = send_json(app, "PUT", "/api/settings", json!({ "max_tool_rounds": 5 })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s["settings"]["max_tool_rounds"], json!(5));
    // 非法值 0 → 拒绝并保持 5
    let (status, s) = send_json(app, "PUT", "/api/settings", json!({ "max_tool_rounds": 0 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "0 应返回 400: {s}");
    let (_, current) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(current["max_tool_rounds"], json!(5), "0 不得半提交");
    // 非法值 201(超上限 200)→ 拒绝并保持 5
    let (status, s) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({ "max_tool_rounds": 201 }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "201 应返回 400: {s}");
    let (_, current) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(current["max_tool_rounds"], json!(5), "201 不得半提交");
    // 恢复默认
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({ "max_tool_rounds": 32 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "恢复应 200");
}

/// M2 回归:并行工具调用回填为 OpenAI 标准结构——一轮 2 个 tool_calls 时,
/// 下一轮消息只含 1 条 assistant(携带完整 tool_calls[2])+ 2 条 tool 结果。
/// 旧实现为每个 call 单独追加 assistant,违反标准,严格后端会 400。
#[tokio::test]
async fn parallel_tool_calls_echoed_as_single_assistant_message() {
    let app = test_app();
    let (_, char) = upload_character(app, "并行工具.json").await;
    let cid = char["id"].as_str().unwrap().to_string();
    let (_, session) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = session["id"].as_str().unwrap().to_string();
    // mock 钩子:首轮返回 2 个 role 工具调用;第 2 轮回显 LLM 消息结构
    let events = sse_events(
        app,
        &sid,
        &cid,
        r#"[[tool_echo:role {"sides":6}]]"#,
        "agent",
    )
    .await;
    // 两个调用都有结果终态
    let results = events.iter().filter(|e| e["type"] == "tool_result").count();
    assert_eq!(results, 2, "两个并行调用都应有 tool_result: {events:?}");
    let finish = events
        .iter()
        .find(|e| e["type"] == "finish")
        .expect("缺 finish");
    let content = finish["content"].as_str().unwrap_or("");
    // 回显中应恰好一条 assistant 消息携带 2 个 tool_calls(而非两条各 1 个)
    assert!(
        content.contains("[assistant [calls:2]]"),
        "应恰好一条 assistant 消息携带完整 tool_calls[2](旧实现为两条 [calls:1]):\n{content}"
    );
    assert!(
        !content.contains("[calls:1]"),
        "不应出现单调用 assistant 消息: {content}"
    );
    // 两条 tool 结果消息
    let tool_lines = content
        .lines()
        .filter(|l| l.starts_with("[tool]") || l.starts_with("[tool "))
        .count();
    assert_eq!(tool_lines, 2, "应回填 2 条 tool 结果消息: {content}");
}
