// 全栈生图服务单元 + 本地 Mock HTTP Server 协议集成测试：
// 覆盖 5 大生图后端、ZIP/PNG 解析、3 大社区标签、@角色/#服装 DNA、密钥脱敏持久化、
// SFW/NSFW 分流、NAI V5 97 桶裁切与 Anlas 校验、ComfyUI 启发式节点绑定及画廊/HTML 导出。
use axum::extract::Query;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::sync::Arc;
use tokio::net::TcpListener;

use crate::models::db::Db;
mod gallery_move;
mod gallery_read;
use crate::services::image_gen::config::{
    CharacterDnaEntry, CharacterOutfit, ComfyNodeBindings, ComfyWorkflowTemplate, ImageGenConfig,
    ImageGenProfile, ImageProviderKind, TagRulesConfig, API_KEY_MASK,
};
use crate::services::image_gen::nai_advanced::{
    center_crop_to_nai_bucket, estimate_anlas, parse_naiv4vibe_json,
    validate_nai_vibe_ref_exclusivity,
};
use crate::services::image_gen::prompt_director::heuristic_bind_comfy;
use crate::services::image_gen::route_policy::decide_profile;
use crate::services::image_gen::tags::{
    compose_final_prompt, extract_inline_tags, strip_image_tags_for_context,
};
use crate::services::image_gen::zip_extract::{
    extract_comfy_prompt_from_png, extract_first_image_from_zip_or_raw,
};
use crate::services::image_gen::{DirectGenerateInput, GenerateMessageInput, ImageGenService};
use crate::services::image_service::ImageService;
use crate::services::session_service::SessionService;

fn sample_png_bytes(w: u32, h: u32) -> Vec<u8> {
    let img = RgbaImage::from_pixel(w, h, Rgba([120, 160, 220, 255]));
    let mut buf = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .unwrap();
    buf
}

fn build_zip_with_single_file(name: &str, content: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(content).unwrap();
    let compressed = encoder.finish().unwrap();

    let mut out = Vec::new();
    let local_offset = 0u32;
    // Local File Header
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // version
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&8u16.to_le_bytes()); // method = DEFLATE
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // crc placeholder
    out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&compressed);

    let cd_offset = out.len() as u32;
    // Central Directory Header
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&local_offset.to_le_bytes());
    out.extend_from_slice(name.as_bytes());

    let cd_size = out.len() as u32 - cd_offset;
    // EOCD
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn inject_png_text_chunk(png: &[u8], key: &str, value: &str) -> Vec<u8> {
    // 插入 tEXt chunk 到 IEND 之前（最后 12 字节为 IEND）
    let mut out = png[..png.len() - 12].to_vec();
    let mut payload = Vec::new();
    payload.extend_from_slice(key.as_bytes());
    payload.push(0);
    payload.extend_from_slice(value.as_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(b"tEXt");
    out.extend_from_slice(&payload);
    out.extend_from_slice(&0u32.to_be_bytes()); // CRC placeholder
    out.extend_from_slice(&png[png.len() - 12..]);
    out
}

struct TempTestDir(std::path::PathBuf);

impl TempTestDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("kedai-imggen-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_service() -> (TempTestDir, ImageGenService, Arc<SessionService>, String) {
    let dir = TempTestDir::new();
    let db = Arc::new(Db::open(&dir.path().join("kedai.db"), dir.path()).unwrap());
    let chars = crate::services::character_service::CharacterService::new(
        db.clone(),
        dir.path().to_path_buf(),
    );
    chars.seed_default_character();
    let char_id = chars.list()[0].id.clone();
    let images = Arc::new(ImageService::new(dir.path().to_path_buf()));
    let sessions = Arc::new(SessionService::new(db));
    let svc = ImageGenService::new(dir.path().to_path_buf(), images, sessions.clone());
    (dir, svc, sessions, char_id)
}

#[test]
fn gallery_separates_private_files_and_recovers_a_detached_picture() -> Result<(), String> {
    let (_dir, svc, sessions, cid) = temp_service();
    let session = sessions.create(&cid, None)?;
    let msg = sessions.add_message(&session.id, "assistant", "雨夜", json!({}))?;
    let png = sample_png_bytes(8, 8);
    let private = svc
        .images
        .save("mori-art-portrait.png", "image/png", &png)?;
    let free = svc.images.save_generated("image/png", &png)?;
    let gallery = svc.list_gallery(None, None, None, 10);
    assert_eq!(gallery.len(), 1);
    assert_eq!(gallery[0].item.id, free.id);
    let mut item = gallery[0].item.clone();
    item.id = svc.images.save("illust", "image/png", &png)?.id;
    let target = super::MessageTarget {
        session_id: session.id.clone(),
        message_id: msg.id,
        created_at: msg.created_at.clone(),
        content_digest: super::message_digest(&msg),
        slot_id: "rain".into(),
        swipe_index: 0,
        anchor_text: None,
        position: "bottom".into(),
    };
    svc.append_item_to_message(&target, &item)?;
    let (history, total) = svc.local_history(0, 10)?;
    assert_eq!(total, 1);
    assert_eq!(history[0].item.id, private.id);
    assert!(svc.local_history(1, 1)?.0.is_empty());

    let update = || sessions.get_message(&session.id, msg.id).ok_or("消息缺失");
    let old = update()?.extra["generated_images"].clone();
    sessions
        .merge_message_extra(&session.id, msg.id, json!({"swipe_id":1,"other":3}))
        .ok_or("切换分支失败")?;
    item.id = svc.images.save("inpaint", "image/png", &png)?.id;
    let failure = svc
        .append_item_to_message(&target, &item)
        .err()
        .ok_or("错误分支不能挂图")?;
    let saved = format!("mori-art-{}", item.id);
    assert!(failure.contains(&saved));
    assert!(svc
        .list_gallery(None, None, None, 10)
        .iter()
        .any(|v| v.item.id == saved));
    assert_eq!(update()?.extra["generated_images"], old);
    assert_eq!(update()?.extra["other"], 3);
    assert_eq!(svc.local_history(0, 10)?.1, 1);
    Ok(())
}

#[tokio::test]
async fn spend_requires_manual_approval_for_assistant_tools() {
    let (_dir, svc, _, _) = temp_service();
    let mut cfg = svc.get_config();
    cfg.display.confirm_anlas_spend = true;
    let profile = cfg
        .profiles
        .iter_mut()
        .find(|p| p.provider == ImageProviderKind::Novelai)
        .unwrap();
    profile.steps = 40;
    profile.base_url = "http://127.0.0.1:1".into();
    let input: DirectGenerateInput = serde_json::from_value(json!({
        "prompt": "sky", "profile_id": profile.id
    }))
    .unwrap();
    svc.update_config(cfg).unwrap();
    let reason = svc.generate_direct(input).await.unwrap_err();
    assert!(reason.contains("工作台"));
    assert!(!reason.contains("ANLAS_CONFIRM_REQUIRED"));
}

#[test]
fn explicit_missing_profile_cannot_use_active_engine() {
    let cfg = ImageGenConfig::default();
    assert!(cfg.active_profile().is_some());
    assert!(decide_profile(&cfg, Some("missing"), None, "sky").is_err());
}

#[test]
fn missing_route_must_not_send_to_another_engine() {
    let mut cfg = ImageGenConfig::default();
    cfg.routing.enabled = true;
    cfg.routing.sfw_profile_id = "gone".into();
    cfg.routing.nsfw_profile_id = "gone".into();
    for rating in ["sfw", "nsfw"] {
        assert!(decide_profile(&cfg, None, Some(rating), "example").is_err());
    }
    cfg.routing.sfw_profile_id.clear();
    assert!(decide_profile(&cfg, None, Some("sfw"), "example").is_ok());
}

#[tokio::test]
async fn inpaint_requires_the_selected_engine() {
    let (_dir, svc, _, _) = temp_service();
    let input = serde_json::from_value(json!({
        "session_id":"example", "message_id":1, "slot_id":"scene", "source_image_id":"sample",
        "mask_base64":"", "prompt":"sky", "profile_id":"gone"
    }))
    .unwrap();
    assert!(svc
        .inpaint_slot(input)
        .await
        .unwrap_err()
        .contains("已不存在"));
}

#[tokio::test]
async fn spend_zero_estimate_does_not_establish_free_subscription() {
    let (_dir, svc, _, _) = temp_service();
    let mut cfg = svc.get_config();
    cfg.display.confirm_anlas_spend = true;
    let profile = cfg
        .profiles
        .iter_mut()
        .find(|p| p.provider == ImageProviderKind::Novelai)
        .unwrap();
    profile.base_url = "http://127.0.0.1:1".into();
    profile.steps = 24;
    profile.nai_smea = false;
    profile.nai_smea_dyn = false;
    profile.resolution_preset = "custom".into();
    profile.width = 512;
    profile.height = 512;
    let input: DirectGenerateInput = serde_json::from_value(json!({
        "prompt":"cloud", "profile_id":profile.id
    }))
    .unwrap();
    assert!(!estimate_anlas(profile, 512, 512, 0, 0, false).requires_confirmation);
    svc.update_config(cfg).unwrap();
    let error = svc.generate_direct_for_ui(input.clone()).await.unwrap_err();
    let super::GenerationError::Confirmation { id, estimate } = error else {
        panic!("未核实套餐的零估算也必须取得本次确认");
    };
    assert_eq!(estimate.estimated_anlas, 0);
    assert!(estimate.requires_confirmation);
    assert!(svc.decide_direct(&id, false).await.unwrap().is_none());
    let reason = svc.generate_direct(input).await.unwrap_err();
    assert!(reason.contains("生图工作台"));
}

#[tokio::test]
async fn spend_prepare_cancel_approve_and_replay_are_bound_to_the_original_image() {
    use super::GenerationError;
    use std::sync::Mutex;

    let png = sample_png_bytes(32, 32);
    let zip = build_zip_with_single_file("sample.png", &png);
    let sent = Arc::new(Mutex::new(Vec::new()));
    let observed = sent.clone();
    let app = Router::new().route(
        "/ai/generate-image",
        post(move |Json(body): Json<Value>| {
            let zip = zip.clone();
            observed.lock().unwrap().push(body);
            async move { (StatusCode::OK, zip) }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (_dir, svc, sessions, cid) = temp_service();
    let reference = svc.images.save("sample", "image/png", &png).unwrap();
    let mut cfg = svc.get_config();
    cfg.enabled = true;
    cfg.display.confirm_anlas_spend = true;
    let profile = cfg
        .profiles
        .iter_mut()
        .find(|p| p.provider == ImageProviderKind::Novelai)
        .unwrap();
    profile.steps = 40;
    profile.nai_smea = false;
    profile.nai_smea_dyn = false;
    profile.resolution_preset = "custom".into();
    profile.width = 4096;
    profile.height = 512;
    profile.base_url = base;
    profile.api_key = uuid::Uuid::new_v4().to_string();
    cfg.active_profile_id = profile.id.clone();
    cfg.nai_references = serde_json::from_value(json!([
        { "id":"one", "name":"测试", "enabled":true, "image_id":reference.id },
        { "id":"missing", "name":"不存在", "enabled":true, "image_id":"missing.png" }
    ]))
    .unwrap();
    svc.update_config(cfg).unwrap();

    let input = |ignore: bool| -> DirectGenerateInput {
        serde_json::from_value(json!({
            "prompt":"sky", "seed":42, "ignore_references":ignore, "confirmed_spend":true
        }))
        .unwrap()
    };
    let quote = |err: GenerationError, expected: u32| match err {
        GenerationError::Confirmation { id, estimate } => {
            assert_eq!(estimate.estimated_anlas, expected);
            id
        }
        GenerationError::ImageConfirmation { .. } | GenerationError::Failed(_) => {
            panic!("应该先返回扣费估算")
        }
    };
    // 实际请求按引擎限制缩至 2048 × 512，只有步数预计产生 6 点消耗。
    let cancelled = quote(
        svc.generate_direct_for_ui(input(true)).await.unwrap_err(),
        6,
    );
    assert!(svc
        .decide_direct(&cancelled, false)
        .await
        .unwrap()
        .is_none());
    assert!(svc.decide_direct(&cancelled, true).await.is_err());
    let stale = quote(
        svc.generate_direct_for_ui(input(false)).await.unwrap_err(),
        11,
    );
    svc.update_config(svc.get_config()).unwrap();
    assert!(svc.decide_direct(&stale, true).await.is_err());
    assert!(sent.lock().unwrap().is_empty());

    // 已同意扣费但仍在排队时，取消也必须阻止外部请求。
    let sem = svc.current_semaphore();
    let all = sem.available_permits() as u32;
    let permits = sem.acquire_many_owned(all).await.unwrap();
    let mut queued = input(true);
    queued.job_id = Some("queued".into());
    let id = quote(svc.generate_direct_for_ui(queued).await.unwrap_err(), 6);
    let response = svc.decide_direct(&id, true);
    tokio::pin!(response);
    tokio::select! {
        biased;
        _ = &mut response => panic!("排队期间不应完成"),
        _ = tokio::task::yield_now() => {}
    }
    assert!(svc.cancel_job("queued"));
    drop(permits);
    assert!(response.await.is_err());
    assert!(sent.lock().unwrap().is_empty());

    let id = quote(
        svc.generate_direct_for_ui(input(true)).await.unwrap_err(),
        6,
    );
    let (a, b) = tokio::join!(svc.decide_direct(&id, true), svc.decide_direct(&id, true));
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    {
        let calls = sent.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["parameters"]["width"], 2048);
        assert_eq!(calls[0]["parameters"]["seed"], 42);
        assert!(calls[0]["parameters"]
            .get("director_reference_images")
            .is_none());
    }

    let session = sessions.create(&cid, Some("示例")).unwrap();
    let msg = sessions
        .add_message(&session.id, "assistant", "示例", json!({}))
        .unwrap();
    let prepare = || -> GenerateMessageInput {
        serde_json::from_value(json!({
            "session_id":session.id, "message_id":msg.id, "slot_id":"scene",
            "prompt_override":"painted sky", "seed_override":43, "style_id_override":"style-none",
            "job_id":"demo-message"
        }))
        .unwrap()
    };
    let wrong_kind = quote(
        svc.generate_for_message(prepare(), None).await.unwrap_err(),
        11,
    );
    assert!(svc.decide_direct(&wrong_kind, true).await.is_err());
    let cancelled = quote(
        svc.generate_for_message(prepare(), None).await.unwrap_err(),
        11,
    );
    assert!(svc.cancel_job("demo-message"));
    assert!(svc.decide_message(&cancelled, true).await.is_err());
    let id = quote(
        svc.generate_for_message(prepare(), None).await.unwrap_err(),
        11,
    );
    let result = svc.decide_message(&id, true).await.unwrap().unwrap();
    assert_eq!(result.slot_id, "scene");
    assert_eq!(result.slots.len(), 1);
    assert!(result.item.prompt.contains("painted sky"));
    assert!(svc.decide_message(&id, true).await.is_err());
    let removed = quote(
        svc.generate_for_message(prepare(), None).await.unwrap_err(),
        11,
    );
    assert!(sessions.delete_message(&session.id, msg.id));
    assert!(svc.decide_message(&removed, true).await.is_err());
    assert_eq!(sent.lock().unwrap().len(), 2);
    server.abort();
}

#[test]
fn parses_three_community_tags_and_strips_for_context() {
    let rules = TagRulesConfig::default();
    let msg = "夜雨落下。\n<images>rainy street, neon umbrella</images>\n\
               接着转身。\nimage###silver hair girl|bad hands###\n\
               最后回眸。[ILLUST: 窗边少女看着远方 | 1girl, window, looking afar]";
    let hits = extract_inline_tags(msg, &rules);
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0].kind, "images");
    assert_eq!(hits[1].kind, "starlight");
    assert_eq!(hits[1].negative, "bad hands");
    assert_eq!(hits[2].kind, "illust");
    assert_eq!(
        hits[2].resolve_prompt(&ImageProviderKind::OpenaiCompat, "auto"),
        "窗边少女看着远方"
    );
    assert_eq!(
        hits[2].resolve_prompt(&ImageProviderKind::Novelai, "auto"),
        "1girl, window, looking afar"
    );

    let stripped = strip_image_tags_for_context(msg, &rules);
    assert!(!stripped.contains("<images>"));
    assert!(!stripped.contains("image###"));
    assert!(!stripped.contains("[ILLUST"));
    assert!(stripped.contains("夜雨落下。"));
}

#[test]
fn expands_character_dna_and_composes_style() {
    let dna = vec![CharacterDnaEntry {
        id: "d1".into(),
        name: "千夏".into(),
        aliases: vec!["小夏".into()],
        character_id: String::new(),
        permanent_tags: "silver long hair, amber eyes".into(),
        outfits: vec![
            CharacterOutfit {
                name: "日常".into(),
                tags: "cream cardigan, pleated skirt".into(),
            },
            CharacterOutfit {
                name: "礼服".into(),
                tags: "crimson evening dress".into(),
            },
        ],
        active_outfit: "日常".into(),
    }];
    let cfg = ImageGenConfig::default();
    let (pos, neg) = compose_final_prompt(
        "@千夏 standing by the window, @小夏#礼服 smiling",
        "extra blur",
        cfg.active_style(),
        &dna,
        None,
    );
    assert!(pos.contains("silver long hair, amber eyes, cream cardigan, pleated skirt"));
    assert!(pos.contains("silver long hair, amber eyes, crimson evening dress"));
    assert!(pos.contains("masterpiece"));
    assert!(neg.contains("extra blur"));
}

#[test]
fn config_masks_and_preserves_encrypted_keys() {
    let (_dir, svc, _sessions, _cid) = temp_service();
    let mut cfg = svc.get_config();
    cfg.enabled = true;
    cfg.profiles[0].api_key = "sk-secret-key-999".into();
    let pub_view = svc.update_config(cfg).unwrap();
    assert_eq!(pub_view.profiles[0].api_key, API_KEY_MASK);
    assert!(pub_view.profiles[0].has_api_key);

    // 再次保存时前端原样回传掩码，后端应保留原密钥不丢失
    let mut second = pub_view.clone();
    second.profiles[0].name = "改名测试".into();
    svc.update_config(second).unwrap();
    assert_eq!(svc.get_config().profiles[0].api_key, "sk-secret-key-999");
}

#[test]
fn zip_and_png_comfy_metadata_extract_cleanly() {
    let png = sample_png_bytes(16, 16);
    let zip = build_zip_with_single_file("image_0.png", &png);
    let unzipped = extract_first_image_from_zip_or_raw(&zip).unwrap();
    assert_eq!(unzipped, png);

    let wf = r#"{"3":{"class_type":"KSampler","inputs":{"seed":42,"steps":20,"cfg":7,"positive":["6",0],"negative":["7",0]}},"6":{"class_type":"CLIPTextEncode","inputs":{"text":"cat"}},"7":{"class_type":"CLIPTextEncode","inputs":{"text":"blur"}}}"#;
    let png_with_wf = inject_png_text_chunk(&png, "prompt", wf);
    let extracted = extract_comfy_prompt_from_png(&png_with_wf).unwrap();
    assert_eq!(extracted, wf);

    let parsed: Value = serde_json::from_str(&extracted).unwrap();
    let bindings = heuristic_bind_comfy(parsed.as_object().unwrap());
    assert_eq!(bindings.positive_node, "6");
    assert_eq!(bindings.negative_node, "7");
    assert_eq!(bindings.seed_node, "3");
}

#[test]
fn nai_v5_bucket_crop_exclusivity_anlas_and_vibe_parse() {
    let png = sample_png_bytes(400, 200);
    let (b64, tw, th) = center_crop_to_nai_bucket(&png).unwrap();
    assert!(!b64.is_empty());
    assert!(tw > th); // 宽图落横向桶
    assert_eq!(tw % 64, 0);
    assert_eq!(th % 64, 0);

    assert!(validate_nai_vibe_ref_exclusivity("v4.5", 1, 1).is_err());
    assert!(validate_nai_vibe_ref_exclusivity("v5", 1, 1).is_ok());

    let profile = ImageGenProfile {
        provider: ImageProviderKind::Novelai,
        ..ImageGenProfile::default()
    };
    let est = estimate_anlas(&profile, 832, 1216, 0, 2, true);
    assert_eq!(est.estimated_anlas, 10);
    assert!(est.requires_confirmation);

    let vibe_json =
        r#"{"name":"水彩氛围","encodings":{"v4-5full":{"abc":{"encoding":"AAAA1234"}}}}"#;
    let items = parse_naiv4vibe_json(vibe_json, "fallback").unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].encoding, "AAAA1234");
}

#[test]
fn sfw_nsfw_route_policy_selects_expected_profile() {
    let mut cfg = ImageGenConfig::default();
    cfg.routing.enabled = true;
    cfg.routing.sfw_profile_id = "default-gemini".into();
    cfg.routing.nsfw_profile_id = "default-novelai".into();

    let (p_sfw, d_sfw) = decide_profile(&cfg, None, Some("sfw"), "sunny beach").unwrap();
    assert_eq!(p_sfw.id, "default-gemini");
    assert!(d_sfw.routed_by_policy);

    let (p_nsfw, d_nsfw) = decide_profile(&cfg, None, None, "explicit erotic scene").unwrap();
    assert_eq!(p_nsfw.id, "default-novelai");
    assert_eq!(d_nsfw.rating, "nsfw");
    assert!(d_nsfw.routed_by_policy);
}

#[tokio::test]
async fn mock_http_tests_cover_all_five_providers_and_gallery() {
    let png = sample_png_bytes(32, 32);
    let png_b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let nai_zip = build_zip_with_single_file("nai.png", &png);

    let png_b64_openai = png_b64.clone();
    let png_b64_gemini = png_b64.clone();
    let png_b64_sd = png_b64.clone();
    let png_comfy_view = png.clone();
    let nai_zip_clone = nai_zip.clone();

    let app = Router::new()
        // OpenAI /v1/images/generations
        .route(
            "/v1/images/generations",
            post(move || {
                let b64 = png_b64_openai.clone();
                async move { Json(json!({ "data": [{ "b64_json": b64 }] })) }
            }),
        )
        // OpenAI chat-image fallback endpoint
        .route(
            "/fallback/images/generations",
            post(|| async { (StatusCode::NOT_FOUND, "not supported") }),
        )
        .route(
            "/fallback/chat/completions",
            post(move || {
                let b64 = png_b64.clone();
                async move {
                    Json(json!({
                        "choices": [{ "message": { "content": format!("Here:\n![](data:image/png;base64,{b64})") } }]
                    }))
                }
            }),
        )
        // Gemini generateContent
        .route(
            "/v1beta/models/{model_action}",
            post(move || {
                let b64 = png_b64_gemini.clone();
                async move {
                    Json(json!({
                        "candidates": [{ "content": { "parts": [{ "inlineData": { "mimeType": "image/png", "data": b64 } }] } }]
                    }))
                }
            }),
        )
        // NovelAI /ai/generate-image
        .route(
            "/ai/generate-image",
            post(move || {
                let zip = nai_zip_clone.clone();
                async move { (StatusCode::OK, zip) }
            }),
        )
        // SD WebUI txt2img
        .route(
            "/sdapi/v1/txt2img",
            post(move || {
                let b64 = png_b64_sd.clone();
                async move { Json(json!({ "images": [b64], "info": "{\"seed\": 777}" })) }
            }),
        )
        // ComfyUI prompt / history / view
        .route(
            "/prompt",
            post(|| async { Json(json!({ "prompt_id": "job-comfy-1" })) }),
        )
        .route(
            "/history/{pid}",
            get(|| async {
                Json(json!({
                    "job-comfy-1": {
                        "status": { "status_str": "success" },
                        "outputs": { "9": { "images": [{ "filename": "out.png", "subfolder": "", "type": "output" }] } }
                    }
                }))
            }),
        )
        .route(
            "/view",
            get(move |_q: Query<HashMap<String, String>>| {
                let bytes = png_comfy_view.clone();
                async move { (StatusCode::OK, bytes) }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let (_dir, svc, sessions, cid) = temp_service();
    let mut cfg = svc.get_config();
    cfg.enabled = true;
    cfg.display.confirm_anlas_spend = false;
    cfg.comfy_workflows.push(ComfyWorkflowTemplate {
        id: "wf-1".into(),
        name: "Mock Comfy".into(),
        workflow_json: r#"{"6":{"class_type":"CLIPTextEncode","inputs":{"text":"{{prompt}}"}}}"#
            .into(),
        bindings: ComfyNodeBindings::default(),
    });
    for p in &mut cfg.profiles {
        match p.provider {
            ImageProviderKind::OpenaiCompat => p.base_url = format!("{base}/v1"),
            ImageProviderKind::GeminiNative => {
                p.base_url = base.clone();
                p.api_key = "test-gemini-key".into();
            }
            ImageProviderKind::Novelai => {
                p.base_url = base.clone();
                p.api_key = "test-nai-key".into();
            }
            ImageProviderKind::SdWebui => p.base_url = base.clone(),
            ImageProviderKind::Comfyui => {
                p.base_url = base.clone();
                p.comfy_workflow_id = "wf-1".into();
            }
        }
    }
    cfg.profiles.push(ImageGenProfile {
        id: "openai-fb".into(),
        name: "OpenAI Fallback".into(),
        provider: ImageProviderKind::OpenaiCompat,
        base_url: format!("{base}/fallback"),
        openai_fallback_chat: true,
        ..ImageGenProfile::default()
    });
    svc.update_config(cfg).unwrap();

    for pid in [
        "default-openai",
        "openai-fb",
        "default-gemini",
        "default-novelai",
        "default-sd",
        "default-comfy",
    ] {
        let res = svc
            .approved_test_direct(DirectGenerateInput {
                prompt: "moonlit lakeside".into(),
                negative_prompt: String::new(),
                aspect: "1:1".into(),
                profile_id: Some(pid.into()),
                style_id: None,
                seed: Some(12345),
                caption: Some("月夜湖畔".into()),
                confirmed_spend: true,
                job_id: None,
                ignore_references: false,
            })
            .await
            .unwrap_or_else(|e| panic!("provider {pid} failed: {e}"));
        assert_eq!(res.item.mime, "image/png");
        assert_eq!(res.item.width, 32);
    }

    // 测试消息挂载、版本切换、画廊与图文书页 HTML 导出
    let session = sessions.create(&cid, Some("雨夜章节")).unwrap();
    let msg = sessions
        .add_message(&session.id, "assistant", "窗外细雨绵绵。", json!({}))
        .unwrap();
    let g1 = svc
        .approved_test_message(
            GenerateMessageInput {
                session_id: session.id.clone(),
                message_id: msg.id,
                slot_id: None,
                swipe_index: Some(0),
                anchor_text: None,
                prompt_override: Some("rainy window".into()),
                negative_override: None,
                caption_override: Some("窗边细雨".into()),
                aspect_override: Some("2:3".into()),
                profile_id_override: Some("default-openai".into()),
                style_id_override: None,
                seed_override: Some(1),
                position: Some("inline".into()),
                confirmed_spend: true,
                job_id: None,
                character_context: None,
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(g1.slots.len(), 1);
    assert_eq!(g1.slots[0].items.len(), 1);

    let gallery = svc.list_gallery(Some(&session.id), None, None, 20);
    assert_eq!(gallery.len(), 1);
    assert_eq!(gallery[0].message_id, msg.id);

    let html = svc.export_illustrated_html(&session.id).unwrap();
    assert!(html.contains("雨夜章节"));
    assert!(html.contains("Fig. 01 · 窗边细雨"));
    assert!(html.contains("data:image/png;base64,"));
}

#[tokio::test]
async fn openai_edits_with_refs_and_429_does_not_fallback() {
    let png = sample_png_bytes(24, 24);
    let png_b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let b64_edit = png_b64.clone();
    let fallback_hit = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fb_flag = fallback_hit.clone();

    let app = Router::new()
        .route(
            "/v1/images/edits",
            post(move |Json(body): Json<Value>| {
                let b64 = b64_edit.clone();
                async move {
                    let prompt = body.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                    let imgs = body
                        .get("images")
                        .and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    assert!(prompt.contains("<image1>"));
                    assert_eq!(imgs, 1);
                    Json(json!({ "data": [{ "b64_json": b64 }] }))
                }
            }),
        )
        .route(
            "/ratelimit/images/generations",
            post(|| async { (StatusCode::TOO_MANY_REQUESTS, "rate limited") }),
        )
        .route(
            "/ratelimit/chat/completions",
            post(move || {
                let flag = fb_flag.clone();
                async move {
                    flag.store(true, std::sync::atomic::Ordering::SeqCst);
                    (StatusCode::OK, Json(json!({})))
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let (dir, svc, _sessions, _cid) = temp_service();
    let img_svc = ImageService::new(dir.path().to_path_buf());
    let ref_saved = img_svc.save("ref.png", "image/png", &png).unwrap();

    let mut cfg = svc.get_config();
    cfg.enabled = true;
    cfg.nai_references
        .push(crate::services::image_gen::config::NaiReferenceItem {
            id: "r1".into(),
            name: "角色立绘".into(),
            enabled: true,
            image_id: ref_saved.id,
            ref_type: "character".into(),
            strength: 0.8,
            prefer_same_outfit: true,
        });
    cfg.profiles[0].base_url = format!("{base}/v1");
    cfg.profiles[0].model = "image-edit-v1".into();
    cfg.profiles[0].openai_use_edits_with_refs = true;
    cfg.profiles[0].timeout_secs = 660;
    cfg.profiles.push(ImageGenProfile {
        id: "rl-test".into(),
        name: "RateLimit Test".into(),
        provider: ImageProviderKind::OpenaiCompat,
        base_url: format!("{base}/ratelimit"),
        openai_fallback_chat: true,
        ..ImageGenProfile::default()
    });
    svc.update_config(cfg).unwrap();

    let edit_res = svc
        .approved_test_direct(DirectGenerateInput {
            prompt: "smiling under sakura".into(),
            negative_prompt: String::new(),
            aspect: "1:1".into(),
            profile_id: Some("default-openai".into()),
            style_id: None,
            seed: Some(7),
            caption: None,
            confirmed_spend: true,
            job_id: None,
            ignore_references: false,
        })
        .await
        .unwrap();
    assert_eq!(edit_res.item.width, 24);

    let rl_err = svc
        .approved_test_direct(DirectGenerateInput {
            prompt: "test".into(),
            negative_prompt: String::new(),
            aspect: "1:1".into(),
            profile_id: Some("rl-test".into()),
            style_id: None,
            seed: Some(8),
            caption: None,
            confirmed_spend: true,
            job_id: None,
            ignore_references: false,
        })
        .await
        .unwrap_err();
    assert!(rl_err.contains("429"));
    assert!(!fallback_hit.load(std::sync::atomic::Ordering::SeqCst));
}

// 仅测试夹具模拟点击确认，仍走正式的单次消费和配置重验路径。
impl ImageGenService {
    async fn approved_test_direct(
        &self,
        input: DirectGenerateInput,
    ) -> Result<super::DirectGenerateResult, String> {
        let quote = self
            .generate_direct_for_ui(input)
            .await
            .expect_err("调度前必须确认");
        let id = match quote {
            super::GenerationError::ImageConfirmation { id, reason } => {
                if reason.contains("（ComfyUI）") {
                    assert!(reason.contains("1 次工作流提交，出图数量由工作流决定"));
                } else {
                    assert!(reason.contains("计划出图 1 张"));
                }
                id
            }
            super::GenerationError::Confirmation { id, .. } => id,
            super::GenerationError::Failed(message) => panic!("生成前确认失败 {message}"),
        };
        self.decide_direct(&id, true)
            .await?
            .ok_or_else(|| "未批准".into())
    }

    async fn approved_test_message(
        &self,
        input: GenerateMessageInput,
        connector: Option<crate::connectors::Connector>,
    ) -> Result<super::GenerateResult, String> {
        let quote = self
            .generate_for_message(input, connector)
            .await
            .expect_err("消息出图必须确认");
        let id = match quote {
            super::GenerationError::ImageConfirmation { id, .. }
            | super::GenerationError::Confirmation { id, .. } => id,
            super::GenerationError::Failed(message) => panic!("消息出图确认失败 {message}"),
        };
        self.decide_message(&id, true)
            .await?
            .ok_or_else(|| "未批准".into())
    }
}
