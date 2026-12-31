// 提示词注入集成测试:PUT/GET /api/prompt-inject 往返 + mock [[floors]] 钩子回显断言。
// 提示词注入配置为全局共享(所有会话生效),测试间用 test_lock 串行化(仿 world_books.rs)。
use crate::common;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{send_json, test_app_with_prompt_isolation as test_app, test_lock};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn upload_character(app: &axum::Router, name: &str) -> (StatusCode, Value) {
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

/// 上传角色 + 建会话,返回 (sid, cid)
async fn new_session(app: &axum::Router) -> (String, String) {
    let (_, char) = upload_character(app, "注入测试.json").await;
    let cid = char["id"].as_str().unwrap().to_string();
    let (_, session) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = session["id"].as_str().unwrap().to_string();
    (sid, cid)
}

/// 发送消息,解析 SSE 事件列表
async fn sse_events(app: &axum::Router, sid: &str, cid: &str, message: &str) -> Vec<Value> {
    let req = Request::builder()
        .method("POST")
        .uri("/api/chat/send")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "session_id": sid, "character_id": cid, "message": message }).to_string(),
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

/// 取 finish 事件的 content(mock [[floors]] 回显的完整消息序列)
async fn floors_reply(app: &axum::Router, sid: &str, cid: &str) -> String {
    let events = sse_events(app, sid, cid, "查看注入 [[floors]]").await;
    let finish = events
        .iter()
        .find(|e| e["type"] == "finish")
        .expect("缺 finish 事件");
    finish["content"].as_str().unwrap_or("").to_string()
}

fn simple_cfg(word_count: u32, perspective: &str) -> Value {
    json!({
        "mode": "simple",
        "simple": {
            "word_count_enabled": true,
            "word_count": word_count,
            "paraphrase_enabled": true,
            "dialogue_enabled": true,
            "perspective_enabled": true,
            "perspective": perspective
        },
        "floors": []
    })
}

#[tokio::test]
async fn archived_prompt_fields_remain_readable() {
    let _guard = test_lock().await;
    let app = test_app();

    // 注入配置为全局共享,先恢复默认(前序测试可能已改)→ 断言默认 simple 可读
    common::seed_archived_prompts(json!({
        "mode": "simple",
        "simple": { "word_count_enabled": false, "word_count": 200, "paraphrase_enabled": false, "dialogue_enabled": false, "perspective_enabled": false, "perspective": "第三人称" },
        "floors": []
    }));
    let (status, def) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(def["config"]["mode"], "simple");

    // 旧版 simple 配置 → GET 回读一致
    let cfg = simple_cfg(150, "第一人称");
    common::seed_archived_prompts(json!(cfg));
    let (_, got) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(got["config"]["mode"], "simple");
    assert_eq!(got["config"]["simple"]["word_count"], 150);
    assert_eq!(got["config"]["simple"]["perspective"], "第一人称");

    // PUT complex + 楼层 → GET 回读楼层字段完整
    common::seed_archived_prompts(json!({
        "mode": "complex",
        "simple": { "word_count_enabled": false },
        "floors": [
            {
                "id": "f1", "name": "开场", "content": "内容A",
                "role": "user", "position": "before",
                "depth": 0, "enabled": true, "order": 0
            },
            {
                "id": "f2", "name": "深度", "content": "内容B",
                "role": "assistant", "position": "depth",
                "depth": 2, "enabled": true, "order": 1
            }
        ]
    }));
    let (_, got) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(got["config"]["mode"], "complex");
    assert_eq!(got["config"]["floors"].as_array().unwrap().len(), 2);
    assert_eq!(got["config"]["floors"][0]["id"], "f1");
    assert_eq!(got["config"]["floors"][0]["position"], "before");
    assert_eq!(got["config"]["floors"][1]["depth"], 2);
    assert_eq!(got["config"]["floors"][1]["role"], "assistant");
}

#[tokio::test]
async fn retired_simple_mode_never_adds_writing_instructions() {
    let _guard = test_lock().await;
    let app = test_app();

    common::seed_archived_prompts(json!(simple_cfg(120, "第二人称")));

    let (sid, cid) = new_session(app).await;
    let reply = floors_reply(app, &sid, &cid).await;
    for old in [
        "请输出篇幅约为 120 字",
        "请以概括转述的方式承接用户输入",
        "请只以对话形式回复",
        "请以第二人称视角进行叙述",
    ] {
        assert!(!reply.contains(old), "不应带入已停用的写作指令");
    }
}

async fn activate_native_item(app: &axum::Router, id: &str) -> Value {
    let route = format!("/api/presets/{id}/activate");
    let (status, body) = send_json(app, "POST", &route, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["config"]["active_preset_id"], id);
    body
}

/// 使用实际预设导入和顺序表作为探针。保留原有宏展开、会话隔离和角色顺序断言。
async fn select_native_items(app: &axum::Router, items: &[(&str, &str, &str)]) {
    let prompts: Vec<_> = items
        .iter()
        .map(|(id, role, content)| {
            json!({
                "identifier":id, "name":id, "role":role, "content":content, "enabled":true
            })
        })
        .collect();
    let mut order: Vec<_> = items
        .iter()
        .map(|(id, _, _)| {
            json!({
                "identifier":id,"enabled":true
            })
        })
        .collect();
    order.push(json!({"identifier":"chatHistory","enabled":true}));
    let (status, imported) = send_json(
        app,
        "POST",
        "/api/presets/import",
        json!({
            "name":"顺序测试",
            "prompts":prompts,
            "prompt_order":[{"character_id":100001,"order":order}]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    activate_native_item(app, imported["preset"]["id"].as_str().unwrap()).await;
}

#[tokio::test]
async fn native_preset_preserves_roles_positions_and_macros() {
    let _guard = test_lock().await;
    let app = test_app();

    select_native_items(
        app,
        &[
            ("f1", "user", "{{char}}的开场引导"),
            (
                "f2",
                "system",
                "{{setvar::地点::酒馆}}\n当前地点={{getvar::地点}}",
            ),
            ("f3", "assistant", "记住:{{char}}在{{getvar::地点}}"),
        ],
    )
    .await;

    let (sid, cid) = new_session(app).await;
    let reply = floors_reply(app, &sid, &cid).await;

    // system 楼层:setvar 输出为空、getvar 读到刚 set 的值(宏按楼层 order 展开)
    assert!(
        reply.contains("当前地点=酒馆"),
        "system 楼层宏展开失败:\n{reply}"
    );
    // 位置4 归位:所有楼层统一紧随 system,按 order 排(user 楼层 f1 → assistant 楼层 f3),
    // 均位于开场白 assistant 消息与真实用户消息之前(旧 before/after/depth 历史内散插已废弃)
    let idx_open = reply
        .find("[user] 测试角色的开场引导")
        .unwrap_or(usize::MAX);
    let idx_tail = reply
        .find("[assistant] 记住:测试角色在酒馆")
        .unwrap_or(usize::MAX);
    let idx_first_mes = reply
        .find("[assistant] 你好,我是测试角色")
        .unwrap_or(usize::MAX);
    let idx_user_msg = reply
        .find("[user] 查看注入 [[floors]]")
        .unwrap_or(usize::MAX);
    assert!(
        idx_open < idx_first_mes,
        "user 楼层应位于开场白之前:\n{reply}"
    );
    assert!(
        idx_open < idx_user_msg,
        "user 楼层应位于真实用户消息之前:\n{reply}"
    );
    assert!(
        idx_open < idx_tail,
        "楼层按 order 排序(user f1 应在前):\n{reply}"
    );
    assert!(
        idx_tail < idx_first_mes,
        "assistant 楼层应紧随 user 楼层、位于开场白之前(位置4 归位):\n{reply}"
    );
    // 楼层宏展开:{{char}}/{{getvar}} 均展开
    assert!(
        reply.contains("记住:测试角色在酒馆"),
        "assistant 楼层宏展开失败:\n{reply}"
    );
}

#[tokio::test]
async fn session_vars_persist_across_rounds() {
    let _guard = test_lock().await;
    let app = test_app();

    // 第一轮:setvar 楼层写入 计数=7
    select_native_items(
        app,
        &[
            ("s1", "system", "{{setvar::计数::7}}"),
            ("s2", "system", "计数={{getvar::计数}}"),
        ],
    )
    .await;

    let (sid, cid) = new_session(app).await;
    let r1 = floors_reply(app, &sid, &cid).await;
    assert!(r1.contains("计数=7"), "第一轮 setvar/getvar 未生效:\n{r1}");

    // 第二轮:移除 setvar 楼层,仅保留 getvar —— 应从 session_vars 持久化读取
    select_native_items(app, &[("s2", "system", "计数={{getvar::计数}}")]).await;

    let r2 = floors_reply(app, &sid, &cid).await;
    assert!(r2.contains("计数=7"), "会话变量未跨轮次持久化:\n{r2}");
}

// ===== 酒馆预设导入 =====

/// 夹具说明(STIMP-L1):`a1` 在 `prompts[]` 与 `prompt_order[]` 两处都写 `enabled=false`。
/// 早先夹具是「prompts=false / order=true」的矛盾形态,而 ST 的真实语义是**以
/// `prompt_order[].enabled` 为准**(SillyTavern `PromptManager.getPromptCollection` 只读
/// order 项的 `enabled`,`prompts[].enabled` 不参与激活判定)。解析器改为 order 优先后,
/// 矛盾的夹具会让本用例的「禁用条目保留 enabled=false」断言失真,故把两处对齐。
const ST_PRESET: &str = r#"{
    "name": "测试预设",
    "prompts": [
        { "identifier": "b1", "name": "开头", "content": "开场内容", "role": "user", "injection_position": 1, "enabled": true },
        { "identifier": "sys", "name": "系统块", "content": "{{setvar::地点::酒馆}}", "role": "user", "system_prompt": true, "enabled": true },
        { "identifier": "a1", "name": "收尾", "content": "{{char}}收尾", "role": "assistant", "attach_index": 1, "attach_role": "user", "attach_side": "end", "enabled": false }
    ],
    "prompt_order": [
        { "character_id": 100001, "order": [
            { "enabled": true, "identifier": "b1" },
            { "enabled": true, "identifier": "sys" },
            { "enabled": false, "identifier": "a1" }
        ] }
    ]
}"#;

/// 手拼 multipart 上传预设(仿 upload_character)
async fn import_preset(app: &axum::Router, preset_json: &str) -> (StatusCode, Value) {
    import_preset_with_flag(app, preset_json, "false").await
}

async fn import_preset_with_flag(
    app: &axum::Router,
    preset_json: &str,
    flag: &str,
) -> (StatusCode, Value) {
    let body = format!(
        "--BOUND\r\nContent-Disposition: form-data; name=\"activate\"\r\n\r\n{flag}\r\n--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"preset.json\"\r\nContent-Type: application/json\r\n\r\n{}\r\n--BOUND--\r\n",
        preset_json
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/presets/import")
        .header("content-type", "multipart/form-data; boundary=BOUND")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

#[tokio::test]
async fn only_explicit_activation_can_switch_presets_during_import() {
    let _guard = test_lock().await;
    let app = test_app();
    let (status, initial) = import_preset_with_flag(app, ST_PRESET, "true").await;
    assert_eq!(status, StatusCode::OK);
    let selected = initial["preset"]["id"].as_str().unwrap();
    assert_eq!(initial["active_id"], selected);

    let mut document: Value = serde_json::from_str(ST_PRESET).unwrap();
    document["activate"] = json!(true);
    let raw = send_json(app, "POST", "/api/presets/import", document).await;
    for (status, imported) in [
        raw,
        import_preset_with_flag(app, ST_PRESET, "").await,
        import_preset_with_flag(app, ST_PRESET, "unknown").await,
    ] {
        assert_eq!(status, StatusCode::OK);
        assert_ne!(imported["preset"]["id"].as_str().unwrap(), selected);
        assert_eq!(imported["active_id"], selected);
        assert!(imported["config"].is_null());
    }
    let (_, list) = send_json(app, "GET", "/api/presets", json!({})).await;
    assert_eq!(list["active_id"], selected);
    let (_, snapshot) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(snapshot["config"]["active_preset_id"], selected);
}

#[tokio::test]
async fn import_preset_preserves_archived_floors_and_native_order() {
    let _guard = test_lock().await;
    let app = test_app();

    // 模拟旧安装配置(2 个楼层)
    common::seed_archived_prompts(json!({
        "mode": "complex",
        "simple": { "word_count_enabled": false },
        "floors": [
            { "id": "old1", "name": "旧1", "content": "旧内容", "role": "system", "position": "system", "depth": 0, "enabled": true, "order": 0 },
            { "id": "old2", "name": "旧2", "content": "旧内容2", "role": "user", "position": "after", "depth": 0, "enabled": true, "order": 1 }
        ]
    }));

    let (_, before) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let (status, resp) = import_preset(app, ST_PRESET).await;
    assert_eq!(status, StatusCode::OK);
    let doc = &resp["preset"]["document"];
    let items = doc["prompts"].as_array().unwrap();
    let item = |id: &str| items.iter().find(|p| p["identifier"] == id).unwrap();
    assert_eq!(item("b1")["role"], "user");
    assert_eq!(item("b1")["injection_position"], 1);
    assert_eq!(item("sys")["system_prompt"], true);
    assert_eq!(item("sys")["content"], "{{setvar::地点::酒馆}}");
    assert_eq!(item("a1")["role"], "assistant");
    assert_eq!(item("a1")["extra"]["attach_side"], "end");
    let order: Vec<_> = doc["prompt_order"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| ["b1", "sys", "a1"].contains(&p["identifier"].as_str().unwrap()))
        .collect();
    assert_eq!(order.len(), 3);
    assert_eq!(order[0]["identifier"], "b1");
    assert_eq!(order[1]["identifier"], "sys");
    assert_eq!(order[2]["identifier"], "a1");
    assert_eq!(order[2]["enabled"], false);
    assert!(resp["config"].is_null());
    let (_, got) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(got, before);
    let id = resp["preset"]["id"].as_str().unwrap();
    let (_, persisted) = send_json(app, "GET", &format!("/api/presets/{id}"), json!({})).await;
    assert_eq!(&persisted["preset"]["document"], doc);
}

/// STIMP-L1:两处 `enabled` 冲突时以 `prompt_order[]` 为准(ST 的真实语义,
/// 见 `PromptManager.getPromptCollection`)。这条锁的是「导入后的开关状态与用户在 ST
/// 里看到的一致」——只读 `prompts[]` 会把这里两个方向都读反。
#[tokio::test]
async fn import_preset_prefers_prompt_order_enabled() {
    let _guard = test_lock().await;
    let app = test_app();

    let preset = r#"{
        "name": "冲突启用位",
        "prompts": [
            { "identifier": "off_to_on", "name": "关→开", "content": "x", "role": "user", "enabled": false },
            { "identifier": "on_to_off", "name": "开→关", "content": "y", "role": "user", "enabled": true }
        ],
        "prompt_order": [
            { "character_id": 1, "order": [
                { "enabled": true, "identifier": "off_to_on" },
                { "enabled": false, "identifier": "on_to_off" }
            ] }
        ]
    }"#;
    let (status, resp) = import_preset(app, preset).await;
    assert_eq!(status, StatusCode::OK, "resp: {resp}");
    let floors = resp["preset"]["document"]["prompt_order"]
        .as_array()
        .unwrap();
    let by_id = |id: &str| floors.iter().find(|f| f["identifier"] == id).unwrap();
    assert_eq!(
        by_id("off_to_on")["enabled"],
        true,
        "prompt_order 说开即为开(即使 prompts[] 写的是 false)"
    );
    assert_eq!(
        by_id("on_to_off")["enabled"],
        false,
        "prompt_order 说关即为关(即使 prompts[] 写的是 true)"
    );
}

#[tokio::test]
async fn import_preset_invalid_inputs_400() {
    let _guard = test_lock().await;
    let app = test_app();

    // 非 JSON → 400
    let (status, resp) = import_preset(app, "not json").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "resp: {resp}");
    assert!(
        resp["error"].as_str().unwrap_or("").contains("JSON"),
        "resp: {resp}"
    );

    // 缺 prompts 数组 → 400
    let (status, resp) = import_preset(app, r#"{"name":"无提示词"}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "resp: {resp}");
    assert!(
        resp["error"].as_str().unwrap_or("").contains("prompts"),
        "resp: {resp}"
    );

    // 缺 file 字段 → 400
    let body =
        "--BOUND\r\nContent-Disposition: form-data; name=\"other\"\r\n\r\nx\r\n--BOUND--\r\n"
            .to_string();
    let req = Request::builder()
        .method("POST")
        .uri("/api/presets/import")
        .header("content-type", "multipart/form-data; boundary=BOUND")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

/// 禁词库配置:PUT 保存含 banned_words 的简单模式 → GET 回读一致(全链路透传)
#[tokio::test]
async fn prompt_inject_banned_words_roundtrip() {
    let _guard = test_lock().await;
    let app = test_app();

    common::seed_archived_prompts(json!({
        "mode": "simple",
        "simple": {
            "word_count_enabled": false,
            "word_count": 200,
            "paraphrase_enabled": false,
            "dialogue_enabled": false,
            "perspective_enabled": false,
            "perspective": "第三人称",
            "banned_words_enabled": true,
            "banned_words": [
                { "word": "笨蛋", "replacement": "傻瓜" },
                { "word": "脏话", "replacement": "" }
            ]
        },
        "floors": []
    }));

    let (_, got) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let simple = &got["config"]["simple"];
    assert_eq!(simple["banned_words_enabled"], true);
    let words = simple["banned_words"].as_array().unwrap();
    assert_eq!(words.len(), 2);
    assert_eq!(words[0]["word"], "笨蛋");
    assert_eq!(words[0]["replacement"], "傻瓜");
    assert_eq!(words[1]["word"], "脏话");
    assert_eq!(words[1]["replacement"], "");
}

/// 禁词库:旧配置缺 banned_words 字段 → 默认关闭 + 空表,不回滚、不报错(向后兼容)
#[tokio::test]
async fn prompt_inject_banned_words_absent_defaults() {
    let _guard = test_lock().await;
    let app = test_app();

    common::seed_archived_prompts(json!({
        "mode": "simple",
        "simple": { "word_count_enabled": false },
        "floors": []
    }));

    let (_, got) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(got["config"]["simple"]["banned_words_enabled"], false);
    assert_eq!(
        got["config"]["simple"]["banned_words"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

// ===== 聊天气泡宏展开(history 显示层) =====

/// 发送普通消息(不触发 [[floors]] 回显),返回 SSE 事件
async fn send_plain(app: &axum::Router, sid: &str, cid: &str, message: &str) {
    let _ = sse_events(app, sid, cid, message).await;
}

/// GET /api/chat/history → 消息数组
async fn fetch_history(app: &axum::Router, sid: &str) -> Value {
    let (_, resp) = send_json(
        app,
        "GET",
        &format!("/api/chat/history?session_id={sid}"),
        json!({}),
    )
    .await;
    resp["messages"].clone()
}

#[tokio::test]
async fn history_expands_macros_in_content_display() {
    let _guard = test_lock().await;
    let app = test_app();
    // 恢复默认注入配置,避免楼层干扰
    common::seed_archived_prompts(json!(simple_cfg(0, "第三人称")));

    let (sid, cid) = new_session(app).await;
    // 发送含宏的用户消息(存储原文,不展开)
    send_plain(app, &sid, &cid, "你好 {{char}},我的数字是{{random:42,42}}").await;

    let messages = fetch_history(app, &sid).await;
    let arr = messages.as_array().unwrap();
    assert!(arr.len() >= 2, "应含开场白 + 用户消息: {messages}");
    let user = arr.iter().find(|m| m["role"] == "user").unwrap();
    // content 保持原文(编辑用),content_display 展开(渲染用)
    assert_eq!(
        user["content"], "你好 {{char}},我的数字是{{random:42,42}}",
        "content 应为原文"
    );
    assert_eq!(
        user["content_display"], "你好 测试角色,我的数字是42",
        "content_display 应展开宏: {user}"
    );
    // 开场白(无宏)display 与原文一致
    let first = arr.iter().find(|m| m["role"] == "assistant").unwrap();
    assert_eq!(first["content_display"], first["content"]);
    // 每条消息都带 content_display
    assert!(arr.iter().all(|m| m.get("content_display").is_some()));
}

#[tokio::test]
async fn history_display_setvar_does_not_persist() {
    let _guard = test_lock().await;
    let app = test_app();

    // 探针楼层:生成侧会展开 {{getvar}}(从 DB 读)。
    // 用户消息含 {{addvar}} 时:生成侧不展开历史(避免副作用重复)→ 不落库;
    // 若显示层(GET history)把 addvar 写库,探针楼层会读到污染值。
    select_native_items(app, &[("probe", "system", "计数=[{{getvar::计数}}]")]).await;

    let (sid, cid) = new_session(app).await;
    // 用户消息含 addvar(生成侧不展开历史,DB 计数保持空)
    send_plain(app, &sid, &cid, "{{addvar::计数::1}}加一").await;

    // 显示层展开两次;若显示层 addvar 写库,DB 计数会被写成 "1"
    let m1 = fetch_history(app, &sid).await;
    let _ = fetch_history(app, &sid).await;
    let user1 = m1
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "user")
        .unwrap();
    assert_eq!(
        user1["content_display"], "加一",
        "setvar/addvar 输出为空,仅保留正文: {user1}"
    );

    // 探针楼层在生成侧展开 {{getvar::计数}}:应从 DB 读(空 → 显示 []),证明显示层未落库
    let reply = floors_reply(app, &sid, &cid).await;
    assert!(
        reply.contains("计数=[]"),
        "显示层 addvar 不应持久化,DB 计数应保持空:\n{reply}"
    );
    assert!(
        !reply.contains("计数=[1]"),
        "显示层 addvar 不应持久化:\n{reply}"
    );
}

#[tokio::test]
async fn st_preset_library_activate_on_demand_sampling_author_note_and_preview() {
    let _guard = test_lock().await;
    let app = test_app();
    let (sid, cid) = new_session(app).await;

    // 1) 记住导入前的温度设置(用于断言激活预设绝不静默覆盖用户采样参数)
    let (st0, before_settings) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(st0, StatusCode::OK);
    let orig_temp = before_settings["default_temperature"].as_f64().unwrap();

    // 2) 导入原生 ST 预设(带温度 1.42 + ABSOLUTE depth=0 + assistant prefill)
    let preset_json = json!({
        "name": "酒馆原生测试预设",
        "temperature": 1.42,
        "top_p": 0.88,
        "openai_max_tokens": 3072,
        "prompts": [
            { "identifier": "main", "name": "主提示词", "role": "system", "content": "主词-{{char}}", "system_prompt": true },
            { "identifier": "prefill", "name": "预填", "role": "assistant", "content": "继续：", "injection_position": 0 }
        ],
        "prompt_order": [
            { "character_id": 100001, "order": [
                { "identifier": "main", "enabled": true },
                { "identifier": "chatHistory", "enabled": true },
                { "identifier": "prefill", "enabled": true }
            ] }
        ]
    });
    let (st_imp, imp_body) = send_json(app, "POST", "/api/presets/import", preset_json).await;
    assert_eq!(st_imp, StatusCode::OK, "import body: {imp_body}");
    let preset_id = imp_body["preset"]["id"].as_str().unwrap().to_string();
    assert!(imp_body["config"].is_null());
    let selected = activate_native_item(app, &preset_id).await;
    assert_eq!(selected["config"]["mode"], "st_preset");

    // 3) 断言切换/导入未覆盖用户采样参数
    let (_, after_imp_settings) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(
        after_imp_settings["default_temperature"].as_f64().unwrap(),
        orig_temp,
        "导入/激活 ST 预设绝不能静默覆盖用户采样参数"
    );

    // 4) 按需一键同步采样参数
    let (st_apply, apply_body) = send_json(
        app,
        "POST",
        &format!("/api/presets/{preset_id}/apply-sampling"),
        json!({}),
    )
    .await;
    assert_eq!(st_apply, StatusCode::OK, "apply body: {apply_body}");
    assert!(
        (apply_body["settings"]["default_temperature"]
            .as_f64()
            .unwrap()
            - 1.42)
            .abs()
            < 1e-6
    );

    // 5) 保存会话级作者注(depth=0)
    let (st_an, an_body) = send_json(
        app,
        "PUT",
        &format!("/api/chat/sessions/{sid}/author-note"),
        json!({
            "author_note": {
                "enabled": true,
                "content": "作者注：慢节奏描写",
                "depth": 0,
                "role": "system",
                "interval": 1,
                "position": "in_chat"
            }
        }),
    )
    .await;
    assert_eq!(st_an, StatusCode::OK, "an body: {an_body}");

    // 6) 预览完整 messages[]:验证 main + authorNote + prefill 顺序与来源归因
    let (st_prev, prev_body) = send_json(
        app,
        "GET",
        &format!("/api/presets/preview?session_id={sid}&character_id={cid}&preset_id={preset_id}"),
        json!({}),
    )
    .await;
    assert_eq!(st_prev, StatusCode::OK, "preview body: {prev_body}");
    let msgs = prev_body["messages"].as_array().unwrap();
    let ids: Vec<&str> = msgs
        .iter()
        .map(|m| m["source_id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"main"), "ids: {ids:?}");
    assert!(ids.contains(&"authorNote"), "ids: {ids:?}");
    assert_eq!(
        ids.last(),
        Some(&"prefill"),
        "prefill 应在数组末尾: {ids:?}"
    );
}

#[tokio::test]
async fn preview_respects_bound_preset_and_explicit_override() {
    let _guard = test_lock().await;
    let app = test_app();
    let (sid, cid) = new_session(app).await;
    let mut ids = Vec::new();
    for name in ["单卡样例", "全局样例"] {
        let (status, body) = send_json(app, "POST", "/api/presets/import", json!({
            "name": name,
            "prompts": [{"identifier":"main","name":"提示","role":"system","content":name,"system_prompt":true}],
            "prompt_order":[{"character_id":100001,"order":[{"identifier":"main","enabled":true}]}]
        })).await;
        assert_eq!(status, StatusCode::OK);
        ids.push(body["preset"]["id"].as_str().unwrap().to_owned());
    }
    activate_native_item(app, &ids[1]).await;
    let route = format!("/api/presets/character-binding/{cid}");
    let (status, _) = send_json(app, "PUT", &route, json!({"preset_id":ids[0]})).await;
    assert_eq!(status, StatusCode::OK);
    for (query, name) in [
        (format!("character_id={cid}"), "单卡样例"),
        (format!("session_id={sid}"), "单卡样例"),
        (
            format!("session_id={sid}&character_id={cid}&preset_id={}", ids[1]),
            "全局样例",
        ),
    ] {
        let (status, view) = send_json(
            app,
            "GET",
            &format!("/api/presets/preview?{query}"),
            json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(view["preset_name"], name);
    }
    let (status, _) = send_json(app, "PUT", &route, json!({"preset_id":null})).await;
    assert_eq!(status, StatusCode::OK);
    let (_, view) = send_json(
        app,
        "GET",
        &format!("/api/presets/preview?session_id={sid}"),
        json!({}),
    )
    .await;
    assert_eq!(view["preset_name"], "全局样例");
}

/// 退役设置留在原文件中。预览、真实消息组装和角色绑定均不能混入旧编辑器的附加文本。
#[tokio::test]
async fn retired_writing_hints_do_not_change_tavern_presets() {
    let _guard = test_lock().await;
    let app = test_app();
    let (sid, cid) = new_session(app).await;
    let (_, before) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let mut config = simple_cfg(3819, "第二人称");
    config["simple"]["banned_words_enabled"] = json!(true);
    config["simple"]["banned_prompt"] = json!("OLD_GLOBAL_RULE_82");
    common::seed_archived_prompts(json!(config));
    let mut ids = Vec::new();
    for name in ["ROLE_ST_82", "GLOBAL_ST_82"] {
        let (status, result) = send_json(app, "POST", "/api/presets/import", json!({
            "name": name,
            "prompts": [{"identifier":"main", "name":"原文", "role":"system",
                "content":format!("{name} / 保留此句：禁词、字数和视角。"), "system_prompt":true}],
            "prompt_order":[{"character_id":100001,"order":[{"identifier":"main","enabled":true},
                {"identifier":"chatHistory","enabled":true}]}]
        })).await;
        assert_eq!(status, StatusCode::OK);
        ids.push(result["preset"]["id"].as_str().unwrap().to_owned());
    }
    activate_native_item(app, &ids[1]).await;
    let route = format!("/api/presets/character-binding/{cid}");
    let (_, saved) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(
        saved["config"]["simple"]["banned_prompt"],
        "OLD_GLOBAL_RULE_82"
    );
    for (bound, name) in [(Value::Null, "GLOBAL_ST_82"), (json!(ids[0]), "ROLE_ST_82")] {
        let (status, _) = send_json(app, "PUT", &route, json!({"preset_id":bound})).await;
        assert_eq!(status, StatusCode::OK);
        let (status, view) = send_json(
            app,
            "GET",
            &format!("/api/presets/preview?session_id={sid}"),
            json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let reply = floors_reply(app, &sid, &cid).await;
        for text in [view["messages"].to_string(), reply] {
            assert!(text.contains(&format!("{name} / 保留此句：禁词、字数和视角。")));
            assert!(!text.contains("OLD_GLOBAL_RULE_82"));
            assert!(!text.contains("请输出篇幅约为 3819 字"));
        }
    }
    let (_, after) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(after["config"], saved["config"]);
    let _ = send_json(app, "PUT", &route, json!({"preset_id":null})).await;
    common::seed_archived_prompts(json!(before["config"]));
}

#[tokio::test]
async fn retired_layers_do_not_reappear_in_default_preset() {
    let _guard = test_lock().await;
    let app = test_app();
    let (sid, cid) = new_session(app).await;
    let (_, before) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let (_, settings) = send_json(app, "GET", "/api/settings", json!({})).await;
    let changes = json!({
        "agent_system_prompt": "USER_TEMPLATE_记得保留这个词 {{world_info}}",
        "literary_bundle_enabled": true,
        "literary_style_preset": "hardboiled",
        "preset_tail_prompt": "OLD_TAIL_82",
        "reflect_advice_prompt": "OLD_ADVICE_82",
    });
    let (status, _) = send_json(app, "PUT", "/api/settings", changes.clone()).await;
    assert_eq!(status, StatusCode::OK);
    for mode in ["simple", "complex", "st_preset"] {
        let mut config = simple_cfg(3819, "第二人称");
        config["mode"] = json!(mode);
        config["simple"]["banned_words_enabled"] = json!(true);
        config["simple"]["banned_prompt"] = json!("OLD_BAN_82");
        config["floors"] = json!([{"id":"o", "name":"O", "role":"system",
            "position":"system", "enabled":true, "order":0, "content":"OLD_FLOOR_82"}]);
        common::seed_archived_prompts(json!(config));
        let (status, preview) =
            send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
        assert_eq!(status, StatusCode::OK);
        let reply = floors_reply(app, &sid, &cid).await;
        for text in [preview["layers"].to_string(), reply] {
            assert!(text.contains("USER_TEMPLATE_记得保留这个词"));
            for marker in [
                "【本轮人称锚定",
                "【文学增强段】",
                "OLD_TAIL_82",
                "OLD_ADVICE_82",
                "OLD_BAN_82",
                "OLD_FLOOR_82",
                "请输出篇幅约为 3819 字",
                "literary_enhancement",
                "literary_style",
                "literary_note",
            ] {
                assert!(!text.contains(marker), "{mode}: {marker}");
            }
        }
        let (_, result) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
        assert_eq!(result["config"]["floors"][0]["content"], "OLD_FLOOR_82");
        assert_eq!(result["config"]["simple"]["banned_prompt"], "OLD_BAN_82");
        assert_eq!(result["config"]["mode"], mode);
    }
    let (_, current) = send_json(app, "GET", "/api/settings", json!({})).await;
    let mut restore = json!({});
    for (key, expected) in changes.as_object().unwrap() {
        assert_eq!(&current[key], expected);
        restore[key] = settings[key].clone();
    }
    let _ = send_json(app, "PUT", "/api/settings", restore).await;
    common::seed_archived_prompts(json!(before["config"]));
}

#[tokio::test]
async fn retired_prompt_writers_are_unavailable() {
    let _guard = test_lock().await;
    let app = test_app();
    let (_, before) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/prompt-inject",
        json!({"config":simple_cfg(464,"第一人称")}),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    let (status, _) = send_json(app, "POST", "/api/prompt-inject/import", json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, after) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    assert_eq!(before, after);
}

#[tokio::test]
async fn switching_and_restarting_never_rewrite_archived_or_native_prompt_files() {
    use mori_server::services::prompt_inject_service::PromptInjectService;
    let _guard = test_lock().await;
    let app = test_app();
    let dir = std::env::temp_dir().join(format!("kedai-test-{}", std::process::id()));
    let archived = dir.join("prompt_floors.json");
    let old = std::fs::read(&archived).ok();
    let raw = br#"{"mode":"simple","simple":{"banned_words":[{"word":"original"}]},"floors":[],"unknown":["keep"]}"#;
    std::fs::write(&archived, raw).unwrap();
    let restored = PromptInjectService::new(dir.clone());
    assert_eq!(restored.get().simple.banned_words.len(), 1);
    assert_eq!(restored.get().simple.banned_prompt, "");
    let text = "  {{char}} 保留禁词和换行\r\n世界书\n  ";
    let (status, imported) = send_json(
        app,
        "POST",
        "/api/presets/import",
        json!({
            "name":"保留原文",
            "prompts":[{"identifier":"main","content":text,"role":"system","custom":"unchanged"}],
            "prompt_order":[{"character_id":100001,"order":[{"identifier":"main","enabled":true}]}]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let id = imported["preset"]["id"].as_str().unwrap();
    let path = dir.join("presets").join(format!("{id}.json"));
    let bytes = std::fs::read(&path).unwrap();
    for select in [true, false, true, false] {
        let route = if select {
            format!("/api/presets/{id}/activate")
        } else {
            "/api/presets/default".to_string()
        };
        let (status, selected) = send_json(app, "POST", &route, json!({})).await;
        assert_eq!(status, StatusCode::OK);
        let (_, list) = send_json(app, "GET", "/api/presets", json!({})).await;
        let expected = if select { Some(id) } else { None };
        assert_eq!(list["active_id"].as_str(), expected);
        assert_eq!(selected["config"]["active_preset_id"].as_str(), expected);
        let after = PromptInjectService::new(dir.clone());
        assert_eq!(after.get().active_preset_id.as_deref(), expected);
        assert_eq!(after.get().st_preset.is_some(), select);
        if let Some(doc) = &after.get().st_preset {
            let p = doc.prompts.iter().find(|p| p.identifier == "main").unwrap();
            assert_eq!(p.content, text);
            assert_eq!(p.extra["custom"], "unchanged");
        }
        assert!(std::fs::read(&path).unwrap() == bytes);
        assert!(std::fs::read(&archived).unwrap() == raw);
    }
    if let Some(original) = old {
        std::fs::write(&archived, original).unwrap();
    } else {
        std::fs::remove_file(&archived).unwrap();
    }
}
