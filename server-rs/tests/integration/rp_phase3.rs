// 角色扮演 Phase 3 后端端到端集成测试:
// 1. Continue 续写(continue_assistant_id):不插新 user、原地拼接正文与 active swipe、
//    清除 truncated/interrupted、锚点互斥 400、非末条 409;
// 2. Fork 分支会话(POST /api/chat/sessions/{id}/fork):按楼层复制历史/摘要/回滚 MVU、生成中 409;
// 3. Rename 会话重命名(PATCH /api/chat/sessions/{id}):更新标题、空标题 400、不存在 404;
// 4. compaction_keep_recent 下限放开到 2 真正生效(不再被 DEFAULT=4 钳死)。
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mori_server::agents::engine::AgentEngine;
use mori_server::services::session_service::SessionService;
use mori_server::services::settings_service::RuntimeSettings;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::watch;
use tower::ServiceExt;

use crate::common;
use common::{send_json, test_lock};

struct TestHandles {
    sessions: Arc<SessionService>,
    settings: Arc<Mutex<RuntimeSettings>>,
    engine: Arc<AgentEngine>,
    pending_runs: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
}

fn app_with_state() -> &'static (axum::Router, TestHandles) {
    static INSTANCE: OnceLock<(axum::Router, TestHandles)> = OnceLock::new();
    INSTANCE.get_or_init(|| {
        let holder: Arc<Mutex<Option<TestHandles>>> = Arc::new(Mutex::new(None));
        let holder_c = holder.clone();
        let app = mori_server::build_test_app_configured(move |state| {
            *holder_c.lock().unwrap() = Some(TestHandles {
                sessions: state.sessions.clone(),
                settings: state.settings.clone(),
                engine: state.engine.clone(),
                pending_runs: state.guards.pending_runs.clone(),
            });
        })
        .expect("构建测试应用失败");
        let handles = holder.lock().unwrap().take().expect("未捕获 TestHandles");
        (app, handles)
    })
}

async fn upload_card(app: &axum::Router, card: Value) -> String {
    let body = format!(
        "--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"card.json\"\r\nContent-Type: application/json\r\n\r\n{}\r\n--B--\r\n",
        card
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/characters/upload")
        .header("content-type", "multipart/form-data; boundary=B")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    v["id"].as_str().unwrap().to_string()
}

async fn post_sse(app: &axum::Router, body: Value) -> (StatusCode, String) {
    let req = Request::builder()
        .method("POST")
        .uri("/api/chat/send")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

#[tokio::test]
async fn continue_assistant_appends_in_place_updates_swipe_and_clears_flags() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();
    let cid = upload_card(
        app,
        json!({
            "name": "ContinueTester",
            "description": "测试续写角色",
            "first_mes": "你好，开始冒险吧。"
        }),
    )
    .await;
    let session = state.sessions.create(&cid, Some("续写会话")).unwrap();
    let u1 = state
        .sessions
        .add_message(&session.id, "user", "讲一个长故事", json!({}))
        .unwrap();
    let a1 = state
        .sessions
        .add_message(
            &session.id,
            "assistant",
            "夜雨拍打着窗棂，",
            json!({
                "truncated": true,
                "interrupted": true,
                "swipe_id": 0,
                "swipes": [{ "swipe_id": 0, "content": "夜雨拍打着窗棂，", "ts": 100 }]
            }),
        )
        .unwrap();

    // 互斥校验: 同时传 continue 与 regenerate → 400
    let (st_conflict_anchors, _) = post_sse(
        app,
        json!({
            "session_id": session.id,
            "continue_assistant_id": a1.id,
            "regenerate_assistant_id": a1.id,
        }),
    )
    .await;
    assert_eq!(st_conflict_anchors, StatusCode::BAD_REQUEST);

    // 锚点非末条 assistant(指向 user) → 409
    let (st_wrong_anchor, _) = post_sse(
        app,
        json!({
            "session_id": session.id,
            "continue_assistant_id": u1.id,
        }),
    )
    .await;
    assert_eq!(st_wrong_anchor, StatusCode::CONFLICT);

    // 合法续写: 空 message 放行,原地拼接
    let (status, sse) = post_sse(
        app,
        json!({
            "session_id": session.id,
            "continue_assistant_id": a1.id,
            "agent_mode": "deep",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "续写应返回 200 SSE: {sse}");
    assert!(
        sse.contains("\"type\":\"finish\""),
        "应包含 finish 事件: {sse}"
    );

    let msgs = state.sessions.get_messages(&session.id);
    assert_eq!(msgs.len(), 2, "续写不得新增 user 或 assistant 消息行");
    let updated = &msgs[1];
    assert_eq!(updated.id, a1.id);
    assert!(
        updated.content.starts_with("夜雨拍打着窗棂，"),
        "续写后必须保留原文前缀: {}",
        updated.content
    );
    assert!(
        updated.content.len() > "夜雨拍打着窗棂，".len(),
        "续写后必须追加新内容: {}",
        updated.content
    );
    assert!(
        updated.extra.get("truncated").is_none(),
        "正常续写完成后应清除 truncated"
    );
    assert!(
        updated.extra.get("interrupted").is_none(),
        "正常续写完成后应清除 interrupted"
    );
    assert_eq!(
        updated.extra["swipes"][0]["content"].as_str(),
        Some(updated.content.as_str()),
        "激活 swipe 应同步更新为合并后正文"
    );
    // Finish SSE 内的 content 亦应是合并后的完整正文(供前端直接校齐)
    assert!(
        sse.contains("夜雨拍打着窗棂，"),
        "Finish SSE content 应包含合并后完整正文"
    );
}

#[tokio::test]
async fn fork_and_rename_session_http_endpoints_work_and_guard_active_runs() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();
    let cid = upload_card(
        app,
        json!({
            "name": "ForkTester",
            "description": "测试分支角色",
            "first_mes": "序幕"
        }),
    )
    .await;
    let session = state.sessions.create(&cid, Some("原线")).unwrap();
    let m1 = state
        .sessions
        .add_message(
            &session.id,
            "assistant",
            "第一楼",
            json!({"mvu": {"stat_data": {"aff": 10}}}),
        )
        .unwrap();
    let m2 = state
        .sessions
        .add_message(&session.id, "user", "选择A", json!({}))
        .unwrap();
    let _m3 = state
        .sessions
        .add_message(
            &session.id,
            "assistant",
            "坏结局",
            json!({"mvu": {"stat_data": {"aff": -50}}}),
        )
        .unwrap();

    // 1. 重命名
    let (st, v) = send_json(
        app,
        "PATCH",
        &format!("/api/chat/sessions/{}", session.id),
        json!({ "title": "主线·改" }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "重命名失败: {v}");
    assert_eq!(v["session"]["title"], "主线·改");

    let (st_empty, _) = send_json(
        app,
        "PATCH",
        &format!("/api/chat/sessions/{}", session.id),
        json!({ "title": "   " }),
    )
    .await;
    assert_eq!(st_empty, StatusCode::BAD_REQUEST);

    // 2. 生成中 fork 返回 409
    {
        let (tx, _rx) = watch::channel(false);
        state
            .pending_runs
            .lock()
            .unwrap()
            .insert(session.id.clone(), tx);
    }
    let (st_busy, _) = send_json(
        app,
        "POST",
        &format!("/api/chat/sessions/{}/fork", session.id),
        json!({ "upto_message_id": m2.id }),
    )
    .await;
    state.pending_runs.lock().unwrap().remove(&session.id);
    assert_eq!(st_busy, StatusCode::CONFLICT);

    // 3. 正常从 m2 分叉(丢掉 m3 的坏结局与 aff=-50)
    let (st_fork, fv) = send_json(
        app,
        "POST",
        &format!("/api/chat/sessions/{}/fork", session.id),
        json!({ "upto_message_id": m2.id }),
    )
    .await;
    assert_eq!(st_fork, StatusCode::OK, "fork 失败: {fv}");
    assert_eq!(fv["message_count"], 2);
    assert_eq!(fv["session"]["title"], "主线·改 (分支)");
    let forked_id = fv["session"]["id"].as_str().unwrap();
    let forked_msgs = state.sessions.get_messages(forked_id);
    assert_eq!(forked_msgs.len(), 2);
    assert_eq!(forked_msgs[0].content, m1.content);
    assert_eq!(forked_msgs[1].content, m2.content);
    assert_eq!(
        state.sessions.load_assistant_vars(forked_id).tree()["aff"],
        10
    );
}

#[tokio::test]
async fn compaction_keep_recent_allows_floor_two() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();
    let cid = upload_card(
        app,
        json!({
            "name": "CompactFloorTester",
            "description": "测试压缩保留下限",
            "first_mes": "开场"
        }),
    )
    .await;
    let session = state.sessions.create(&cid, Some("压缩下限")).unwrap();
    for i in 1..=3 {
        state
            .sessions
            .add_message(
                &session.id,
                if i % 2 == 1 { "user" } else { "assistant" },
                &format!("第{i}条"),
                json!({}),
            )
            .unwrap();
    }
    let (prev_mode, prev_keep) = {
        let mut s = state.settings.lock().unwrap();
        let prev = (s.compaction_mode.clone(), s.compaction_keep_recent);
        s.compaction_mode = "manual".into();
        s.compaction_keep_recent = 2;
        prev
    };
    let compacted = state.engine.compact_session(&session.id).await;
    {
        let mut s = state.settings.lock().unwrap();
        s.compaction_mode = prev_mode;
        s.compaction_keep_recent = prev_keep;
    }
    assert!(
        compacted.unwrap(),
        "3 条历史 + compaction_keep_recent=2 必须能触发压缩(旧实现被锁死在 4)"
    );
}

#[tokio::test]
async fn character_hub_overview_playtime_tags_and_duplicate_http_roundtrip() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();
    let cid = upload_card(
        app,
        json!({
            "name": "塞壬测试",
            "description": "海雾中的歌者",
            "first_mes": "你好，旅人。",
            "tags": ["奇幻"]
        }),
    )
    .await;
    let sess = state.sessions.create(&cid, Some("灯塔初遇")).unwrap();
    state
        .sessions
        .add_message(&sess.id, "user", "听见海浪声了吗", json!({}))
        .unwrap();
    state
        .sessions
        .add_message(
            &sess.id,
            "assistant",
            "<think>先构思场景</think>潮水漫过台阶，她轻轻回过头。<UpdateVariable>_.set('mood','calm')</UpdateVariable>",
            json!({}),
        )
        .unwrap();

    // 1. 更新标签
    let (st_put, put_v) = send_json(
        app,
        "PUT",
        &format!("/api/characters/{cid}"),
        json!({ "tags": ["深海", "治愈", "深海"] }),
    )
    .await;
    assert_eq!(st_put, StatusCode::OK, "更新标签失败: {put_v}");

    // 2. 上报前台游玩心跳
    let (st_pt, pt_v) = send_json(
        app,
        "POST",
        &format!("/api/characters/{cid}/playtime"),
        json!({ "session_id": sess.id, "delta_seconds": 120 }),
    )
    .await;
    assert_eq!(st_pt, StatusCode::OK, "上报游玩时长失败: {pt_v}");
    assert_eq!(pt_v["tracked_seconds"], 120);

    // 3. 拉取单角色深度档案概览
    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/characters/{cid}/overview"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let ov_root: Value = serde_json::from_slice(&body).unwrap();
    let ov = &ov_root["overview"];
    assert_eq!(ov["tags"], json!(["深海", "治愈"]));
    assert_eq!(ov["stats"]["message_count"], 2);
    assert!(ov["stats"]["playtime_seconds"].as_u64().unwrap_or(0) >= 120);
    assert_eq!(
        ov["sessions"][0]["last_excerpt"],
        "潮水漫过台阶，她轻轻回过头。"
    );

    // 4. 一键复制角色卡
    let (st_dup, dup_v) = send_json(
        app,
        "POST",
        &format!("/api/characters/{cid}/duplicate"),
        json!({}),
    )
    .await;
    assert_eq!(st_dup, StatusCode::CREATED, "复制角色卡失败: {dup_v}");
    assert_eq!(dup_v["chara_name"], "塞壬测试（副本）");
    assert_ne!(dup_v["id"], cid);
}

#[tokio::test]
async fn compaction_rejects_missing_explicit_and_inherited_targets() {
    use mori_server::services::{aux_api_service::AuxApiConfig, compaction_prefs::CompactionPrefs};
    let _guard = test_lock().await;
    let (app, state) = app_with_state();
    let dir = std::env::temp_dir().join(format!("kedai-test-{}", std::process::id()));
    let cid = upload_card(app, json!({"name":"压缩目的地", "first_mes":"开场"})).await;
    let sid = state.sessions.create(&cid, None).unwrap().id;
    for i in 0..6 {
        state
            .sessions
            .add_message(&sid, "user", &format!("第{i}条"), json!({}))
            .unwrap();
    }
    let original = CompactionPrefs::load(&dir);
    let global = AuxApiConfig::load(&dir);
    let missing = "missing-compaction-connection".to_string();
    CompactionPrefs {
        connection_id: missing.clone(),
        ..Default::default()
    }
    .save(&dir)
    .unwrap();
    let explicit = state.engine.compact_session_with_keep(&sid, Some(3)).await;
    CompactionPrefs::default().save(&dir).unwrap();
    AuxApiConfig {
        connection_id: missing,
        ..Default::default()
    }
    .save(&dir)
    .unwrap();
    let inherited = state.engine.compact_session_with_keep(&sid, Some(2)).await;
    original.save(&dir).unwrap();
    global.save(&dir).unwrap();
    for result in [explicit, inherited] {
        assert!(
            result.as_ref().is_err_and(|e| e.contains("压缩连接")),
            "失效的副连接不能改投主模型: {result:?}"
        );
    }
    assert!(state.sessions.get_compaction(&sid).is_none());
}

#[tokio::test]
async fn story_one_click_progress_index_and_undo() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();
    let cid = upload_card(app, json!({"name":"阿岚", "first_mes":"开场"})).await;
    let sid = state.sessions.create(&cid, None).unwrap().id;
    for i in 0..12 {
        let (role, text) = if i % 2 == 0 {
            ("user", "请继续。")
        } else {
            ("assistant", "阿岚：「铜铃暗号是青杏七号。」")
        };
        state
            .sessions
            .add_message(&sid, role, text, json!({}))
            .unwrap();
    }
    let progress = format!("/api/chat/compact/progress?session_id={sid}");
    let body = json!({"session_id":sid, "keep_recent":4});
    let (code, first) = send_json(app, "POST", "/api/chat/compact", body.clone()).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(first["compacted"], true);
    assert_eq!(first["indexed_segments"], 1, "一次提交应同时生成出处索引");
    let (code, p) = send_json(app, "GET", &progress, json!({})).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(p["phase"], "idle");
    let (_, again) = send_json(app, "POST", "/api/chat/compact", body.clone()).await;
    assert_eq!(again["compacted"], false);
    assert_eq!(again["indexed_segments"], 0);
    assert!(state.sessions.rollback_latest_compaction(&sid).unwrap());
    assert!(state.sessions.get_compaction(&sid).is_none());
    let original = state.sessions.get_messages(&sid);
    assert_eq!(original.len(), 12);
    let cutoff = original[7].id;
    state
        .sessions
        .save_compaction(&sid, cutoff, "早期人工摘要", "旧版本")
        .unwrap();
    let (_, patch) = send_json(app, "POST", "/api/chat/compact", body.clone()).await;
    assert_eq!(patch["compacted"], false);
    assert_eq!(patch["indexed_segments"], 1);
    assert!(state.sessions.rollback_latest_compaction(&sid).unwrap());
    assert_eq!(
        state.sessions.get_compaction(&sid),
        Some((cutoff, "早期人工摘要".into()))
    );
    assert!(state.sessions.rollback_latest_compaction(&sid).unwrap());
    assert_eq!(state.sessions.get_messages(&sid).len(), 12);
}
