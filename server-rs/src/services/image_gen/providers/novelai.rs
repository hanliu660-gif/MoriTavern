// NovelAI 生图适配器（完整对齐官方 Web UI / SillyTavern / ComfyUI_NAIDGenerator 参数规范，支持 V3 / V4 / V4.5 / V5）：
//   - 智能归一化 Base URL：支持填根域名（如 https://gnai.rbq.my）或完整路径（.../ai/generate-image），绝不重复拼接
//   - POST {base}/ai/generate-image 返回 ZIP → 经 zip_extract (flate2) 原生解包
//   - V4 / V4.5 / V5 显式传递 deliberate_euler_ancestral_bug: false + prefer_brownian: true + autoSmea: false +
//     uncond_scale: 1.0 + v4_prompt / v4_negative_prompt，彻底避免 k_euler_ancestral 回退旧版 V3 噪声分布导致粉紫网格烧图
//   - 自定义/公益站节点 probe() 探测用户配置地址（绝不把第三方 Key 发往官方 api.novelai.net）
//   - 生效 profile.timeout_secs（30..=900s）并自动剥离多余的 Bearer 前缀
use serde_json::{json, Value};
use tokio::sync::watch;

use super::{build_http_client, GenerateOutput, GenerateRequest};
use crate::services::image_gen::config::ImageGenProfile;
use crate::services::image_gen::nai_advanced::{
    center_crop_to_nai_bucket, normalize_nai_ref_caption, validate_nai_vibe_ref_exclusivity,
};
use crate::services::image_gen::zip_extract::extract_first_image_from_zip_or_raw;

fn normalize_nai_base(url: &str) -> String {
    let mut t = url.trim().trim_end_matches('/').to_string();
    for suffix in ["/ai/generate-image", "/user/subscription"] {
        if let Some(stripped) = t
            .len()
            .checked_sub(suffix.len())
            .filter(|_| t.to_ascii_lowercase().ends_with(suffix))
            .map(|n| t[..n].trim_end_matches('/').to_string())
        {
            t = stripped;
        }
    }
    if t.is_empty() {
        "https://image.novelai.net".to_string()
    } else {
        t
    }
}

fn is_official_novelai_base(base: &str) -> bool {
    let lower = base.to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with("https://image.novelai.net")
        || lower.starts_with("https://api.novelai.net")
}

fn clean_bearer_token(raw: &str) -> &str {
    let t = raw.trim();
    if t.len() >= 7 && t[..7].eq_ignore_ascii_case("bearer ") {
        t[7..].trim()
    } else {
        t
    }
}

fn build_nai_payload(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    width: u32,
    height: u32,
) -> Result<(String, Value), String> {
    let ver = profile.nai_version.trim().to_ascii_lowercase();
    let is_v3 = ver == "v3";
    let model = resolve_nai_model(&profile.model, &ver);

    let raw_sampler = if profile.sampler.trim().is_empty() {
        "k_euler_ancestral"
    } else {
        profile.sampler.trim()
    };
    // 与 ComfyUI_NAIDGenerator 一致：V3/V4/V4.5/V5 上 ddim 自动映射为 ddim_v3
    let sampler = if raw_sampler.eq_ignore_ascii_case("ddim") {
        "ddim_v3"
    } else {
        raw_sampler
    };
    let noise_schedule = if profile.scheduler.trim().is_empty() {
        "karras"
    } else {
        profile.scheduler.trim()
    };

    let mut params = json!({
        "params_version": 3,
        "width": width,
        "height": height,
        "scale": profile.cfg_scale,
        "sampler": sampler,
        "steps": profile.steps,
        "seed": req.seed,
        "extra_noise_seed": req.seed,
        "n_samples": 1,
        "ucPreset": profile.nai_uc_preset,
        "qualityToggle": profile.nai_quality_toggle,
        "sm": if is_v3 { profile.nai_smea } else { false },
        "sm_dyn": if is_v3 { profile.nai_smea_dyn } else { false },
        "dynamic_thresholding": false,
        "controlnet_strength": 1.0,
        "legacy": false,
        "legacy_v3_extend": false,
        "add_original_image": true,
        "uncond_scale": 1.0,
        "cfg_rescale": profile.nai_cfg_rescale,
        "noise_schedule": noise_schedule,
        "deliberate_euler_ancestral_bug": false,
        "prefer_brownian": true,
        "skip_cfg_above_sigma": Value::Null,
        "use_coords": false,
        "characterPrompts": [],
        "reference_image_multiple": [],
        "reference_strength_multiple": [],
        "reference_information_extracted_multiple": [],
        "negative_prompt": req.negative_prompt,
    });

    // V4 / V4.5 / V5 官方完整结构（对齐官方 Web / SillyTavern / ComfyUI_NAIDGenerator）
    if !is_v3 {
        let (base_caption, char_captions) = split_nai_v4_characters(&req.prompt);
        params["autoSmea"] = json!(false);
        params["legacy_uc"] = json!(false);
        params["normalize_reference_strength_multiple"] = json!(true);
        params["v4_prompt"] = json!({
            "caption": {
                "base_caption": base_caption,
                "char_captions": char_captions,
            },
            "use_coords": false,
            "use_order": true,
        });
        params["v4_negative_prompt"] = json!({
            "caption": {
                "base_caption": req.negative_prompt,
                "char_captions": [],
            },
            "legacy_uc": false,
            "use_coords": false,
            "use_order": false,
        });
    }

    // Vibe Transfer（Milestone C）
    if !req.active_vibes.is_empty() {
        let encodings: Vec<String> = req
            .active_vibes
            .iter()
            .map(|v| v.encoding.clone())
            .collect();
        let strengths: Vec<f32> = req.active_vibes.iter().map(|v| v.strength).collect();
        let infos: Vec<f32> = req
            .active_vibes
            .iter()
            .map(|v| v.information_extracted)
            .collect();
        params["reference_image_multiple"] = json!(encodings);
        params["reference_strength_multiple"] = json!(strengths);
        params["reference_information_extracted_multiple"] = json!(infos);
    }

    // V4.5 / V5 Precise Reference（97 桶中心智能裁切，对齐 ComfyUI_NAIDGenerator 字段）
    if !req.active_references.is_empty() {
        let mut ref_images: Vec<String> = Vec::new();
        let mut ref_descriptions: Vec<Value> = Vec::new();
        let mut ref_strengths: Vec<f32> = Vec::new();
        let mut ref_secondary: Vec<f32> = Vec::new();
        let mut ref_info: Vec<f32> = Vec::new();
        for (item, raw_bytes) in &req.active_references {
            let (b64, _tw, _th) = center_crop_to_nai_bucket(raw_bytes)?;
            ref_images.push(b64);
            ref_descriptions.push(json!({
                "caption": {
                    "base_caption": normalize_nai_ref_caption(item),
                    "char_captions": []
                },
                "legacy_uc": false,
                "use_coords": false,
                "use_order": false
            }));
            // NAI V4.5/V5: strength_values 通常为 1.0，secondary_strength_values = 1.0 - fidelity
            let fidelity = item.strength.clamp(0.0, 1.0);
            ref_strengths.push(1.0);
            ref_secondary.push((1.0 - fidelity).clamp(0.0, 1.0));
            ref_info.push(1.0);
        }
        params["director_reference_images"] = json!(ref_images);
        params["director_reference_descriptions"] = json!(ref_descriptions);
        params["director_reference_strength_values"] = json!(ref_strengths);
        params["director_reference_secondary_strength_values"] = json!(ref_secondary);
        params["director_reference_information_extracted"] = json!(ref_info);
    }

    if let Some(extra_obj) = profile.extra.as_object() {
        if let Some(p_obj) = params.as_object_mut() {
            for (k, v) in extra_obj {
                p_obj.insert(k.clone(), v.clone());
            }
        }
    }

    let body = json!({
        "input": req.prompt,
        "model": model,
        "action": "generate",
        "parameters": params,
    });
    Ok((model, body))
}

pub async fn generate(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    mut cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    let key = clean_bearer_token(&profile.api_key);
    if key.is_empty() {
        return Err("NovelAI 需要填写 Persistent API Token".to_string());
    }
    validate_nai_vibe_ref_exclusivity(
        &profile.nai_version,
        req.active_vibes.len(),
        req.active_references.len(),
    )?;

    let base = normalize_nai_base(&profile.base_url);
    let url = format!("{base}/ai/generate-image");
    let width = ((req.width / 64).max(1) * 64).clamp(64, 2048);
    let height = ((req.height / 64).max(1) * 64).clamp(64, 2048);
    let (model, body) = build_nai_payload(profile, req, width, height)?;

    let timeout = profile.timeout_secs.clamp(30, 900);
    let client = build_http_client(timeout)?;
    let request = client
        .post(&url)
        .bearer_auth(key)
        .header("Accept", "application/x-zip-compressed, image/png, */*")
        .json(&body);

    let resp = tokio::select! {
        r = request.send() => r.map_err(|e| format!("NovelAI 生图请求失败: {e}"))?,
        _ = cancel.changed() => return Err("生图任务已取消".to_string()),
    };

    let status = resp.status();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("读取 NovelAI 响应失败: {e}"))?;
    if !status.is_success() {
        let err_text = String::from_utf8_lossy(&bytes);
        return Err(format!(
            "NovelAI HTTP {}：{}",
            status.as_u16(),
            err_text.chars().take(300).collect::<String>()
        ));
    }

    let img_bytes = extract_first_image_from_zip_or_raw(&bytes)?;
    Ok(GenerateOutput {
        bytes: img_bytes,
        mime: String::new(),
        width,
        height,
        seed: req.seed,
        provider_label: profile.name.clone(),
        model_used: model,
    })
}

pub async fn probe(profile: &ImageGenProfile) -> Result<Value, String> {
    let key = clean_bearer_token(&profile.api_key);
    if key.is_empty() {
        return Err("请先填写 NovelAI Persistent API Token".to_string());
    }
    let base = normalize_nai_base(&profile.base_url);
    let official = is_official_novelai_base(&base);
    let probe_url = if official {
        "https://api.novelai.net/user/subscription".to_string()
    } else {
        format!("{base}/user/subscription")
    };

    let client = build_http_client(15)?;
    let resp = client
        .get(&probe_url)
        .bearer_auth(key)
        .send()
        .await
        .map_err(|e| format!("探测 NovelAI 节点失败({probe_url}): {e}"))?;
    let status = resp.status();
    let code = status.as_u16();
    let text = resp.text().await.unwrap_or_default();

    if status.is_success() {
        let sub: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let anlas = sub
            .pointer("/trainingStepsLeft/fixedTrainingStepsLeft")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            + sub
                .pointer("/trainingStepsLeft/purchasedTrainingSteps")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
        let message = if official || anlas > 0 {
            format!("NovelAI 鉴权成功（可用 Anlas: {anlas}）")
        } else {
            "自定义 NAI 节点连通与鉴权成功".to_string()
        };
        return Ok(json!({
            "ok": true,
            "http_status": code,
            "anlas": anlas,
            "message": message,
        }));
    }

    // 第三方/公益站 NAI 反代通常只开放 /ai/generate-image，未实现 /user/subscription（返回 404/405/501）
    if !official && matches!(code, 404 | 405 | 501) {
        return Ok(json!({
            "ok": true,
            "http_status": code,
            "anlas": 0,
            "message": "自定义 NAI 节点已连通（该节点未提供 /user/subscription 余额查询，请直接点击右侧「用当前引擎试画一张」验证出图）",
        }));
    }

    let snippet: String = text.trim().chars().take(160).collect();
    let message = if snippet.is_empty() {
        format!("NovelAI 节点返回 HTTP {code}")
    } else {
        format!("NovelAI 节点返回 HTTP {code}：{snippet}")
    };
    Ok(json!({
        "ok": false,
        "http_status": code,
        "anlas": 0,
        "message": message,
    }))
}

fn resolve_nai_model(model: &str, ver: &str) -> String {
    if !model.trim().is_empty() {
        return model.trim().to_string();
    }
    match ver {
        "v3" => "nai-diffusion-3".to_string(),
        "v4" => "nai-diffusion-4-full".to_string(),
        "v5" => "nai-diffusion-5-full".to_string(),
        _ => "nai-diffusion-4-5-full".to_string(),
    }
}

/// 若提示词含 `||` 角色分隔（如 `scene tags || char1 tags || char2 tags`），自动拆入 V4 char_captions。
fn split_nai_v4_characters(prompt: &str) -> (String, Vec<Value>) {
    let mut segments = prompt.split("||").map(str::trim).filter(|s| !s.is_empty());
    let base = segments.next().unwrap_or(prompt).to_string();
    let chars: Vec<Value> = segments
        .map(|seg| {
            json!({
                "char_caption": seg,
                "centers": [{ "x": 0.5, "y": 0.5 }]
            })
        })
        .collect();
    (base, chars)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::image_gen::config::ImageProviderKind;

    #[test]
    fn normalizes_custom_base_url_and_bearer_token() {
        assert_eq!(normalize_nai_base(""), "https://image.novelai.net");
        assert_eq!(
            normalize_nai_base("https://gnai.rbq.my/"),
            "https://gnai.rbq.my"
        );
        assert_eq!(
            normalize_nai_base("https://gnai.rbq.my/ai/generate-image"),
            "https://gnai.rbq.my"
        );
        assert_eq!(
            normalize_nai_base("https://gnai.rbq.my/ai/generate-image/"),
            "https://gnai.rbq.my"
        );
        assert!(is_official_novelai_base("https://image.novelai.net"));
        assert!(!is_official_novelai_base("https://gnai.rbq.my"));
        assert_eq!(clean_bearer_token("Bearer pst-abc"), "pst-abc");
        assert_eq!(clean_bearer_token("bearer   sk-123 "), "sk-123");
        assert_eq!(clean_bearer_token("pst-raw"), "pst-raw");
    }

    #[test]
    fn v45_payload_includes_official_anti_burn_parameters() {
        let profile = ImageGenProfile {
            provider: ImageProviderKind::Novelai,
            nai_version: "v4.5".into(),
            model: "nai-diffusion-4-5-full".into(),
            nai_smea: true, // V4.5 上应强制忽略旧版 SMEA
            ..ImageGenProfile::default()
        };
        let req = GenerateRequest {
            prompt: "1girl, moonlit library".into(),
            negative_prompt: "lowres, worst quality".into(),
            width: 832,
            height: 1216,
            aspect: "2:3".into(),
            seed: 12345,
            active_vibes: vec![],
            active_references: vec![],
            init_image: None,
            mask_image: None,
            denoising_strength: None,
            comfy_workflow: None,
        };
        let (model, body) = build_nai_payload(&profile, &req, 832, 1216).unwrap();
        assert_eq!(model, "nai-diffusion-4-5-full");
        let p = &body["parameters"];
        assert_eq!(p["params_version"], 3);
        assert_eq!(p["deliberate_euler_ancestral_bug"], false);
        assert_eq!(p["prefer_brownian"], true);
        assert_eq!(p["autoSmea"], false);
        assert_eq!(p["sm"], false);
        assert_eq!(p["sm_dyn"], false);
        assert_eq!(p["uncond_scale"], 1.0);
        assert_eq!(p["extra_noise_seed"], 12345);
        assert_eq!(
            p["v4_prompt"]["caption"]["base_caption"],
            "1girl, moonlit library"
        );
        assert_eq!(p["v4_negative_prompt"]["legacy_uc"], false);
    }

    #[tokio::test]
    async fn custom_nai_probe_targets_custom_host_and_tolerates_404_subscription() {
        use axum::{http::StatusCode, routing::get, Router};
        let app = Router::new().route(
            "/user/subscription",
            get(|| async { StatusCode::NOT_FOUND }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let profile = ImageGenProfile {
            provider: ImageProviderKind::Novelai,
            base_url: format!("http://{addr}/ai/generate-image"),
            api_key: "Bearer custom-proxy-token".into(),
            ..ImageGenProfile::default()
        };

        let res = probe(&profile).await.unwrap();
        assert_eq!(res["ok"], true);
        assert!(res["message"]
            .as_str()
            .unwrap_or("")
            .contains("自定义 NAI 节点已连通"));
    }
}
