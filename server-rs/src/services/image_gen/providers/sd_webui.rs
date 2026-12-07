// Stable Diffusion WebUI / Forge / 手机本地 NPU（AnimaBridge / LocalDream）适配器。
//   - 文生图：POST {base}/sdapi/v1/txt2img（支持 Hires.fix）
//   - 局部重绘（Inpaint）：POST {base}/sdapi/v1/img2img（传入 init_images + mask）
//   - 元数据探测：拉取 sd-models / samplers / loras
use base64::Engine as _;
use serde_json::{json, Value};
use tokio::sync::watch;

use super::{build_http_client, GenerateOutput, GenerateRequest};
use crate::services::image_gen::config::ImageGenProfile;

fn trim_base(url: &str) -> String {
    let mut t = url.trim().trim_end_matches('/').to_string();
    for suffix in ["/sdapi/v1/txt2img", "/sdapi/v1/img2img"] {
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
        "http://127.0.0.1:7860".to_string()
    } else {
        t
    }
}

pub async fn generate(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    mut cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    let base = trim_base(&profile.base_url);
    let is_inpaint = req.init_image.is_some();
    let endpoint = if is_inpaint {
        format!("{base}/sdapi/v1/img2img")
    } else {
        format!("{base}/sdapi/v1/txt2img")
    };

    let sampler = if profile.sampler.trim().is_empty() {
        "DPM++ 2M".to_string()
    } else {
        profile.sampler.trim().to_string()
    };

    let mut body = json!({
        "prompt": req.prompt,
        "negative_prompt": req.negative_prompt,
        "width": req.width,
        "height": req.height,
        "steps": profile.steps,
        "cfg_scale": profile.cfg_scale,
        "sampler_name": sampler,
        "seed": req.seed as i64,
        "batch_size": 1,
        "n_iter": 1,
        "save_images": false,
    });

    if !profile.scheduler.trim().is_empty() {
        body["scheduler"] = json!(profile.scheduler.trim());
    }
    if !profile.model.trim().is_empty() {
        body["override_settings"] = json!({
            "sd_model_checkpoint": profile.model.trim()
        });
    }
    if !is_inpaint && profile.sd_enable_hr {
        body["enable_hr"] = json!(true);
        body["hr_scale"] = json!(profile.sd_hr_scale.clamp(1.1, 2.5));
        if !profile.sd_hr_upscaler.trim().is_empty() {
            body["hr_upscaler"] = json!(profile.sd_hr_upscaler.trim());
        }
        body["denoising_strength"] = json!(profile.sd_denoising_strength.clamp(0.1, 0.95));
    }

    if let Some(init_bytes) = &req.init_image {
        let init_b64 = base64::engine::general_purpose::STANDARD.encode(init_bytes);
        body["init_images"] = json!([init_b64]);
        body["denoising_strength"] = json!(req.denoising_strength.unwrap_or(0.65).clamp(0.05, 1.0));
        if let Some(mask_bytes) = &req.mask_image {
            let mask_b64 = base64::engine::general_purpose::STANDARD.encode(mask_bytes);
            body["mask"] = json!(mask_b64);
            body["inpainting_fill"] = json!(1); // original
            body["inpaint_full_res"] = json!(true);
            body["inpaint_full_res_padding"] = json!(32);
            body["mask_blur"] = json!(4);
        }
    }

    if let Some(extra_obj) = profile.extra.as_object() {
        if let Some(b_obj) = body.as_object_mut() {
            for (k, v) in extra_obj {
                b_obj.insert(k.clone(), v.clone());
            }
        }
    }

    let timeout = profile.timeout_secs.clamp(30, 900);
    let client = build_http_client(timeout)?;
    let mut request = client.post(&endpoint).json(&body);
    let raw_key = profile.api_key.trim();
    let clean_key = if raw_key.len() >= 7 && raw_key[..7].eq_ignore_ascii_case("bearer ") {
        raw_key[7..].trim()
    } else {
        raw_key
    };
    if !clean_key.is_empty() {
        request = request.bearer_auth(clean_key);
    }

    let resp = tokio::select! {
        r = request.send() => r.map_err(|e| format!("SD WebUI 请求失败({endpoint}): {e}"))?,
        _ = cancel.changed() => return Err("生图任务已取消".to_string()),
    };

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取 SD WebUI 响应失败: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "SD WebUI HTTP {}：{}",
            status.as_u16(),
            text.chars().take(320).collect::<String>()
        ));
    }

    let parsed: Value =
        serde_json::from_str(&text).map_err(|e| format!("解析 SD WebUI JSON 失败: {e}"))?;
    let first_b64 = parsed
        .get("images")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|s| s.as_str())
        .ok_or_else(|| "SD WebUI 未返回 images[0]".to_string())?;

    let clean_b64 = first_b64
        .split_once(',')
        .map(|(_, rhs)| rhs)
        .unwrap_or(first_b64);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64.trim())
        .map_err(|e| format!("SD WebUI base64 解码失败: {e}"))?;

    let actual_seed = parsed
        .get("info")
        .and_then(|v| v.as_str())
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|info| info.get("seed").and_then(|x| x.as_u64()))
        .unwrap_or(req.seed);

    Ok(GenerateOutput {
        bytes,
        mime: String::new(),
        width: req.width,
        height: req.height,
        seed: actual_seed,
        provider_label: profile.name.clone(),
        model_used: if profile.model.trim().is_empty() {
            "sd-webui".to_string()
        } else {
            profile.model.trim().to_string()
        },
    })
}

pub async fn probe(profile: &ImageGenProfile) -> Result<Value, String> {
    let base = trim_base(&profile.base_url);
    let client = build_http_client(12)?;
    let mut models_req = client.get(format!("{base}/sdapi/v1/sd-models"));
    let mut samplers_req = client.get(format!("{base}/sdapi/v1/samplers"));
    if !profile.api_key.trim().is_empty() {
        models_req = models_req.bearer_auth(profile.api_key.trim());
        samplers_req = samplers_req.bearer_auth(profile.api_key.trim());
    }

    let m_resp = models_req
        .send()
        .await
        .map_err(|e| format!("无法连接 SD WebUI ({base}): {e}"))?;
    let status = m_resp.status();
    let ok = status.is_success();
    let models: Vec<String> = m_resp
        .json::<Vec<Value>>()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| {
            v.get("title")
                .or_else(|| v.get("model_name"))
                .and_then(|s| s.as_str())
                .map(str::to_string)
        })
        .take(80)
        .collect();

    let samplers: Vec<String> = match samplers_req.send().await {
        Ok(r) if r.status().is_success() => r
            .json::<Vec<Value>>()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.get("name").and_then(|s| s.as_str()).map(str::to_string))
            .take(50)
            .collect(),
        _ => Vec::new(),
    };

    Ok(json!({
        "ok": ok,
        "http_status": status.as_u16(),
        "models": models,
        "samplers": samplers,
        "message": if ok {
            format!("SD WebUI 连通成功（{} 个模型，{} 个采样器）", models.len(), samplers.len())
        } else {
            format!("SD WebUI 返回 HTTP {}", status.as_u16())
        }
    }))
}
