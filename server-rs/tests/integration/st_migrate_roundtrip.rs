// SillyTavern 一键扫描/迁入（本地目录 + 官方备份 ZIP）与 7 类原生双向导出集成测试
use std::fs;
use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::common::send_json;

/// 构造最小有效 V2/V3 双写 PNG 角色卡
fn make_st_png_card(name: &str, desc: &str) -> Vec<u8> {
    let card = json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": name,
            "description": desc,
            "personality": "冷静敏锐",
            "scenario": "银白图书馆",
            "first_mes": "你好，{{user}}。",
            "mes_example": "<START>\n{{user}}: 你好\n{{char}}: 你好。",
            "alternate_greetings": ["欢迎回来，{{user}}。"]
        }
    });
    mori_server::parsing::card_containers::embed_card_in_png(None, &card).unwrap()
}

fn seed_st_root(root: &Path) {
    let user_dir = root.join("data").join("default-user");
    for sub in [
        "characters",
        "chats/Seraphina",
        "worlds",
        "OpenAI Settings",
        "QuickReplies",
        "backups",
    ] {
        fs::create_dir_all(user_dir.join(sub)).unwrap();
    }

    // 1. 角色卡 PNG
    fs::write(
        user_dir.join("characters").join("Seraphina.png"),
        make_st_png_card("Seraphina", "星海图书管理员"),
    )
    .unwrap();

    // 2. 世界书（一张绑定角色，一张非全局）
    fs::write(
        user_dir.join("worlds").join("StarLore.json"),
        serde_json::to_vec_pretty(&json!({
            "entries": {
                "0": {
                    "uid": 0,
                    "key": ["星海", "图书馆"],
                    "comment": "星海设定",
                    "content": "星海图书馆悬浮于时隙之中。",
                    "constant": true,
                    "disable": false,
                    "position": 0,
                    "order": 100
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    // 3. 聊天记录 .jsonl（含 swipes / swipe_id / extra / chat_metadata）
    let chat_lines = [
        json!({
            "user_name": "千夏",
            "character_name": "Seraphina",
            "create_date": "2026-12-06@10h00m00s",
            "chat_metadata": { "note_prompt": "保持诗意", "note_depth": 2 }
        })
        .to_string(),
        json!({
            "name": "千夏",
            "is_user": true,
            "is_system": false,
            "send_date": "2026-12-06T10:01:00Z",
            "mes": "早安，塞拉菲娜。"
        })
        .to_string(),
        json!({
            "name": "Seraphina",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-12-06T10:02:00Z",
            "mes": "第二版问候。",
            "swipe_id": 1,
            "swipes": ["第一版问候。", "第二版问候。"],
            "extra": { "token_count": 12 }
        })
        .to_string(),
    ]
    .join("\n");
    fs::write(
        user_dir
            .join("chats")
            .join("Seraphina")
            .join("2026-12-06@10h00m.jsonl"),
        chat_lines,
    )
    .unwrap();

    // 4. 预设：1 份有效 Chat Completion + 1 份非 CC 干扰项
    fs::write(
        user_dir.join("OpenAI Settings").join("StarPreset.json"),
        serde_json::to_vec_pretty(&json!({
            "temperature": 0.9,
            "top_p": 0.95,
            "openai_max_tokens": 1024,
            "prompts": [
                { "identifier": "main", "name": "Main", "role": "system", "content": "星海主指令", "system_prompt": true },
                { "identifier": "chatHistory", "name": "Chat History", "marker": true }
            ],
            "prompt_order": [
                { "character_id": 100001, "order": [
                    { "identifier": "main", "enabled": true },
                    { "identifier": "chatHistory", "enabled": true }
                ] }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        user_dir.join("OpenAI Settings").join("TextCompOnly.json"),
        serde_json::to_vec_pretty(&json!({ "temp": 0.7, "rep_pen": 1.1 })).unwrap(),
    )
    .unwrap();

    // 5. 快速回复 QR v2
    fs::write(
        user_dir.join("QuickReplies").join("DefaultQR.json"),
        serde_json::to_vec_pretty(&json!({
            "version": 2,
            "name": "DefaultQR",
            "qrList": [
                { "id": 1, "label": "继续", "title": "继续推进", "message": "请继续描写后续剧情。", "isHidden": false }
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    // 6. settings.json（世界书绑定 + 全局正则 + Persona + 幽灵空键）
    fs::write(
        user_dir.join("settings.json"),
        serde_json::to_vec_pretty(&json!({
            "world_info": {
                "charLore": [{ "name": "Seraphina", "extraBooks": ["StarLore"] }],
                "globalSelect": []
            },
            "extension_settings": {
                "regex": [
                    {
                        "id": "st-reg-1",
                        "scriptName": "清理状态标签",
                        "findRegex": "/<status>[\\s\\S]*?<\\/status>/gi",
                        "replaceString": "",
                        "placement": [2],
                        "disabled": false,
                        "markdownOnly": true,
                        "promptOnly": false
                    }
                ]
            },
            "power_user": {
                "personas": {
                    "qianxia.png": "千夏",
                    "user-default.png": ""
                },
                "persona_descriptions": {
                    "qianxia.png": {
                        "description": "穿越星海的旅人",
                        "connections": [{ "type": "character", "id": "Seraphina.png" }]
                    },
                    "user-default.png": { "description": "" }
                },
                "default_persona": "qianxia.png"
            }
        }))
        .unwrap(),
    )
    .unwrap();

    // 7. 安全诱饵与噪音文件（必须被硬拦截/跳过）
    fs::write(
        user_dir.join("secrets.json"),
        r#"{"api_key_openai":"sk-DO-NOT-READ-EVER"}"#,
    )
    .unwrap();
    fs::write(
        user_dir.join("backups").join("chat_auto_backup.jsonl"),
        r#"{"user_name":"x","character_name":"Seraphina"}"#,
    )
    .unwrap();
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// 纯 Rust 构造标准 STORE(method=0) ZIP，零额外依赖
fn zip_dir_to_bytes(root: &Path) -> Vec<u8> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    fn walk(base: &Path, cur: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for ent in fs::read_dir(cur).unwrap().flatten() {
            let p = ent.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, fs::read(&p).unwrap()));
            }
        }
    }
    walk(root, root, &mut entries);

    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in &entries {
        let offset = out.len() as u32;
        let name_b = name.as_bytes();
        let c = crc32(data);
        let len = data.len() as u32;

        // Local File Header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&c.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);

        // Central Directory Header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&c.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    // End of Central Directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_multipart_zip(zip_bytes: &[u8], options_json: Option<&str>) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(opts) = options_json {
        body.extend_from_slice(
            b"--STBOUND\r\nContent-Disposition: form-data; name=\"options\"\r\nContent-Type: application/json\r\n\r\n",
        );
        body.extend_from_slice(opts.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(
        b"--STBOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"default-user-2026.zip\"\r\nContent-Type: application/zip\r\n\r\n",
    );
    body.extend_from_slice(zip_bytes);
    body.extend_from_slice(b"\r\n--STBOUND--\r\n");
    body
}

async fn get_bytes(app: &axum::Router, uri: &str) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, bytes)
}

#[tokio::test]
async fn st_migrate_local_zip_and_7_category_native_exports() {
    // 独立隔离 app + 临时数据目录，不污染其它并行集成测试共享的全局 test_app()
    let app = mori_server::build_test_app().expect("构建隔离测试应用失败");
    let tmp = std::env::temp_dir().join(format!(
        "kedai-st-migrate-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    seed_st_root(&tmp);

    // 1. 只读扫描本地目录
    let (status, scan_res) = send_json(
        &app,
        "POST",
        "/api/st-migrate/scan",
        json!({ "path": tmp.to_string_lossy() }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "scan failed: {scan_res}");
    let scan = &scan_res["scan"];
    assert_eq!(scan["active_user"], "default-user");
    assert_eq!(scan["characters"]["count"], 1);
    assert_eq!(scan["chats"]["count"], 1);
    assert_eq!(scan["worldbooks"]["count"], 1);
    assert_eq!(scan["presets"]["count"], 1);
    assert_eq!(scan["regex_scripts"]["count"], 1);
    assert_eq!(scan["quick_replies"]["count"], 1);
    assert_eq!(scan["personas"]["count"], 1);
    assert_eq!(scan["skipped_secrets"], true);
    assert_eq!(scan["skipped_backups"], 1);

    // 2. 执行本地目录 7 类一键迁入
    let (status, imp_res) = send_json(
        &app,
        "POST",
        "/api/st-migrate/import",
        json!({ "path": tmp.to_string_lossy() }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "import failed: {imp_res}");
    let rep = &imp_res["report"];
    assert_eq!(rep["characters"]["imported"], 1);
    assert_eq!(rep["worldbooks"]["imported"], 1);
    assert_eq!(rep["chats"]["imported"], 1);
    assert_eq!(rep["presets"]["imported"], 1);
    assert_eq!(rep["regex_scripts"]["imported"], 1);
    assert_eq!(rep["quick_replies"]["imported"], 1);
    assert_eq!(rep["personas"]["imported"], 1);

    // 2b. 验证绑定关系与 swipes 完整落地
    let (_, chars_raw) = get_bytes(&app, "/api/characters").await;
    let chars_json: Value = serde_json::from_slice(&chars_raw).unwrap();
    let seraphina = chars_json["characters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["chara_name"] == "Seraphina")
        .expect("Seraphina character must exist");
    let char_id = seraphina["id"].as_str().unwrap().to_string();

    let (_, wbs_raw) = get_bytes(&app, "/api/world-books").await;
    let wbs_json: Value = serde_json::from_slice(&wbs_raw).unwrap();
    let star_lore = wbs_json["world_books"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"] == "StarLore")
        .expect("StarLore worldbook must exist");
    assert_eq!(
        star_lore["character_id"].as_str(),
        Some(char_id.as_str()),
        "charLore 绑定未还原"
    );
    let wb_id = star_lore["id"].as_str().unwrap().to_string();

    let (_, persona_raw) = get_bytes(&app, "/api/user-persona").await;
    let persona_json: Value = serde_json::from_slice(&persona_raw).unwrap();
    assert_eq!(persona_json["config"]["enabled"], true);
    assert!(
        persona_json["config"]["character_bindings"]
            .get(&char_id)
            .is_some(),
        "Persona 角色锁未还原"
    );

    // 3. 验证 ZIP 扫描（同目录打成官方备份 ZIP，验证跳过 secrets & backups 且冲突检测生效）
    let zip_bytes = zip_dir_to_bytes(&tmp.join("data").join("default-user"));
    let mp = build_multipart_zip(&zip_bytes, None);
    let req = Request::builder()
        .method("POST")
        .uri("/api/st-migrate/scan-zip")
        .header("content-type", "multipart/form-data; boundary=STBOUND")
        .body(Body::from(mp))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let zip_scan: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(zip_scan["scan"]["skipped_secrets"], true);
    assert_eq!(zip_scan["scan"]["skipped_backups"], 1);
    assert_eq!(zip_scan["scan"]["characters"]["conflicts"], 1);
    assert_eq!(zip_scan["scan"]["worldbooks"]["conflicts"], 1);

    // 4. 验证全部 7 类 ST 原生导出端点
    // 4.1 角色卡 PNG V2/V3
    let (st, png_bytes) = get_bytes(&app, &format!("/api/characters/{char_id}/export")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    // 4.2 聊天 .jsonl
    let (_, sess_raw) =
        get_bytes(&app, &format!("/api/chat/sessions?character_id={char_id}")).await;
    let sess_json: Value = serde_json::from_slice(&sess_raw).unwrap();
    let sid = sess_json["sessions"][0]["id"].as_str().unwrap();
    let (st, jsonl_bytes) =
        get_bytes(&app, &format!("/api/export/chat/jsonl?session_id={sid}")).await;
    assert_eq!(st, StatusCode::OK);
    let jsonl_text = String::from_utf8(jsonl_bytes).unwrap();
    assert!(jsonl_text.contains("第一版问候"));
    assert!(jsonl_text.contains("第二版问候"));

    // 4.3 世界书 ST JSON
    let (st, wb_exp) = get_bytes(&app, &format!("/api/world-books/{wb_id}/export")).await;
    assert_eq!(st, StatusCode::OK);
    let wb_exp_json: Value = serde_json::from_slice(&wb_exp).unwrap();
    assert!(wb_exp_json["entries"]["0"]["content"]
        .as_str()
        .unwrap()
        .contains("星海图书馆"));

    // 4.4 ST 原生预设 JSON
    let (_, presets_raw) = get_bytes(&app, "/api/presets").await;
    let presets_json: Value = serde_json::from_slice(&presets_raw).unwrap();
    let preset_id = presets_json["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "StarPreset")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let (st, preset_exp) = get_bytes(&app, &format!("/api/presets/{preset_id}/export")).await;
    assert_eq!(st, StatusCode::OK);
    let preset_exp_json: Value = serde_json::from_slice(&preset_exp).unwrap();
    assert_eq!(preset_exp_json["prompt_order"][0]["character_id"], 100001);
    assert!(preset_exp_json["prompts"].is_array());

    // 4.5 ST 原生正则 JSON
    let (st, reg_exp) = get_bytes(&app, "/api/regex-scripts/export").await;
    assert_eq!(st, StatusCode::OK);
    let reg_exp_json: Value = serde_json::from_slice(&reg_exp).unwrap();
    assert!(reg_exp_json
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["scriptName"] == "清理状态标签"));

    // 4.6 ST QuickReplies v2 JSON
    let (st, qr_exp) = get_bytes(&app, "/api/quick-replies/export").await;
    assert_eq!(st, StatusCode::OK);
    let qr_exp_json: Value = serde_json::from_slice(&qr_exp).unwrap();
    assert_eq!(qr_exp_json["version"], 2);
    assert!(qr_exp_json["qrList"]
        .as_array()
        .unwrap()
        .iter()
        .any(|q| q["title"] == "继续推进"));

    // 4.7 ST Persona 导出 & 独立导入
    let (st, per_exp) = get_bytes(&app, "/api/user-persona/export").await;
    assert_eq!(st, StatusCode::OK);
    let per_text = String::from_utf8(per_exp).unwrap();
    assert!(!per_text.contains("user-default.png"));
    assert!(per_text.contains("千夏"));

    let (st, per_imp) = send_json(
        &app,
        "POST",
        "/api/user-persona/import",
        json!({
            "personas": { "traveler.png": "异界旅人" },
            "persona_descriptions": { "traveler.png": { "description": "独立导入面具" } },
            "default_persona": "traveler.png"
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "persona import failed: {per_imp}");
    assert_eq!(per_imp["imported"], 1);

    let _ = fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn st_migrate_chunked_streaming_zip_and_local_zip_path() {
    let tmp = std::env::temp_dir().join(format!(
        "kedai-st-stream-zip-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let isolated_data = tmp.join("mori-data");
    fs::create_dir_all(&isolated_data).unwrap();
    mori_server::enable_test_mode();
    let mut cfg = mori_server::config::AppConfig::from_env();
    cfg.connector = "mock".into();
    cfg.data_dir = isolated_data.clone();
    cfg.auth_required = false;
    let state = mori_server::api::app_state::AppState::new(cfg).expect("构建隔离 AppState 失败");
    let app = mori_server::api::build_router(state);
    seed_st_root(&tmp);
    let zip_bytes = zip_dir_to_bytes(&tmp.join("data").join("default-user"));
    let local_zip = tmp.join("sillydroid-2gb-sim.zip");
    fs::write(&local_zip, &zip_bytes).unwrap();

    // 1. 本机 .zip 路径免拷贝直读流式扫描
    let (status, local_zip_scan) = send_json(
        &app,
        "POST",
        "/api/st-migrate/scan",
        json!({ "path": local_zip.to_string_lossy() }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "local zip scan failed: {local_zip_scan}"
    );
    assert_eq!(local_zip_scan["scan"]["characters"]["count"], 1);
    assert_eq!(local_zip_scan["scan"]["chats"]["count"], 1);
    assert_eq!(local_zip_scan["scan"]["skipped_secrets"], true);
    assert_eq!(local_zip_scan["scan"]["skipped_backups"], 1);

    // 2. 分片流式上传（3 片）-> scan-uploaded -> import-uploaded -> 自动回收临时文件
    let (st, init_res) = send_json(
        &app,
        "POST",
        "/api/st-migrate/upload/init",
        json!({ "filename": "sillydroid-2gb-sim.zip", "total_bytes": zip_bytes.len() }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "upload init failed: {init_res}");
    let upload_id = init_res["upload_id"].as_str().unwrap().to_string();

    let chunk_size = (zip_bytes.len() / 3).max(1);
    for slice in zip_bytes.chunks(chunk_size) {
        let req = Request::builder()
            .method("POST")
            .uri(format!("/api/st-migrate/upload/{upload_id}/chunk"))
            .header("content-type", "application/octet-stream")
            .body(Body::from(slice.to_vec()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let (st, scan_res) = send_json(
        &app,
        "POST",
        "/api/st-migrate/scan-uploaded",
        json!({ "upload_id": upload_id, "filename": "sillydroid-2gb-sim.zip" }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "scan-uploaded failed: {scan_res}");
    assert_eq!(scan_res["scan"]["characters"]["count"], 1);
    assert_eq!(scan_res["scan"]["worldbooks"]["count"], 1);
    assert_eq!(scan_res["scan"]["chats"]["count"], 1);
    assert_eq!(scan_res["scan"]["presets"]["count"], 1);
    assert_eq!(scan_res["scan"]["regex_scripts"]["count"], 1);
    assert_eq!(scan_res["scan"]["quick_replies"]["count"], 1);
    assert_eq!(scan_res["scan"]["personas"]["count"], 1);
    assert_eq!(scan_res["scan"]["skipped_secrets"], true);
    assert_eq!(scan_res["scan"]["skipped_backups"], 1);

    let (st, imp_res) = send_json(
        &app,
        "POST",
        "/api/st-migrate/import-uploaded",
        json!({ "upload_id": upload_id, "filename": "sillydroid-2gb-sim.zip" }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "import-uploaded failed: {imp_res}");
    let rep = &imp_res["report"];
    assert_eq!(rep["characters"]["imported"], 1);
    assert_eq!(rep["worldbooks"]["imported"], 1);
    assert_eq!(rep["chats"]["imported"], 1);
    assert_eq!(rep["presets"]["imported"], 1);
    assert_eq!(rep["regex_scripts"]["imported"], 1);
    assert_eq!(rep["quick_replies"]["imported"], 1);
    assert_eq!(rep["personas"]["imported"], 1);

    // 迁入完成后临时 ZIP 已自动释放，再次扫描应返回 400
    let (st_after, _) = send_json(
        &app,
        "POST",
        "/api/st-migrate/scan-uploaded",
        json!({ "upload_id": upload_id }),
    )
    .await;
    assert_eq!(st_after, StatusCode::BAD_REQUEST);

    let _ = fs::remove_dir_all(&tmp);
}
