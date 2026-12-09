// Gemini 原生生图适配器（generateContent + responseModalities: ["IMAGE", "TEXT"]）。
// 兼容官方 https://generativelanguage.googleapis.com 与各类反代公益站地址，
// 支持 aspectRatio 与 imageSize (1K / 2K / 4K)。
use base64::Engine as _;
use serde_json::{json, Value};
use tokio::sync::watch;

use super::{build_http_client, GenerateOutput, GenerateRequest};
use crate::services::image_gen::config::{ImageGenProfile, NaiReferenceItem};
use crate::utils::image_sniff::sniff_image_mime;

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

    let mut prompt_text = build_gemini_prompt(&req.prompt, &req.active_references);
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

    let parts = build_gemini_parts(&prompt_text, &req.active_references);

    let body = json!({
        "contents": [
            {
                "role": "user",
                "parts": parts
            }
        ],
        "generationConfig": {
            "responseModalities": ["IMAGE", "TEXT"],
            "imageConfig": image_cfg
        }
    });

    let timeout = profile.timeout_secs.clamp(30, 900);
    let client = build_http_client(timeout)?;
    let request = client.post(&url).header("x-goog-api-key", key).json(&body);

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
        .ok_or_else(|| {
            "Gemini 响应缺少 candidates[0].content.parts（可能触发安全策略）".to_string()
        })?;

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

    Err(
        "Gemini 未返回图像数据（可能仅返回了拒绝文本，请尝试调整提示词或切到 NAI/SD 分流）"
            .to_string(),
    )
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
    let ok = status.is_success();
    let models = if ok {
        resp.json::<Value>()
            .await
            .map(|v| parse_gemini_image_models(&v))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let message = if ok {
        if models.is_empty() {
            "Gemini 端点连通成功".to_string()
        } else {
            format!("Gemini 端点连通成功，拉取到 {} 个模型", models.len())
        }
    } else {
        format!("端点返回 HTTP {}", status.as_u16())
    };
    Ok(json!({
        "ok": ok,
        "http_status": status.as_u16(),
        "models": models,
        "message": message
    }))
}

fn build_gemini_prompt(raw_prompt: &str, refs: &[(NaiReferenceItem, Vec<u8>)]) -> String {
    if refs.is_empty() {
        return raw_prompt.to_string();
    }
    let clauses: Vec<String> = refs
        .iter()
        .take(4)
        .enumerate()
        .map(|(idx, (item, _))| {
            let n = idx + 1;
            match item.ref_type.trim().to_ascii_lowercase().as_str() {
                "character" => {
                    if item.prefer_same_outfit {
                        format!(
                            "Reference image #{n}: keep the character's face, hair, and outfit consistent, but draw a brand-new pose, camera framing, and scene (do NOT copy the reference's pose, background, or held objects)"
                        )
                    } else {
                        format!(
                            "Reference image #{n}: keep ONLY the character's face and hair consistent; draw a brand-new pose, framing, outfit per prompt, and scene (do NOT copy the reference's pose, background, or held objects)"
                        )
                    }
                }
                "style" => format!(
                    "Reference image #{n}: adopt ONLY the art style, brushwork, and color palette (do NOT copy the character, pose, or objects)"
                ),
                "outfit" => format!(
                    "Reference image #{n}: use ONLY as outfit/clothing reference in a brand-new pose and scene"
                ),
                _ => format!(
                    "Reference image #{n}: keep character appearance and art style consistent, but draw a brand-new pose, framing, and scene (do NOT copy the reference's pose, background, or held objects)"
                ),
            }
        })
        .collect();
    format!(
        "Visual reference rules:\n- {}\n\nScene to illustrate:\n{}",
        clauses.join("\n- "),
        raw_prompt
    )
}

fn build_gemini_parts(prompt_text: &str, refs: &[(NaiReferenceItem, Vec<u8>)]) -> Vec<Value> {
    let mut parts: Vec<Value> = Vec::with_capacity(refs.len().min(4) + 1);
    for (_item, bytes) in refs.iter().take(4) {
        let mime = sniff_image_mime(bytes).unwrap_or("image/png");
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        parts.push(json!({
            "inlineData": {
                "mimeType": mime,
                "data": b64
            }
        }));
    }
    parts.push(json!({ "text": prompt_text }));
    parts
}

/// 解析 `/v1beta/models`（或反代 `/data`）响应中的可用生图模型；
/// 优先筛选含 `image` / `nano-banana` 的 generateContent 生图模型，若命名非标准则回退返回全部可用模型（不锁死）。
fn parse_gemini_image_models(v: &Value) -> Vec<String> {
    let mut image_models: Vec<String> = Vec::new();
    let mut fallback_models: Vec<String> = Vec::new();

    if let Some(arr) = v.get("models").and_then(|m| m.as_array()) {
        for item in arr {
            let Some(raw_name) = item.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            let id = raw_name.strip_prefix("models/").unwrap_or(raw_name).trim();
            if id.is_empty() {
                continue;
            }
            let methods = item
                .get("supportedGenerationMethods")
                .and_then(|m| m.as_array());
            let supports_gen = methods
                .map(|ms| ms.iter().any(|x| x.as_str() == Some("generateContent")))
                .unwrap_or(true);
            if !supports_gen {
                continue;
            }
            let lower = id.to_ascii_lowercase();
            if lower.contains("image") || lower.contains("nano-banana") {
                if !image_models.iter().any(|x| x == id) {
                    image_models.push(id.to_string());
                }
            } else if !fallback_models.iter().any(|x| x == id) {
                fallback_models.push(id.to_string());
            }
        }
    } else if let Some(arr) = v.get("data").and_then(|d| d.as_array()) {
        for item in arr.iter().take(120) {
            let Some(raw_id) = item.get("id").and_then(|n| n.as_str()) else {
                continue;
            };
            let id = raw_id.strip_prefix("models/").unwrap_or(raw_id).trim();
            if id.is_empty() {
                continue;
            }
            let lower = id.to_ascii_lowercase();
            if lower.contains("image") || lower.contains("nano-banana") {
                if !image_models.iter().any(|x| x == id) {
                    image_models.push(id.to_string());
                }
            } else if !fallback_models.iter().any(|x| x == id) {
                fallback_models.push(id.to_string());
            }
        }
    }

    if !image_models.is_empty() {
        image_models.sort_by(|a, b| b.cmp(a));
        image_models.truncate(60);
        image_models
    } else {
        fallback_models.truncate(60);
        fallback_models
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gemini_image_models_filters_and_falls_back() {
        let official = json!({
            "models": [
                { "name": "models/gemini-2.5-flash", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-2.5-flash-image-preview", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-3.1-flash-image-preview", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/nano-banana-pro-preview", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/imagen-3.0-generate-002", "supportedGenerationMethods": ["predict"] }
            ]
        });
        let list = parse_gemini_image_models(&official);
        assert_eq!(list.len(), 3);
        assert!(list.contains(&"gemini-3.1-flash-image-preview".to_string()));
        assert!(list.contains(&"nano-banana-pro-preview".to_string()));
        assert!(list.contains(&"gemini-2.5-flash-image-preview".to_string()));

        // 若反代或新模型不含 image 关键词，不锁死，自动回退列出可用模型
        let custom = json!({
            "models": [
                { "name": "models/gemini-4-art", "supportedGenerationMethods": ["generateContent"] }
            ]
        });
        assert_eq!(parse_gemini_image_models(&custom), vec!["gemini-4-art"]);
    }

    #[test]
    fn build_gemini_parts_handles_empty_and_reference_images() {
        let empty = build_gemini_parts("moonlit garden", &[]);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0]["text"], "moonlit garden");

        let ref_item = (
            NaiReferenceItem {
                id: "r1".to_string(),
                name: "hero".to_string(),
                image_id: "img1".to_string(),
                ref_type: "character".to_string(),
                strength: 0.8,
                prefer_same_outfit: false,
                enabled: true,
            },
            vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        );
        let prompt = build_gemini_prompt("moonlit garden", std::slice::from_ref(&ref_item));
        assert!(prompt.contains("keep ONLY the character's face and hair consistent"));
        let parts = build_gemini_parts(&prompt, &[ref_item]);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["inlineData"]["mimeType"], "image/png");
        assert!(parts[1]["text"]
            .as_str()
            .unwrap()
            .contains("moonlit garden"));
    }
}
