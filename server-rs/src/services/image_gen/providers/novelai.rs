// NovelAI 生图适配器（完整支持 V3 / V4 / V4.5 / V5）：
//   - POST {base}/ai/generate-image 返回 ZIP → 经 zip_extract (flate2) 原生解包
//   - V4 / V4.5 / V5 构造 v4_prompt / v4_negative_prompt 结构
//   - Vibe Transfer（.naiv4vibe 多条强度控制）与 V5 Precise Reference（97 桶中心裁切）
//   - V4.5 Vibe/Reference 互斥守卫
use serde_json::{json, Value};
use tokio::sync::watch;

use super::{build_http_client, GenerateOutput, GenerateRequest};
use crate::services::image_gen::config::ImageGenProfile;
use crate::services::image_gen::nai_advanced::{
    center_crop_to_nai_bucket, normalize_nai_ref_caption, validate_nai_vibe_ref_exclusivity,
};
use crate::services::image_gen::zip_extract::extract_first_image_from_zip_or_raw;

fn trim_base(url: &str) -> String {
    let t = url.trim().trim_end_matches('/');
    if t.is_empty() {
        "https://image.novelai.net".to_string()
    } else {
        t.to_string()
    }
}

pub async fn generate(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    mut cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    let key = profile.api_key.trim();
    if key.is_empty() {
        return Err("NovelAI 需要填写 Persistent API Token".to_string());
    }
    validate_nai_vibe_ref_exclusivity(
        &profile.nai_version,
        req.active_vibes.len(),
        req.active_references.len(),
    )?;

    let base = trim_base(&profile.base_url);
    let url = format!("{base}/ai/generate-image");
    let ver = profile.nai_version.trim().to_ascii_lowercase();
    let model = resolve_nai_model(&profile.model, &ver);

    let width = ((req.width / 64).max(1) * 64).clamp(64, 2048);
    let height = ((req.height / 64).max(1) * 64).clamp(64, 2048);
    let sampler = if profile.sampler.trim().is_empty() {
        "k_euler_ancestral"
    } else {
        profile.sampler.trim()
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
        "n_samples": 1,
        "ucPreset": profile.nai_uc_preset,
        "qualityToggle": profile.nai_quality_toggle,
        "sm": profile.nai_smea,
        "sm_dyn": profile.nai_smea_dyn,
        "cfg_rescale": profile.nai_cfg_rescale,
        "noise_schedule": noise_schedule,
        "negative_prompt": req.negative_prompt,
    });

    // V4 / V4.5 / V5 专用 v4_prompt 结构（支持多角色分块：用 `|` 分隔角色段时自动映射 char_captions）
    if ver != "v3" {
        let (base_caption, char_captions) = split_nai_v4_characters(&req.prompt);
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
        });
    }

    // Vibe Transfer（Milestone C）
    if !req.active_vibes.is_empty() {
        let encodings: Vec<String> = req.active_vibes.iter().map(|v| v.encoding.clone()).collect();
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

    // V4.5 / V5 Precise Reference（97 桶中心智能裁切）
    if !req.active_references.is_empty() {
        let mut ref_images: Vec<String> = Vec::new();
        let mut ref_descriptions: Vec<Value> = Vec::new();
        let mut ref_strengths: Vec<f32> = Vec::new();
        let mut ref_secondary: Vec<f32> = Vec::new();
        for (item, raw_bytes) in &req.active_references {
            let (b64, _tw, _th) = center_crop_to_nai_bucket(raw_bytes)?;
            ref_images.push(b64);
            ref_descriptions.push(json!({
                "caption": {
                    "base_caption": normalize_nai_ref_caption(item),
                    "char_captions": []
                },
                "legacy_uc": false
            }));
            ref_strengths.push(item.strength.clamp(-5.0, 5.0));
            ref_secondary.push(1.0);
        }
        params["director_reference_images"] = json!(ref_images);
        params["director_reference_descriptions"] = json!(ref_descriptions);
        params["director_reference_strength_values"] = json!(ref_strengths);
        params["director_reference_secondary_strength_values"] = json!(ref_secondary);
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

    let client = build_http_client(180)?;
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
    let key = profile.api_key.trim();
    if key.is_empty() {
        return Err("请先填写 NovelAI Persistent API Token".to_string());
    }
    let client = build_http_client(15)?;
    let resp = client
        .get("https://api.novelai.net/user/subscription")
        .bearer_auth(key)
        .send()
        .await
        .map_err(|e| format!("探测 NovelAI 账号失败: {e}"))?;
    let status = resp.status();
    let ok = status.is_success();
    let sub: Value = resp.json().await.unwrap_or(Value::Null);
    let anlas = sub
        .pointer("/trainingStepsLeft/fixedTrainingStepsLeft")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        + sub
            .pointer("/trainingStepsLeft/purchasedTrainingSteps")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
    Ok(json!({
        "ok": ok,
        "http_status": status.as_u16(),
        "anlas": anlas,
        "message": if ok { format!("NovelAI 鉴权成功（可用 Anlas: {anlas}）") } else { format!("NovelAI 返回 HTTP {}", status.as_u16()) }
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
