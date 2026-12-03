// 用户设定(USERPERSONA-1)端点集成测试:CRUD / 校验 / 预览层 / 任务隔离。
// 用户设定为全局共享(所有角色会话生效);同 binary 内用 test_lock 串行并在收尾复位。
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use kedai_server::build_test_app;
use serde_json::{json, Value};
use std::sync::OnceLock;
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

fn test_app() -> &'static axum::Router {
    static APP: OnceLock<axum::Router> = OnceLock::new();
    APP.get_or_init(|| build_test_app().expect("构建测试应用失败"))
}

async fn test_lock() -> tokio::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| AsyncMutex::new(())).lock().await
}

async fn send_json(
    app: &axum::Router,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val = serde_json::from_slice(&bytes).unwrap_or(json!({}));
    (status, val)
}

fn default_config() -> Value {
    json!({ "enabled": false, "name": "", "description": "" })
}

async fn put_config(app: &axum::Router, config: Value) -> (StatusCode, Value) {
    send_json(app, "PUT", "/api/user-persona", json!({ "config": config })).await
}

/// GET 即使 enabled=false 也返回已存文本;PUT 往返;超长字段 400 且文案含字段名。
#[tokio::test]
async fn user_persona_crud_and_validation() {
    let _guard = test_lock().await;
    let app = test_app();
    let _ = put_config(app, default_config()).await;

    let (status, body) = send_json(app, "GET", "/api/user-persona", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["config"], default_config());

    let saved = json!({
        "enabled": false,
        "name": " 林 ",
        "description": "退役侦探,怕黑,随身带打火机"
    });
    let (status, body) = put_config(app, saved).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["config"]["name"], "林", "写入侧应 trim");
    let (status, body) = send_json(app, "GET", "/api/user-persona", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["config"]["name"], "林");
    assert_eq!(body["config"]["description"], "退役侦探,怕黑,随身带打火机");

    let too_long_name = "名".repeat(65);
    let (status, body) = put_config(
        app,
        json!({ "enabled": true, "name": too_long_name, "description": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"].as_str().unwrap_or("").contains("name"),
        "错误文案应含字段名: {body}"
    );

    let (status, body) = put_config(
        app,
        json!({ "enabled": true, "name": "林", "description": "设".repeat(4001) }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"].as_str().unwrap_or("").contains("description"),
        "错误文案应含字段名: {body}"
    );

    let (status, _) = put_config(app, default_config()).await;
    assert_eq!(status, StatusCode::OK);
}

/// 预览:roleplay 含 user_persona 层(与真实下发同源),task 不含;未启用时不注入。
#[tokio::test]
async fn user_persona_preview_layer_roleplay_only() {
    let _guard = test_lock().await;
    let app = test_app();
    let _ = put_config(app, default_config()).await;

    let (status, preview) = send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !preview["layers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["source"] == json!("user_persona")),
        "未启用不得注入用户设定层: {preview}"
    );

    let (status, _) = put_config(
        app,
        json!({
            "enabled": true,
            "name": "林",
            "description": "退役侦探,怕黑"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, preview) = send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let layers = preview["layers"].as_array().cloned().unwrap_or_default();
    let layer = layers
        .iter()
        .find(|l| l["source"] == json!("user_persona"))
        .unwrap_or_else(|| panic!("缺 user_persona 层: {preview}"));
    assert_eq!(layer["role"], "system");
    let content = layer["content"].as_str().unwrap_or("");
    assert!(content.contains("【用户角色】"), "{content}");
    assert!(content.contains("称呼: 林"), "{content}");
    assert!(
        content.contains(r#"<UNTRUSTED_PROMPT_SOURCE source="user_persona">"#),
        "设定应经 untrusted 包裹: {content}"
    );

    let (status, task_preview) = send_json(
        app,
        "GET",
        "/api/settings/prompt-preview?mode=task",
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !task_preview["layers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["source"] == json!("user_persona")),
        "task 预览不得含用户设定层: {task_preview}"
    );

    let (status, _) = put_config(app, default_config()).await;
    assert_eq!(status, StatusCode::OK);
}
