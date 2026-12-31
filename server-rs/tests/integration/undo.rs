// 真实路由下的酒馆变量和记忆写入、按次确认、故障恢复及调用追踪测试。
use crate::common;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{send_json, test_app_mock as test_app, test_lock};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::path::PathBuf;
use tower::ServiceExt;

/// 测试数据目录(与 lib.rs build_test_app 同规则:temp/kedai-test-{pid})。
/// build_test_app 的数据目录是**进程级共享**单例,生命周期等于测试进程,
/// 不能套 RAII 守卫(会删掉后续用例要用的库)。
fn data_dir() -> PathBuf {
    std::env::temp_dir().join(format!("kedai-test-{}", std::process::id()))
}

/// 上传空角色卡(mock 连接器不依赖角色内容;name 仅作标识)
async fn upload_character(app: &axum::Router, name: &str) -> String {
    let body = format!(
        "--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}.json\"\r\nContent-Type: application/json\r\n\r\n{}\r\n--BOUND--\r\n",
        json!({ "spec": "chara_card_v2", "spec_version": "1.0", "name": name, "description": "测试", "first_mes": "你好" })
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/characters/upload")
        .header("content-type", "multipart/form-data; boundary=BOUND")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let char: Value = serde_json::from_slice(&bytes).unwrap();
    char["id"].as_str().unwrap().to_string()
}

async fn create_session(app: &axum::Router, cid: &str) -> String {
    let (status, session) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "建会话应 201: {session}");
    session["id"].as_str().unwrap().to_string()
}

/// 按客户端顺序消费流，收到具体的工具请求后只对该次调用回答。
async fn confirmed_chat(
    app: &axum::Router,
    sid: &str,
    cid: &str,
    marker: &str,
    allow: bool,
) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/chat/send")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"session_id":sid,"character_id":cid,"message":marker,"agent_mode":"agent"})
                .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut body = resp.into_body();
    let mut buffer: Vec<u8> = Vec::new();
    let mut offset = 0;
    let mut answered = 0;
    loop {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(12), body.frame())
            .await
            .expect("等待本地流事件超时");
        let Some(frame) = frame else { break };
        let Ok(data) = frame.unwrap().into_data() else {
            continue;
        };
        buffer.extend_from_slice(&data);
        while let Some(n) = buffer[offset..].iter().position(|b| *b == b'\n') {
            let line = std::str::from_utf8(&buffer[offset..offset + n])
                .unwrap()
                .trim();
            offset += n + 1;
            let Some(text) = line.strip_prefix("data:") else {
                continue;
            };
            let Ok(event) = serde_json::from_str::<Value>(text.trim()) else {
                continue;
            };
            if event["type"] != "tool_authorization_required" {
                continue;
            }
            assert_eq!(event["session_id"], sid);
            assert!(event["run_id"].as_str().is_some_and(|s| !s.is_empty()));
            assert!(event["call_id"].as_str().is_some_and(|s| !s.is_empty()));
            let decision = json!({"session_id":sid,"tool":event["name"],"scope":if allow{"once"}else{"deny"},
                "run_id":event["run_id"],"call_id":event["call_id"]});
            let mut old = decision.clone();
            old["scope"] = json!("session");
            assert_eq!(
                send_json(app, "POST", "/api/chat/tool-confirm", old)
                    .await
                    .0,
                StatusCode::BAD_REQUEST
            );
            let mut mismatch = decision.clone();
            mismatch["tool"] = json!("wrong");
            assert_eq!(
                send_json(app, "POST", "/api/chat/tool-confirm", mismatch)
                    .await
                    .0,
                StatusCode::CONFLICT
            );
            let (status, result) =
                send_json(app, "POST", "/api/chat/tool-confirm", decision.clone()).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(result["ok"], true);
            assert_eq!(
                send_json(app, "POST", "/api/chat/tool-confirm", decision)
                    .await
                    .0,
                StatusCode::CONFLICT
            );
            answered += 1;
        }
    }
    let text = String::from_utf8(buffer).unwrap();
    assert!(text.contains("\"type\":\"finish\"") || text.contains("\"type\": \"finish\""));
    if marker.contains("tool:calculator") {
        assert_eq!(answered, 0);
    } else {
        assert_eq!(answered, 1, "每次剧情写操作都应只确认一次");
        assert!(text.contains("tool_authorization_resolved"));
    }
    text
}

async fn send_tool_chat(app: &axum::Router, sid: &str, cid: &str, marker: &str) -> String {
    confirmed_chat(app, sid, cid, marker, true).await
}

/// 会话快照列表(新→旧)
async fn list_undo(app: &axum::Router, sid: &str) -> Vec<Value> {
    let (status, res) = send_json(
        app,
        "GET",
        &format!("/api/chat/sessions/{sid}/undo"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "undo 列表应 200: {res}");
    res["snapshots"].as_array().cloned().unwrap_or_default()
}

async fn restore(app: &axum::Router, id: &str) -> (StatusCode, Value) {
    send_json(app, "POST", &format!("/api/undo/{id}/restore"), json!({})).await
}

async fn setup(app: &axum::Router, name: &str) -> (String, String) {
    let cid = upload_character(app, name).await;
    let sid = create_session(app, &cid).await;
    (cid, sid)
}

/// ③ update_variables 后 restore → 变量树复原
#[tokio::test]
async fn update_variables_restore_recovers_tree() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "undo 变量").await;

    // 预置变量树(走 PUT 整树覆写)
    let (status, res) = send_json(
        app,
        "PUT",
        "/api/variables",
        json!({ "session_id": sid, "scope": "chat", "data": { "score": 5 } }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "PUT variables 应 200: {res}");

    send_tool_chat(
        app,
        &sid,
        &cid,
        r#"[[tool:update_variables {"patches":[{"op":"replace","path":"/score","value":99}]}]]"#,
    )
    .await;
    let (_, vars) = send_json(
        app,
        "GET",
        &format!("/api/variables?session_id={sid}"),
        json!({}),
    )
    .await;
    assert_eq!(vars["data"]["score"], json!(99), "工具应已把 score 改为 99");

    let snaps = list_undo(app, &sid).await;
    assert_eq!(
        snaps.len(),
        1,
        "update_variables 应产生 1 条快照: {snaps:?}"
    );
    assert_eq!(snaps[0]["tool_name"], json!("update_variables"));
    assert_eq!(snaps[0]["label"], json!("更新变量树"));

    let (status, res) = restore(app, snaps[0]["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "restore 应 200: {res}");
    let (_, vars) = send_json(
        app,
        "GET",
        &format!("/api/variables?session_id={sid}"),
        json!({}),
    )
    .await;
    assert_eq!(vars["data"]["score"], json!(5), "restore 后变量树应复原");
}

async fn write_memory(app: &axum::Router, sid: &str, cid: &str, fact: &str) {
    let marker = format!("[[tool:memory_write {}]]", json!({"fact":fact}));
    send_tool_chat(app, sid, cid, &marker).await;
}
async fn facts(app: &axum::Router, cid: &str) -> Vec<String> {
    let (status, list) = send_json(
        app,
        "GET",
        &format!("/api/memory?character_id={cid}"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    list["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["content"].as_str().unwrap().to_owned())
        .collect()
}
fn database() -> rusqlite::Connection {
    rusqlite::Connection::open_with_flags(
        data_dir().join("kedai.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .unwrap()
}

#[tokio::test]
async fn denied_tool_does_not_write_memory_or_consume_the_next_request() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "单次确认").await;
    confirmed_chat(
        app,
        &sid,
        &cid,
        r#"[[tool:memory_write {"fact":"未确认的记忆"}]]"#,
        false,
    )
    .await;
    assert!(facts(app, &cid).await.is_empty());
    assert!(list_undo(app, &sid).await.is_empty());
    write_memory(app, &sid, &cid, "同会话重新确认").await;
    assert_eq!(facts(app, &cid).await, vec!["同会话重新确认"]);
    assert_eq!(list_undo(app, &sid).await.len(), 1);
}

#[tokio::test]
async fn undo_disabled_produces_no_snapshot() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "快照开关").await;
    assert_eq!(
        send_json(app, "PUT", "/api/settings", json!({"undo_enabled":false}))
            .await
            .0,
        StatusCode::OK
    );
    write_memory(app, &sid, &cid, "不自动撤销").await;
    assert_eq!(
        send_json(app, "PUT", "/api/settings", json!({"undo_enabled":true}))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(facts(app, &cid).await, vec!["不自动撤销"]);
    assert!(list_undo(app, &sid).await.is_empty());
}

async fn two_writes(app: &axum::Router, name: &str) -> (String, String, String, String) {
    let (cid, sid) = setup(app, name).await;
    write_memory(app, &sid, &cid, "初遇在傍晚").await;
    let first = list_undo(app, &sid).await;
    assert_eq!(first.len(), 1);
    write_memory(app, &sid, &cid, "决定翻过山岭").await;
    let both = list_undo(app, &sid).await;
    assert_eq!(both.len(), 2);
    assert_eq!(both[1]["id"], first[0]["id"]);
    assert_ne!(both[1]["id"], both[0]["id"]);
    assert_eq!(facts(app, &cid).await.len(), 2);
    (
        cid,
        sid,
        both[1]["id"].as_str().unwrap().to_owned(),
        both[0]["id"].as_str().unwrap().to_owned(),
    )
}

#[tokio::test]
async fn restore_older_snapshot_reverts_target_and_newer() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid, older, newer) = two_writes(app, "回到初遇前").await;
    let (status, res) = restore(app, &older).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res["restored_count"], 2);
    assert!(facts(app, &cid).await.is_empty());
    assert!(list_undo(app, &sid).await.is_empty());
    assert_eq!(restore(app, &older).await.0, StatusCode::NOT_FOUND);
    assert_eq!(restore(app, &newer).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn restore_same_millisecond_uses_seq_order() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid, older, newer) = two_writes(app, "同毫秒").await;
    assert_eq!(database().execute("UPDATE undo_snapshots SET created_at='2026-01-01T00:00:00.000Z' WHERE session_id=?1",[&sid]).unwrap(),2);
    assert_eq!(list_undo(app, &sid).await[0]["id"], newer);
    let (status, res) = restore(app, &older).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res["restored_count"], 2);
    assert!(facts(app, &cid).await.is_empty());
    assert!(list_undo(app, &sid).await.is_empty());
}

#[tokio::test]
async fn restore_precheck_rejects_truncated_snapshot() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid, older, _) = two_writes(app, "截断快照").await;
    let payload = json!({"kind":"worldbook_update","target_kind":"character_book","target_id":cid,"entry_id":1,"op":"restore_content","truncated":true,"old_content":null});
    assert_eq!(
        database()
            .execute(
                "UPDATE undo_snapshots SET tool_name='worldbook_update', payload=?1 WHERE id=?2",
                rusqlite::params![payload.to_string(), older]
            )
            .unwrap(),
        1
    );
    let (status, error) = restore(app, &older).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(error.to_string().contains("截断"));
    assert_eq!(facts(app, &cid).await.len(), 2);
    assert_eq!(list_undo(app, &sid).await.len(), 2);
}

#[tokio::test]
async fn restore_precheck_rejects_malformed_payload() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid, older, _) = two_writes(app, "损坏快照").await;
    assert_eq!(
        database()
            .execute(
                "UPDATE undo_snapshots SET payload='invalid' WHERE id=?1",
                [&older]
            )
            .unwrap(),
        1
    );
    let (status, error) = restore(app, &older).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(error.to_string().contains("预检"));
    assert_eq!(facts(app, &cid).await.len(), 2);
    assert_eq!(list_undo(app, &sid).await.len(), 2);
}

#[tokio::test]
async fn restore_midway_failure_keeps_snapshots_then_retry_succeeds() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid, older, _) = two_writes(app, "中途失败").await;
    database().execute_batch("CREATE TRIGGER interrupt_undo BEFORE DELETE ON memory_entries WHEN OLD.content='初遇在傍晚' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    let (status, error) = restore(app, &older).await;
    database()
        .execute_batch("DROP TRIGGER interrupt_undo;")
        .unwrap();
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(error.to_string().contains("1/2"));
    assert_eq!(facts(app, &cid).await, vec!["初遇在傍晚"]);
    assert_eq!(list_undo(app, &sid).await.len(), 2);
    let (status, res) = restore(app, &older).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res["restored_count"], 2);
    assert!(facts(app, &cid).await.is_empty());
    assert!(list_undo(app, &sid).await.is_empty());
}

#[tokio::test]
async fn restore_mixed_variables_and_memory() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "混合快照").await;
    assert_eq!(
        send_json(
            app,
            "PUT",
            "/api/variables",
            json!({"session_id":sid,"scope":"chat","data":{"hp":5}})
        )
        .await
        .0,
        StatusCode::OK
    );
    send_tool_chat(
        app,
        &sid,
        &cid,
        r#"[[tool:update_variables {"patches":[{"op":"replace","path":"/hp","value":16}]}]]"#,
    )
    .await;
    write_memory(app, &sid, &cid, "吃下药剂").await;
    assert_eq!(facts(app, &cid).await.len(), 1);
    let uri = format!("/api/variables?session_id={sid}");
    assert_eq!(
        send_json(app, "GET", &uri, json!({})).await.1["data"]["hp"],
        16
    );
    let snaps = list_undo(app, &sid).await;
    assert_eq!(snaps.len(), 2);
    let (status, res) = restore(app, snaps[1]["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res["restored_count"], 2);
    assert!(facts(app, &cid).await.is_empty());
    assert_eq!(
        send_json(app, "GET", &uri, json!({})).await.1["data"]["hp"],
        5
    );
    assert!(list_undo(app, &sid).await.is_empty());
}

#[tokio::test]
async fn restore_scoped_to_session_keeps_other_session_snapshots() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "同角色不同会话").await;
    let sid2 = create_session(app, &cid).await;
    write_memory(app, &sid, &cid, "月色").await;
    write_memory(app, &sid2, &cid, "星光").await;
    let primary = list_undo(app, &sid).await;
    let secondary = list_undo(app, &sid2).await;
    assert_eq!(primary.len(), 1);
    assert_eq!(secondary.len(), 1);
    assert_eq!(
        restore(app, primary[0]["id"].as_str().unwrap()).await.0,
        StatusCode::OK
    );
    assert_eq!(facts(app, &cid).await, vec!["星光"]);
    assert_eq!(list_undo(app, &sid2).await, secondary);
    assert!(list_undo(app, &sid).await.is_empty());
}

/// ⑥ 非写工具(calculator,Safe 无需授权)不产生快照
#[tokio::test]
async fn readonly_tool_produces_no_snapshot() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "undo 只读").await;

    send_tool_chat(
        app,
        &sid,
        &cid,
        r#"[[tool:calculator {"expression":"1+2"}]]"#,
    )
    .await;
    let snaps = list_undo(app, &sid).await;
    assert!(snaps.is_empty(), "calculator 不应产生快照: {snaps:?}");
}

/// ⑦ 快照绑定工具调用身份(批 D-1):同一 id 三处一致——快照行(列表)、
/// 工具结果 SSE 事件的可选元数据、tool_calls 落库(历史重载精确匹配的地基)。
#[tokio::test]
async fn snapshot_binds_to_tool_call_event_and_trace() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "undo 绑定").await;

    let sse = send_tool_chat(
        app,
        &sid,
        &cid,
        r#"[[tool:memory_write {"fact":"绑定记忆"}]]"#,
    )
    .await;

    let snaps = list_undo(app, &sid).await;
    assert_eq!(snaps.len(), 1, "应产生 1 条快照: {snaps:?}");
    let snap_id = snaps[0]["id"].as_str().unwrap().to_string();
    // 列表带调用身份(call_id):mock 的工具调用 id 形如 mock-call-0
    assert!(
        snaps[0]["call_id"]
            .as_str()
            .map(|s| !s.is_empty())
            .unwrap_or(false),
        "快照列表应带 call_id 身份: {snaps:?}"
    );
    // codex 复审二轮:改为解析**同一个 tool_result 事件**再做两侧断言——
    // 分离的 String::contains 无法排除「两个字段落在不同事件」的假绿。
    let result_ev = sse
        .split('\n')
        .filter_map(|line| line.trim().strip_prefix("data: "))
        .filter_map(|json| serde_json::from_str::<Value>(json).ok())
        .find(|ev| ev["type"] == json!("tool_result") && ev["snapshot_id"] == json!(snap_id))
        .expect("应存在携带绑定快照 id 的 tool_result 事件");
    let snap_call_id = snaps[0]["call_id"].as_str().unwrap_or_default();
    assert!(!snap_call_id.is_empty(), "快照行应带 call_id: {snaps:?}");
    assert_eq!(
        result_ev["call_id"],
        json!(snap_call_id),
        "同一事件内 snapshot_id 与 call_id 必须同源(与快照行一致)"
    );
    // 历史重载:tool_calls 落库同一 id
    let (status, trace) = send_json(
        app,
        "GET",
        &format!("/api/chat/sessions/{sid}/agent/trace"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "trace 应 200: {trace}");
    let calls = trace["trace"]["tool_calls"].as_array().unwrap();
    let write_call = calls
        .iter()
        .rev()
        .find(|c| c["name"] == json!("memory_write"))
        .expect("trace 应含 memory_write 工具调用");
    assert_eq!(
        write_call["snapshot_id"],
        json!(snap_id),
        "tool_calls 落库应绑定同一快照 id: {write_call:?}"
    );

    // 收尾:回退该次写入,避免污染共享 app 的后续用例状态
    let (status, res) = restore(app, &snap_id).await;
    assert_eq!(status, StatusCode::OK, "回退清理应 200: {res}");
}

#[tokio::test]
async fn memory_write_restore_removes_inserted_entry() {
    let _guard = test_lock().await;
    let app = test_app();
    let (cid, sid) = setup(app, "undo 记忆").await;

    send_tool_chat(
        app,
        &sid,
        &cid,
        r#"[[tool:memory_write {"fact":"用户喜欢薄荷茶"}]]"#,
    )
    .await;

    let (status, list) = send_json(
        app,
        "GET",
        &format!("/api/memory?character_id={cid}"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "记忆列表应 200: {list}");
    let memories = list["memories"].as_array().unwrap();
    assert_eq!(memories.len(), 1, "memory_write 应落一条记忆: {list}");
    assert_eq!(memories[0]["content"], json!("用户喜欢薄荷茶"));

    let snaps = list_undo(app, &sid).await;
    let snap = snaps
        .iter()
        .find(|s| s["tool_name"] == json!("memory_write"))
        .expect("应产生 memory_write 快照");
    let (status, res) = restore(app, snap["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "记忆回退应成功: {res}");

    let (_, list) = send_json(
        app,
        "GET",
        &format!("/api/memory?character_id={cid}"),
        json!({}),
    )
    .await;
    assert!(
        list["memories"].as_array().unwrap().is_empty(),
        "回退后记忆行应删除: {list}"
    );
    assert!(list_undo(app, &sid).await.is_empty(), "成功后快照应清空");
}
