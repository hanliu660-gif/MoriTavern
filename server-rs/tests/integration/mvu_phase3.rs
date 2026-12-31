// Phase 3 后端 MVU 生命周期闭环集成测试:
// 1. 新建会话 / regreet 开场白含 <initvar> 与 <UpdateVariable>/<Update> 自动初始化 session_assistant_vars 与首楼 extra.mvu;
// 2. 编辑 assistant 消息(PUT /api/chat/messages/{id} 与 PUT /api/sessions/{id}/messages/{mid})重算 extra.mvu 与 session_assistant_vars;
// 3. 纯正文编辑保留原 extra.mvu 不清空,编辑 user 消息不影响变量树。
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mori_server::parsing::assistant::AssistantVars;
use mori_server::services::session_service::SessionService;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
use tower::ServiceExt;

use crate::common;
use common::{send_json, test_lock};

struct MvuTestHandles {
    sessions: Arc<SessionService>,
}

fn app_with_state() -> &'static (axum::Router, MvuTestHandles) {
    static INSTANCE: OnceLock<(axum::Router, MvuTestHandles)> = OnceLock::new();
    INSTANCE.get_or_init(|| {
        let holder: Arc<Mutex<Option<MvuTestHandles>>> = Arc::new(Mutex::new(None));
        let holder_c = holder.clone();
        let app = mori_server::build_test_app_configured(move |state| {
            *holder_c.lock().unwrap() = Some(MvuTestHandles {
                sessions: state.sessions.clone(),
            });
        })
        .expect("构建测试应用失败");
        let handles = holder
            .lock()
            .unwrap()
            .take()
            .expect("未捕获 MvuTestHandles");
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

#[tokio::test]
async fn greeting_initvar_and_update_variable_populate_session_vars_on_create_and_regreet() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();

    let first_mes = r#"欢迎来到酒馆！
<initvar>
角色:
  好感度: [10, "初次见面"]
  背包:
    - 木剑
    - 干粮
金币: 50
</initvar>
<Update>
<JSONPatch>
[
  { "op": "delta", "path": "/金币", "value": 25 }
]
</JSONPatch>
</Update>"#;

    let alt_greeting_1 =
        "备用开场白\n<UpdateVariable>_.set('好感', 88);_.add('基础', 12);</UpdateVariable>";
    let alt_greeting_2 = "普通无标签开场白";

    let cid = upload_card(
        app,
        json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {
                "name": "开场测试角色",
                "description": "测试",
                "first_mes": first_mes,
                "alternate_greetings": [alt_greeting_1, alt_greeting_2],
                "character_book": {
                    "entries": [
                        { "id": 1, "comment": "[InitVar]", "content": "基础: 100\n金币: 1", "enabled": false }
                    ]
                }
            }
        }),
    )
    .await;

    // 1. 新建会话(greeting_index=0):开场白 <initvar> 覆盖角色卡 [InitVar] 且执行 <Update> delta
    let (st, sess) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{sess}");
    let sid = sess["id"].as_str().unwrap().to_string();

    let vars = state.sessions.load_assistant_vars(&sid);
    assert_eq!(
        vars.get_value("角色.好感度"),
        Some(&json!([10, "初次见面"]))
    );
    assert_eq!(vars.get_value("角色.背包"), Some(&json!(["木剑", "干粮"])));
    assert_eq!(vars.get_value("金币"), Some(&json!(75.0)));
    assert!(
        vars.get_value("基础").is_none(),
        "开场白含 <initvar> 时应覆盖角色世界书 [InitVar]"
    );

    let msgs = state.sessions.get_messages(&sid);
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].extra["mvu"]["stat_data"]["金币"], json!(75.0));
    assert_eq!(msgs[0].extra["mvu"]["delta_data"]["金币"], json!("50->75"));

    // 2. regreet 切到备用开场 1(无 <initvar>,仅 <UpdateVariable>):以角色 [InitVar](基础=100)为基线叠加
    let (st_r1, _) = send_json(
        app,
        "POST",
        &format!("/api/chat/sessions/{sid}/regreet"),
        json!({ "greeting_index": 1 }),
    )
    .await;
    assert_eq!(st_r1, StatusCode::OK);
    let vars_r1 = state.sessions.load_assistant_vars(&sid);
    assert_eq!(vars_r1.get_value("基础"), Some(&json!(112.0)));
    assert_eq!(vars_r1.get_value("好感"), Some(&json!(88)));
    assert_eq!(vars_r1.get_value("金币"), Some(&json!(1)));

    // 3. regreet 切到普通无标签开场 2:清空 session_assistant_vars(零副作用)
    let (st_r2, _) = send_json(
        app,
        "POST",
        &format!("/api/chat/sessions/{sid}/regreet"),
        json!({ "greeting_index": 2 }),
    )
    .await;
    assert_eq!(st_r2, StatusCode::OK);
    assert!(state.sessions.load_assistant_vars(&sid).is_empty());
}

#[tokio::test]
async fn edit_assistant_message_reparses_mvu_and_recalculates_session_vars() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();

    let cid = upload_card(
        app,
        json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {
                "name": "编辑重算角色",
                "description": "测试",
                "character_book": {
                    "entries": [
                        { "id": 1, "comment": "[InitVar]", "content": "hp: 100\ngold: 20", "enabled": false }
                    ]
                }
            }
        }),
    )
    .await;
    let (_, sess) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = sess["id"].as_str().unwrap().to_string();

    // 预置前序消息:a1(hp=100, gold=20), u1, a2(hp=70, gold=30)
    let _a1 = state
        .sessions
        .add_message(
            &sid,
            "assistant",
            "开场",
            json!({ "mvu": { "stat_data": { "hp": 100, "gold": 20 } } }),
        )
        .unwrap();
    let u1 = state
        .sessions
        .add_message(&sid, "user", "战斗", json!({}))
        .unwrap();
    let a2 = state
        .sessions
        .add_message(
            &sid,
            "assistant",
            "旧正文",
            json!({ "mvu": { "stat_data": { "hp": 70, "gold": 30 } } }),
        )
        .unwrap();
    state
        .sessions
        .save_assistant_vars(
            &sid,
            &AssistantVars::from_value(json!({ "hp": 70, "gold": 30 })),
        )
        .unwrap();

    // 1. 经 PUT /api/chat/messages/{mid}?session_id={sid} 编辑 a2 带 <UpdateVariable>:
    //    应基于前序 a1(hp=100, gold=20) 重算,而非在旧 a2(hp=70) 上二次叠加!
    let (st1, resp1) = send_json(
        app,
        "PUT",
        &format!("/api/chat/messages/{}?session_id={sid}", a2.id),
        json!({
            "content": "改写后的剧情\n<UpdateVariable><JSONPatch>[{\"op\":\"delta\",\"path\":\"/hp\",\"value\":-15},{\"op\":\"replace\",\"path\":\"/NPC/Dr. Smith/trust\",\"value\":5}]</JSONPatch></UpdateVariable>"
        }),
    )
    .await;
    assert_eq!(st1, StatusCode::OK, "{resp1}");
    assert_eq!(resp1["extra"]["mvu"]["stat_data"]["hp"], json!(85.0));
    assert_eq!(resp1["extra"]["mvu"]["stat_data"]["gold"], json!(20));
    assert_eq!(
        resp1["extra"]["mvu"]["stat_data"]["NPC"]["Dr. Smith"]["trust"],
        json!(5)
    );
    assert_eq!(resp1["extra"]["mvu"]["delta_data"]["hp"], json!("100->85"));

    let session_vars1 = state.sessions.load_assistant_vars(&sid);
    assert_eq!(session_vars1.get_value("hp"), Some(&json!(85.0)));
    assert_eq!(session_vars1.get_value("gold"), Some(&json!(20)));
    assert_eq!(
        session_vars1.get_value("/NPC/Dr. Smith/trust"),
        Some(&json!(5))
    );

    // 2. 经 PUT /api/sessions/{sid}/messages/{mid} 用 <Update> 标签别名再次编辑 a2
    let (st2, resp2) = send_json(
        app,
        "PUT",
        &format!("/api/sessions/{sid}/messages/{}", a2.id),
        json!({
            "content": "再次改写\n<Update>_.set('hp', 55);_.add('gold', 100);</Update>"
        }),
    )
    .await;
    assert_eq!(st2, StatusCode::OK, "{resp2}");
    assert_eq!(resp2["extra"]["mvu"]["stat_data"]["hp"], json!(55));
    assert_eq!(resp2["extra"]["mvu"]["stat_data"]["gold"], json!(120.0));
    let session_vars2 = state.sessions.load_assistant_vars(&sid);
    assert_eq!(session_vars2.get_value("hp"), Some(&json!(55)));
    assert_eq!(session_vars2.get_value("gold"), Some(&json!(120.0)));

    // 3. 纯正文编辑(无 <UpdateVariable>/<Update>)不得抹掉既有 extra.mvu
    let (st3, resp3) = send_json(
        app,
        "PUT",
        &format!("/api/chat/messages/{}?session_id={sid}", a2.id),
        json!({ "content": "仅微调错别字的正文" }),
    )
    .await;
    assert_eq!(st3, StatusCode::OK, "{resp3}");
    assert_eq!(resp3["extra"]["mvu"]["stat_data"]["hp"], json!(55));
    assert_eq!(
        state.sessions.load_assistant_vars(&sid).get_value("hp"),
        Some(&json!(55))
    );

    // 4. 编辑 user 消息即使含标签也不触发 MVU 重算
    let (st4, _) = send_json(
        app,
        "PUT",
        &format!("/api/chat/messages/{}?session_id={sid}", u1.id),
        json!({ "content": "<Update>_.set('hp', 999);</Update>" }),
    )
    .await;
    assert_eq!(st4, StatusCode::OK);
    assert_eq!(
        state.sessions.load_assistant_vars(&sid).get_value("hp"),
        Some(&json!(55))
    );
}

#[test]
fn contract_op_roundtrip_preserves_dot_keys_and_copy_test_ops() {
    use mori_server::contracts::op::{from_assistant_patch, to_assistant_patch, OpKind};
    use mori_server::parsing::assistant::{parse_patch_array, PatchOp};

    let ops = parse_patch_array(&json!([
        { "op": "replace", "path": "/NPC/Dr. Smith/hp", "value": 65 },
        { "op": "copy", "from": "/NPC/Dr. Smith/hp", "path": "/a~1b/c~0d" },
        { "op": "test", "path": "/NPC/Dr. Smith/hp", "value": 65 }
    ]))
    .expect("应解析 JSON Patch");

    let c0 = from_assistant_patch(&ops[0]);
    assert_eq!(c0.op, OpKind::Replace);
    assert_eq!(c0.path, "/NPC/Dr. Smith/hp");
    assert_eq!(to_assistant_patch(&c0), ops[0]);

    let c1 = from_assistant_patch(&ops[1]);
    assert_eq!(c1.op, OpKind::Copy);
    assert_eq!(c1.from.as_deref(), Some("/NPC/Dr. Smith/hp"));
    assert_eq!(c1.path, "/a~1b/c~0d");
    assert_eq!(to_assistant_patch(&c1), ops[1]);

    let c2 = from_assistant_patch(&ops[2]);
    assert_eq!(c2.op, OpKind::Test);
    assert_eq!(c2.path, "/NPC/Dr. Smith/hp");
    assert_eq!(
        to_assistant_patch(&c2),
        PatchOp::Test {
            path: "/NPC/Dr. Smith/hp".into(),
            value: json!(65),
            reason: None,
        }
    );
}

#[tokio::test]
async fn patch_message_variables_replaces_supplied_fields_and_keeps_mvu_metadata() {
    let _guard = test_lock().await;
    let (app, state) = app_with_state();
    let cid = upload_card(
        app,
        json!({
            "spec": "chara_card_v2", "spec_version": "2.0",
            "data": { "name": "变量快照测试", "description": "测试" }
        }),
    )
    .await;
    let (_, sess) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = sess["id"].as_str().unwrap();
    let message = state
        .sessions
        .add_message(
            sid,
            "assistant",
            "测试",
            json!({
                "swipe_id": 1,
                "mvu": {
                    "stat_data": {"removed": 1}, "display_data": {"removed": "old"},
                    "schema": {"old": true}, "author_extension": {"custom": 7}
                }
            }),
        )
        .unwrap();
    let path = format!(
        "/api/chat/messages/{}/variables?session_id={sid}",
        message.id
    );
    let fields = json!({
        "stat_data": {"hp": 6}, "display_data": {"hp": "8->6"},
        "delta_data": {"hp": -2}, "schema": {"type": "object"},
        "initialized_lorebooks": {"card": [1]}
    });
    let (status, saved) = send_json(app, "PATCH", &path, fields.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let mut expected = fields;
    expected["author_extension"] = json!({"custom": 7});
    assert_eq!(saved["extra"]["mvu"], expected);
    assert_eq!(saved["extra"]["swipe_id"], 1);

    let (status, _) = send_json(app, "PATCH", &path, json!({"stat_data": {}})).await;
    assert_eq!(status, StatusCode::OK);
    expected["stat_data"] = json!({});
    let stored = state.sessions.get_message(sid, message.id).unwrap();
    assert_eq!(stored.extra["mvu"], expected);

    // 通用 extra 合并仍是浅合并，其他调用可以明确替换整个 mvu。
    let replaced = state
        .sessions
        .merge_message_extra(sid, message.id, json!({"mvu": {"stat_data": {}}}))
        .unwrap();
    assert_eq!(replaced.extra["mvu"], json!({"stat_data": {}}));
}
