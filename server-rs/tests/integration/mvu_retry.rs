//! 仅使用进程隔离的 mock 连接器，核对变量预览不会改写历史或会话变量。
use crate::common::{send_json, test_app_mock, test_lock};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

#[tokio::test]
async fn retry_preview_is_read_only_and_rejects_stale_messages() {
    let _guard = test_lock().await;
    let app = test_app_mock();
    let content = r#"测试 [[mvu_tool:update_variables|{"patches":[{"op":"delta","path":"/hp","value":-2}]}]]"#;
    let card = json!({
        "spec":"chara_card_v2","spec_version":"2.0",
        "data":{"name":"变量重试测试","description":"测试","first_mes":content}
    });
    let upload = Request::post("/api/characters/upload")
        .header("content-type", "multipart/form-data; boundary=B")
        .body(Body::from(format!(
            "--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.json\"\r\nContent-Type: application/json\r\n\r\n{card}\r\n--B--\r\n"
        )))
        .unwrap();
    let resp = app.clone().oneshot(upload).await.unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let cid = serde_json::from_slice::<Value>(&bytes).unwrap()["id"].clone();
    assert!(cid.is_string());
    let (st, session) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({"character_id":cid}),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let sid = session["id"].as_str().unwrap();
    let history = format!("/api/chat/history?session_id={sid}");
    let variables = format!("/api/variables?scope=chat&session_id={sid}");
    let path = format!("/api/chat/sessions/{sid}/mvu/retry-preview");
    let (_, prior) = send_json(app, "GET", &history, json!({})).await;
    let (_, before) = send_json(app, "GET", &variables, json!({})).await;
    let msg = &prior["messages"][0];
    assert_eq!(msg["content"], content);
    let body = json!({"message_id":msg["id"], "character_id":cid, "swipe_id":0, "content":content, "base":{"hp":[8,"生命"]}});
    for (field, value, expected) in [
        ("message_id", json!(9000001), StatusCode::CONFLICT),
        ("content", json!("已编辑"), StatusCode::CONFLICT),
        ("character_id", json!("other"), StatusCode::CONFLICT),
        ("swipe_id", json!(1), StatusCode::CONFLICT),
        (
            "model",
            json!("unconfigured"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        ("base", json!({}), StatusCode::BAD_REQUEST),
    ] {
        let mut stale = body.clone();
        stale[field] = value;
        assert_eq!(
            send_json(app, "POST", &path, stale).await.0,
            expected,
            "{field}"
        );
    }

    let (st, result) = send_json(app, "POST", &path, body).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(result["ok"], true);
    assert_eq!(result["stat_data"]["hp"], json!([6.0, "生命"]));
    let (_, after) = send_json(app, "GET", &history, json!({})).await;
    assert_eq!(after["messages"], prior["messages"]);
    let (_, now) = send_json(app, "GET", &variables, json!({})).await;
    assert_eq!(now["data"], before["data"]);
}
