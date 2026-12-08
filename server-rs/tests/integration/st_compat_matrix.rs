// SillyTavern 全链路合成兼容集成测试矩阵(Phase 5):
// 一次贯通 CHARX 上传 + V1→V2 迁移 + PNG 双写(chara+ccv3)导出回读 + ST .jsonl 聊天双向互导
// + ST 原生预设多预设库 + 12 锚点/ABSOLUTE 深度/assistant 预填 + 作者注 + 世界书包含组/8 档/Outlet
// + {{if}} 条件宏 + MVU JSON5 补丁 + STscript 管道/控制流。
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mori_server::parsing::assistant::{parse_update_variable, AssistantVars};
use mori_server::parsing::character_card::parse_character_card;
use mori_server::parsing::scopes::ScopeVars;
use mori_server::slash::SlashRegistry;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::common;
use common::{send_json, test_app_with_prompt_isolation as test_app, test_lock};

/// 构造最小未压缩 ZIP(CHARX)供上传端到端验证。
fn build_charx_zip(card_json: &[u8], icon_png: &[u8]) -> Vec<u8> {
    let entries: [(&str, &[u8]); 2] =
        [("card.json", card_json), ("assets/icon/main.png", icon_png)];
    let mut buf = Vec::new();
    let mut cd = Vec::new();
    for (name, raw) in entries {
        let offset = buf.len() as u32;
        let nb = name.as_bytes();
        let len = raw.len() as u32;
        buf.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(nb);
        buf.extend_from_slice(raw);

        cd.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_offset = buf.len() as u32;
    let cd_size = cd.len() as u32;
    buf.extend_from_slice(&cd);
    buf.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    buf.extend_from_slice(&cd_size.to_le_bytes());
    buf.extend_from_slice(&cd_offset.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf
}

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R',
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, b'I', b'D', b'A', b'T', 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE,
    0x42, 0x60, 0x82,
];

async fn upload_bytes(
    app: &axum::Router,
    file_name: &str,
    content_type: &str,
    payload: &[u8],
) -> (StatusCode, Value) {
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(payload);
    body.extend_from_slice(b"\r\n--BOUND--\r\n");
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

#[tokio::test]
async fn charx_upload_and_dual_write_png_export_roundtrip() {
    let app = test_app();
    let card_json = serde_json::to_vec(&json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "data": {
            "name": "全能测试姬",
            "description": "支持 CHARX 与双写 PNG 的角色",
            "creatorcomment": "来自 V1 的作者备注",
            "first_mes": "你好，旅行者！",
            "system_prompt": "角色专属覆盖 {{original}}",
            "post_history_instructions": "保持角色口吻",
            "assets": [
                { "type": "icon", "name": "main", "ext": "png", "uri": "embeded://assets/icon/main.png" }
            ],
            "character_book": {
                "name": "测试世界书",
                "entries": [
                    {
                        "uid": 1,
                        "comment": "主线设定",
                        "content": "世界位于浮空城",
                        "constant": true,
                        "enabled": true,
                        "position": 0,
                        "order": 100
                    },
                    {
                        "uid": 2,
                        "comment": "Outlet 槽位",
                        "content": "OUTLET_MAGIC_CONTENT",
                        "constant": true,
                        "enabled": true,
                        "position": 7,
                        "outletName": "lore_slot",
                        "order": 100
                    }
                ]
            }
        }
    }))
    .unwrap();

    let charx = build_charx_zip(&card_json, TINY_PNG);
    let (status, created) = upload_bytes(app, "omni.charx", "application/zip", &charx).await;
    assert_eq!(status, StatusCode::CREATED, "CHARX 上传应 201: {created}");
    let cid = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["chara_name"], json!("全能测试姬"));
    assert_eq!(created["creator_notes"], json!("来自 V1 的作者备注"));

    // 导出双写 PNG 并用 parse_character_card 回读校验 chara + ccv3 双块
    let export_req = Request::builder()
        .method("GET")
        .uri(format!("/api/characters/{cid}/export"))
        .body(Body::empty())
        .unwrap();
    let export_resp = app.clone().oneshot(export_req).await.unwrap();
    assert_eq!(export_resp.status(), StatusCode::OK);
    let png_bytes = export_resp.into_body().collect().await.unwrap().to_bytes();
    let png_text = String::from_utf8_lossy(&png_bytes);
    assert!(png_text.contains("tEXtchara\0"), "导出 PNG 应含 chara 块");
    assert!(png_text.contains("tEXtccv3\0"), "导出 PNG 应含 ccv3 块");
    let reparsed = parse_character_card(&png_bytes, "exported.png").expect("导出 PNG 应可无损回读");
    assert_eq!(reparsed.name, "全能测试姬");
    assert_eq!(reparsed.data["spec"], json!("chara_card_v3"));
    assert_eq!(reparsed.data["creator_notes"], json!("来自 V1 的作者备注"));
}

#[tokio::test]
async fn chat_jsonl_import_export_roundtrip_and_corrupt_rejection() {
    let app = test_app();
    let (_, created) = upload_bytes(
        app,
        "jsonl_char.json",
        "application/json",
        serde_json::to_vec(&json!({
            "spec": "chara_card_v2",
            "name": "聊天测试",
            "description": "测试",
            "first_mes": "hi"
        }))
        .unwrap()
        .as_slice(),
    )
    .await;
    let cid = created["id"].as_str().unwrap();
    let (_, sess) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = sess["id"].as_str().unwrap();

    // 导入合法 ST .jsonl(含空行与 swipes)
    let jsonl = "\n{\"user_name\":\"千夏\",\"character_name\":\"聊天测试\",\"create_date\":\"2026-12-04\",\"chat_metadata\":{\"ver\":1}}\n\n\
        {\"name\":\"聊天测试\",\"is_user\":false,\"is_system\":false,\"mes\":\"开场白A\",\"swipes\":[\"开场白A\",\"开场白B\"],\"swipe_id\":1}\n\
        {\"name\":\"千夏\",\"is_user\":true,\"is_system\":false,\"mes\":\"你好世界\"}\n\n";
    let (st, res) = send_json(
        app,
        "POST",
        "/api/import/chat/jsonl",
        json!({ "session_id": sid, "jsonl": jsonl }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "导入 JSONL 应成功: {res}");
    assert_eq!(res["imported"], json!(2));

    // 导出 .jsonl 并验证首行 header + 两条消息
    let exp_req = Request::builder()
        .method("GET")
        .uri(format!("/api/export/chat/jsonl?session_id={sid}"))
        .body(Body::empty())
        .unwrap();
    let exp_resp = app.clone().oneshot(exp_req).await.unwrap();
    assert_eq!(exp_resp.status(), StatusCode::OK);
    let exp_body = String::from_utf8(
        exp_resp
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    let lines: Vec<&str> = exp_body.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 3, "应为 1 行 header + 2 条消息");
    assert!(lines[1].contains("开场白A"));
    assert!(lines[2].contains("你好世界"));

    // 含损坏行的 .jsonl 必须整份拒收(400),且不清空原有 2 条消息
    let bad_jsonl = "{\"user_name\":\"u\",\"character_name\":\"c\"}\n{\"is_user\":true,\"mes\":\"ok\"}\n{bad}\n";
    let (bad_st, _) = send_json(
        app,
        "POST",
        "/api/import/chat/jsonl",
        json!({ "session_id": sid, "jsonl": bad_jsonl }),
    )
    .await;
    assert_eq!(bad_st, StatusCode::BAD_REQUEST);
    let (_, hist) = send_json(
        app,
        "GET",
        &format!("/api/export/chat?session_id={sid}"),
        json!({}),
    )
    .await;
    assert_eq!(hist["messages"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn full_st_compat_preset_worldbook_author_note_mvu_stscript_matrix() {
    let _guard = test_lock().await;
    let app = test_app();

    // 1. 上传含世界书(主线 + Outlet)与 system_prompt {{original}} 覆写的角色卡
    let (_, char_obj) = upload_bytes(
        app,
        "matrix.json",
        "application/json",
        serde_json::to_vec(&json!({
            "spec": "chara_card_v2",
            "data": {
                "name": "艾莉丝",
                "description": "浮空城学者",
                "first_mes": "欢迎来到浮空城。",
                "system_prompt": "【角色卡覆盖】{{original}}",
                "character_book": {
                    "name": "艾莉丝书",
                    "entries": [
                        {
                            "uid": 1,
                            "comment": "出口槽",
                            "content": "秘密出口数据",
                            "constant": true,
                            "enabled": true,
                            "position": 7,
                            "outletName": "secret_box",
                            "order": 100
                        }
                    ]
                }
            }
        }))
        .unwrap()
        .as_slice(),
    )
    .await;
    let cid = char_obj["id"].as_str().unwrap();
    let (_, sess) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = sess["id"].as_str().unwrap();

    // 2. 导入 ST 原生预设(含 {{if}} 宏 + {{outlet::secret_box}} + ABSOLUTE 深度注入 + assistant 预填)
    let st_preset = json!({
        "name": "合成测试预设",
        "temperature": 0.95,
        "prompts": [
            {
                "identifier": "main",
                "name": "Main Prompt",
                "role": "system",
                "content": "原始主提示 {{if true}}条件命中{{/if}} {{outlet::secret_box}}",
                "system_prompt": true,
                "enabled": true
            },
            { "identifier": "worldInfoBefore", "name": "WI Before", "marker": true, "enabled": true },
            { "identifier": "charDescription", "name": "Char Desc", "marker": true, "enabled": true },
            { "identifier": "chatHistory", "name": "Chat History", "marker": true, "enabled": true },
            {
                "identifier": "depth_inject",
                "name": "Depth 0 Note",
                "role": "system",
                "content": "深度零强提醒",
                "injection_position": 1,
                "injection_depth": 0,
                "injection_order": 100,
                "enabled": true
            },
            {
                "identifier": "prefill_tail",
                "name": "Assistant Prefill",
                "role": "assistant",
                "content": "（艾莉丝微微一笑）",
                "injection_position": 0,
                "enabled": true
            }
        ],
        "prompt_order": [{
            "character_id": 100001,
            "order": [
                { "identifier": "main", "enabled": true },
                { "identifier": "worldInfoBefore", "enabled": true },
                { "identifier": "charDescription", "enabled": true },
                { "identifier": "chatHistory", "enabled": true },
                { "identifier": "depth_inject", "enabled": true },
                { "identifier": "prefill_tail", "enabled": true }
            ]
        }]
    });
    let (imp_st, imp_res) = send_json(app, "POST", "/api/presets/import", st_preset).await;
    assert_eq!(imp_st, StatusCode::OK, "预设导入应 200: {imp_res}");
    let preset_id = imp_res["preset"]["id"].as_str().unwrap();

    // 3. 激活预设 + 设置会话作者注
    let (act_st, _) = send_json(
        app,
        "POST",
        &format!("/api/presets/{preset_id}/activate"),
        json!({}),
    )
    .await;
    assert_eq!(act_st, StatusCode::OK);
    let (an_st, an_res) = send_json(
        app,
        "PUT",
        &format!("/api/chat/sessions/{sid}/author-note"),
        json!({
            "author_note": {
                "content": "作者注：保持轻快节奏",
                "depth": 0,
                "role": "system",
                "enabled": true
            }
        }),
    )
    .await;
    assert_eq!(an_st, StatusCode::OK, "保存作者注应 200: {an_res}");

    // 4. 预览完整 messages[] 装配结果
    let (prev_st, prev) = send_json(
        app,
        "GET",
        &format!("/api/presets/preview?session_id={sid}&character_id={cid}"),
        json!({}),
    )
    .await;
    assert_eq!(prev_st, StatusCode::OK, "预览应 200: {prev}");
    let messages = prev["messages"].as_array().expect("messages 应为数组");
    let joined: String = messages
        .iter()
        .filter_map(|m| m["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n---\n");
    assert!(
        joined.contains("【角色卡覆盖】原始主提示 条件命中 秘密出口数据"),
        "实际: {joined}"
    );
    assert!(joined.contains("浮空城学者"), "应含角色描述: {joined}");
    assert!(
        joined.contains("深度零强提醒"),
        "应含 ABSOLUTE 深度注入: {joined}"
    );
    assert!(
        joined.contains("作者注：保持轻快节奏"),
        "应含作者注: {joined}"
    );
    let last = messages.last().unwrap();
    assert_eq!(last["role"], json!("assistant"));
    assert_eq!(last["content"], json!("（艾莉丝微微一笑）"));

    // 5. MVU JSON5 + STscript 协同验真(RFC 6902 add 设值 + delta 数值增量)
    let (_, ops) = parse_update_variable(
        "剧情<VariableUpdate><json_patch>\n// 新增并增量\n[{ op: 'add', path: '/好感度', value: 15, }, { op: 'delta', path: '/好感度', value: 5, }]\n</json_patch></VariableUpdate>",
    );
    let mut mvu = AssistantVars::new();
    mvu.apply_patches(&ops).unwrap();
    assert_eq!(mvu.get_value("好感度"), Some(&json!(20.0)));

    let slash = SlashRegistry::new();
    let mut sv = ScopeVars::new();
    let script_out = slash
        .execute(
            "/let sum 0 | /times 4 {: /addvar key=sum {{timesIndex}} :} | /getvar sum",
            &mut sv,
        )
        .unwrap();
    assert_eq!(script_out, "6");
}
