// Gemini 原生生图适配器（generateContent + responseModalities: ["IMAGE", "TEXT"]）。
// 兼容官方 https://generativelanguage.googleapis.com 与各类反代中转地址，
// 支持 aspectRatio 与 imageSize (1K / 2K / 4K)。
use base64::Engine as _;
use serde_json::{json, Value};
use tokio::sync::watch;

use super::{build_http_client, GenerateOutput, GenerateRequest};
use crate::services::image_gen::config::ImageGenProfile;

fn trim_base(url: &str) -> String {
    let t = url.trim().trim_end_matches('/');
    if t.is_empty() {
        "https://generativelanguage.googleapis.com".to_string()
    } else {
        t.to_string()
    }
}

pub async fn generate(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    mut cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    let base = trim_base(&profile.base_url);
    let model = if profile.model.trim().is_empty() {
        "gemini-2.5-flash-image-preview".to_string()
    } else {
        profile.model.trim().to_string()
    };
    let key = profile.api_key.trim();
    if key.is_empty() {
        return Err("Gemini 原生生图需要填写 API Key".to_string());
    }

    let url = if base.ends_with("/v1beta") || base.ends_with("/v1") {
        format!("{base}/models/{model}:generateContent")
    } else {
        format!("{base}/v1beta/models/{model}:generateContent")
    };

    let mut prompt_text = req.prompt.clone();
    if !req.negative_prompt.trim().is_empty() {
        prompt_text.push_str("\nAvoid / Negative: ");
        prompt_text.push_str(req.negative_prompt.trim());
    }

    let mut image_cfg = json!({
        "aspectRatio": normalize_gemini_aspect(&req.aspect),
    });
    if matches!(profile.gemini_image_size.as_str(), "1K" | "2K" | "4K") {
        image_cfg["imageSize"] = json!(profile.gemini_image_size);
    }

    let body = json!({
        "contents": [
            {
                "role": "user",
                "parts": [{ "text": prompt_text }]
            }
        ],
        "generationConfig": {
            "responseModalities": ["IMAGE", "TEXT"],
            "imageConfig": image_cfg
        }
    });

    let client = build_http_client(180)?;
    let request = client
        .post(&url)
        .header("x-goog-api-key", key)
        .json(&body);

    let resp = tokio::select! {
        r = request.send() => r.map_err(|e| format!("Gemini 生图请求失败: {e}"))?,
        _ = cancel.changed() => return Err("生图任务已取消".to_string()),
    };

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取 Gemini 响应失败: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "Gemini HTTP {}：{}",
            status.as_u16(),
            text.chars().take(320).collect::<String>()
        ));
    }

    let parsed: Value =
        serde_json::from_str(&text).map_err(|e| format!("解析 Gemini 响应 JSON 失败: {e}"))?;

    let parts = parsed
        .pointer("/candidates/0/content/parts")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Gemini 响应缺少 candidates[0].content.parts（可能触发安全策略）".to_string())?;

    for part in parts {
        let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
        if let Some(data_obj) = inline {
            if let Some(b64) = data_obj.get("data").and_then(|v| v.as_str()) {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(b64.trim())
                    .map_err(|e| format!("Gemini inlineData base64 解码失败: {e}"))?;
                return Ok(GenerateOutput {
                    bytes,
                    mime: String::new(),
                    width: 0,
                    height: 0,
                    seed: req.seed,
                    provider_label: profile.name.clone(),
                    model_used: model,
                });
            }
        }
    }

    Err("Gemini 未返回图像数据（可能仅返回了拒绝文本，请尝试调整提示词或切到 NAI/SD 分流）".to_string())
}

pub async fn probe(profile: &ImageGenProfile) -> Result<Value, String> {
    let base = trim_base(&profile.base_url);
    let key = profile.api_key.trim();
    if key.is_empty() {
        return Err("请先填写 Gemini API Key".to_string());
    }
    let url = if base.ends_with("/v1beta") || base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1beta/models")
    };
    let client = build_http_client(15)?;
    let resp = client
        .get(&url)
        .header("x-goog-api-key", key)
        .send()
        .await
        .map_err(|e| format!("探测 Gemini 失败: {e}"))?;
    let status = resp.status();
    Ok(json!({
        "ok": status.is_success(),
        "http_status": status.as_u16(),
        "message": if status.is_success() { "Gemini 端点连通成功".to_string() } else { format!("端点返回 HTTP {}", status.as_u16()) }
    }))
}

fn normalize_gemini_aspect(aspect: &str) -> &'static str {
    match aspect.trim() {
        "1:1" => "1:1",
        "16:9" => "16:9",
        "9:16" => "9:16",
        "4:3" => "4:3",
        "3:4" => "3:4",
        "3:2" => "3:2",
        _ => "2:3",
    }
}
