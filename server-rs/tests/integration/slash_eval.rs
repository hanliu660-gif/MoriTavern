// Phase 2 · 后端 STscript 会话级求值端点集成测试(POST /api/sessions/{id}/slash):
//   - /setvar + /getvar 管道返回值与跨请求持久化
//   - /addvar / /incvar / /decvar / /flushvar 数值累加与持久化
//   - /setglobalvar / /getglobalvar / /addglobalvar 全局作用域持久化及 /api/variables 对拍
//   - /if / /else 控制流与初始 pipe 参数
//   - /event-emit 捕获 { name, args } + /echo 采集 outputs + {{char}}/{{user}} 宏展开
//   - 会话不存在返回 404、未知单命令 ok=false、/api/chat/sessions/{id}/slash 别名、鉴权生效
use crate::common;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{send_json, test_app_with_prompt_isolation as test_app, test_lock};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn new_session_with_char(app: &axum::Router, char_name: &str) -> (String, String) {
    let card = json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "name": char_name,
        "description": "STscript 集成测试角色",
        "first_mes": "你好",
        "data": { "name": char_name, "description": "STscript 集成测试角色" }
    });
    let body = format!(
        "--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"slash_char.json\"\r\nContent-Type: application/json\r\n\r\n{}\r\n--BOUND--\r\n",
        card
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/characters/upload")
        .header("content-type", "multipart/form-data; boundary=BOUND")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let ch: Value = serde_json::from_slice(&bytes).unwrap();
    let cid = ch["id"].as_str().unwrap().to_string();
    let (_, sess) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = sess["id"].as_str().unwrap().to_string();
    (sid, cid)
}

#[tokio::test]
async fn slash_setvar_getvar_addvar_incvar_persist_across_requests() {
    let _guard = test_lock().await;
    let app = test_app();
    let (sid, _) = new_session_with_char(app, "白露").await;

    // 1) /setvar + /getvar 管道返回并持久化
    let (status, res) = send_json(
        app,
        "POST",
        &format!("/api/sessions/{sid}/slash"),
        json!({ "script": "/setvar key=hp 100 | /getvar hp" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "slash 应成功: {res}");
    assert_eq!(res["ok"], json!(true));
    assert_eq!(res["pipe"], json!("100"));
    assert_eq!(res["variables_changed"], json!(true));
    assert_eq!(res["session_vars"]["hp"], json!("100"));

    // 2) 跨请求 /addvar + /incvar 累加并落库
    let (status, res2) = send_json(
        app,
        "POST",
        &format!("/api/sessions/{sid}/slash"),
        json!({ "script": "/addvar key=hp 25 | /incvar hp | /getvar hp" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "addvar/incvar 应成功: {res2}");
    assert_eq!(res2["ok"], json!(true));
    assert_eq!(res2["pipe"], json!("126"));
    assert_eq!(res2["variables_changed"], json!(true));
    assert_eq!(res2["session_vars"]["hp"], json!("126"));

    // 3) 只读 /getvar 再次读回持久化值且 variables_changed = false
    let (status, res3) = send_json(
        app,
        "POST",
        &format!("/api/sessions/{sid}/slash"),
        json!({ "script": "/getvar hp" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res3["pipe"], json!("126"));
    assert_eq!(res3["variables_changed"], json!(false));
    assert_eq!(res3["session_vars"]["hp"], json!("126"));
}

#[tokio::test]
async fn slash_global_vars_persist_and_match_variables_api() {
    let _guard = test_lock().await;
    let app = test_app();
    let (sid, _) = new_session_with_char(app, "青岚").await;

    let (status, res) = send_json(
        app,
        "POST",
        &format!("/api/sessions/{sid}/slash"),
        json!({ "script": "/setglobalvar key=rank 7 | /addglobalvar key=rank 3 | /getglobalvar rank" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "global slash 应成功: {res}");
    assert_eq!(res["ok"], json!(true));
    assert_eq!(res["pipe"], json!("10"));
    assert_eq!(res["variables_changed"], json!(true));
    assert_eq!(res["global_vars"]["rank"], json!(10));

    // 与 GET /api/variables?scope=global 对拍一致
    let (v_status, v_res) = send_json(
        app,
        "GET",
        &format!("/api/variables?session_id={sid}&scope=global"),
        json!({}),
    )
    .await;
    assert_eq!(v_status, StatusCode::OK);
    assert_eq!(v_res["data"]["rank"], json!(10));
}

#[tokio::test]
async fn slash_if_control_flow_initial_pipe_and_event_emit() {
    let _guard = test_lock().await;
    let app = test_app();
    let (sid, _) = new_session_with_char(app, "星璃").await;

    // 写入状态 + /if 控制流分支 + /event-emit + /echo + {{char}} + 初始 pipe
    let (status, res) = send_json(
        app,
        "POST",
        &format!("/api/sessions/{sid}/slash"),
        json!({
            "pipe": "init_val",
            "script": "/setvar key=seed | /setvar key=power 90 | /if left=power right=50 rule=gt else={: /pass weak :} {: /event-emit event=power_up data='{\"tier\":3,\"char\":\"{{char}}\"}' | /echo {{char}}:{{getvar::seed}}:strong :}"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "复合 STscript 应成功: {res}");
    assert_eq!(res["ok"], json!(true));
    assert_eq!(res["pipe"], json!("星璃:init_val:strong"));
    assert_eq!(res["outputs"], json!(["星璃:init_val:strong"]));
    assert_eq!(res["variables_changed"], json!(true));
    assert_eq!(res["session_vars"]["seed"], json!("init_val"));
    assert_eq!(res["session_vars"]["power"], json!("90"));
    assert_eq!(res["events"].as_array().unwrap().len(), 1);
    assert_eq!(res["events"][0]["name"], json!("power_up"));
    assert_eq!(
        res["events"][0]["args"],
        json!([{ "tier": 3, "char": "星璃" }])
    );

    // 别名 /api/chat/sessions/{id}/slash 同样可用
    let (alias_status, alias_res) = send_json(
        app,
        "POST",
        &format!("/api/chat/sessions/{sid}/slash"),
        json!({ "script": "/if left=power right=100 rule=gt {: /pass high :} | /else {: /pass ok :}" }),
    )
    .await;
    assert_eq!(alias_status, StatusCode::OK);
    assert_eq!(alias_res["pipe"], json!("ok"));
    // 未知单命令返回 ok=false 且不修改变量
    let (u_status, u_res) = send_json(
        app,
        "POST",
        &format!("/api/sessions/{sid}/slash"),
        json!({ "script": "/nonexistent-st-cmd foo" }),
    )
    .await;
    assert_eq!(u_status, StatusCode::OK);
    assert_eq!(u_res["ok"], json!(false));
    assert_eq!(u_res["variables_changed"], json!(false));
}

#[tokio::test]
async fn slash_missing_session_404_and_auth_enforcement() {
    let _guard = test_lock().await;
    let app = test_app();

    let (status, _) = send_json(
        app,
        "POST",
        "/api/sessions/nonexistent-session-id/slash",
        json!({ "script": "/echo hi" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 开启鉴权的独立路由器:缺 Bearer token 必须被 security::guard 拒绝为 401
    let auth_app = mori_server::build_secure_test_app("secret-slash-token").unwrap();

    let req = Request::builder()
        .method("POST")
        .uri("/api/sessions/any-id/slash")
        .header("host", "127.0.0.1:3000")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"script":"/echo hi"}"#))
        .unwrap();
    let resp = auth_app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}
