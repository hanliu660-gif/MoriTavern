// OpenAI 兼容生图适配器：
//   主路径 1：POST {base}/images/generations（支持 b64_json 与 url 二次拉取，支持可调长超时最高 900s）
//   主路径 2：当启用参考图模式 (openai_use_edits_with_refs) 且存在激活参考图时，走 POST {base}/images/edits
//             携带标准 JSON images[] data URL 与 <image1>/<image2> 标记（适配支持图生图编辑的 OpenAI 兼容公益站）
//   智能熔断回退：仅当 /images/generations 明确不支持该端点（404/405/501 或结构不兼容）时，
//                 才可选回退 /chat/completions；遇到超时、429 限流、401/403 鉴权或 5xx 队列错误时绝不重复提交。
use base64::Engine as _;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::OnceLock;
use tokio::sync::watch;

use super::{build_http_client, GenerateOutput, GenerateRequest};
use crate::services::image_gen::config::{ImageGenProfile, NaiReferenceItem};
use crate::utils::image_sniff::sniff_image_mime;

fn trim_base(url: &str) -> String {
    let mut t = url.trim().trim_end_matches('/').to_string();
    for suffix in ["/images/generations", "/images/edits", "/chat/completions"] {
        if let Some(stripped) = t
            .len()
            .checked_sub(suffix.len())
            .filter(|_| t.to_ascii_lowercase().ends_with(suffix))
            .map(|n| t[..n].trim_end_matches('/').to_string())
        {
            t = stripped;
        }
    }
    t
}

struct PrimaryError {
    message: String,
    allow_chat_fallback: bool,
}

pub async fn generate(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    let base = trim_base(&profile.base_url);
    if base.is_empty() {
        return Err("OpenAI 兼容生图地址 (base_url) 不能为空".to_string());
    }
    let timeout = profile.timeout_secs.clamp(30, 900);
    let client = build_http_client(timeout)?;
    let size = format!("{}x{}", req.width, req.height);
    let model = if profile.model.trim().is_empty() {
        "gpt-image-1".to_string()
    } else {
        profile.model.trim().to_string()
    };

    if profile.openai_use_edits_with_refs && !req.active_references.is_empty() {
        return call_images_edits(&client, &base, profile, &model, req, &size, cancel)
            .await
            .map_err(|e| e.message);
    }

    let primary =
        call_images_endpoint(&client, &base, profile, &model, req, &size, cancel.clone()).await;
    match primary {
        Ok(out) => Ok(out),
        Err(err)
            if profile.openai_fallback_chat && err.allow_chat_fallback && !*cancel.borrow() =>
        {
            tracing::info!(
                profile_id = %profile.id,
                primary_err = %err.message,
                "OpenAI /images/generations 不支持，尝试 /chat/completions 熔断回退"
            );
            call_chat_image_fallback(&client, &base, profile, &model, req, cancel)
                .await
                .map_err(|fb_err| format!("{}（回退 chat-image 亦失败: {fb_err}）", err.message))
        }
        Err(err) => Err(err.message),
    }
}

fn build_edits_prompt(raw_prompt: &str, refs: &[(NaiReferenceItem, Vec<u8>)]) -> String {
    if raw_prompt.contains("<image1>") || refs.is_empty() {
        return raw_prompt.to_string();
    }
    let clauses: Vec<String> = refs
        .iter()
        .take(4)
        .enumerate()
        .map(|(idx, (item, _))| {
            let tag = format!("<image{}>", idx + 1);
            match item.ref_type.trim().to_ascii_lowercase().as_str() {
                "character" => {
                    if item.prefer_same_outfit {
                        format!(
                            "{tag} (character face, hair, and outfit reference ONLY; draw a brand-new pose, framing, and scene; do NOT copy the original pose, background, or held objects)"
                        )
                    } else {
                        format!(
                            "{tag} (character face and hair reference ONLY; draw a brand-new pose, framing, outfit per prompt, and scene; do NOT copy the original pose, background, or held objects)"
                        )
                    }
                }
                "style" => format!(
                    "{tag} (art style, brushwork, and color palette reference ONLY; do NOT copy the character, pose, or objects)"
                ),
                "outfit" => format!(
                    "{tag} (outfit and clothing reference ONLY; draw a brand-new pose and scene)"
                ),
                _ => format!(
                    "{tag} (character appearance and art style reference; draw a brand-new pose, framing, and scene; do NOT copy the original pose, background, or held objects)"
                ),
            }
        })
        .collect();
    format!(
        "Follow these visual references strictly as specified — {}: {}",
        clauses.join("; "),
        raw_prompt
    )
}

async fn call_images_edits(
    client: &reqwest::Client,
    base: &str,
    profile: &ImageGenProfile,
    model: &str,
    req: &GenerateRequest,
    size: &str,
    cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, PrimaryError> {
    let url = format!("{base}/images/edits");
    let mut ref_data_urls: Vec<String> = Vec::new();
    for (_item, bytes) in req.active_references.iter().take(4) {
        let mime = sniff_image_mime(bytes).unwrap_or("image/png");
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        ref_data_urls.push(format!("data:{mime};base64,{b64}"));
    }

    // 若提示词未手动写 <image1>，按参考图类型注入精准防照搬引导词
    let prompt = build_edits_prompt(&req.prompt, &req.active_references);

    let mut body = json!({
        "model": model,
        "prompt": prompt,
        "n": 1,
        "size": size,
        "response_format": "b64_json",
        "images": ref_data_urls,
    });
    if let Some(first) = ref_data_urls.first() {
        body["image"] = json!(first);
    }
    merge_extra(&mut body, &profile.extra);

    send_openai_image_post(client, &url, profile, model, req, &body, cancel).await
}

async fn call_images_endpoint(
    client: &reqwest::Client,
    base: &str,
    profile: &ImageGenProfile,
    model: &str,
    req: &GenerateRequest,
    size: &str,
    cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, PrimaryError> {
    let url = format!("{base}/images/generations");
    let mut body = json!({
        "model": model,
        "prompt": req.prompt,
        "n": 1,
        "size": size,
        "seed": req.seed,
    });
    if !model.to_ascii_lowercase().starts_with("gpt-image") {
        body["response_format"] = json!("b64_json");
    }
    merge_extra(&mut body, &profile.extra);

    send_openai_image_post(client, &url, profile, model, req, &body, cancel).await
}

fn merge_extra(body: &mut Value, extra: &Value) {
    if let Some(extra_obj) = extra.as_object() {
        if let Some(body_obj) = body.as_object_mut() {
            for (k, v) in extra_obj {
                body_obj.insert(k.clone(), v.clone());
            }
        }
    }
}

async fn send_openai_image_post(
    client: &reqwest::Client,
    url: &str,
    profile: &ImageGenProfile,
    model: &str,
    req: &GenerateRequest,
    body: &Value,
    mut cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, PrimaryError> {
    let mut request = client.post(url).json(body);
    if !profile.api_key.trim().is_empty() {
        request = request.bearer_auth(profile.api_key.trim());
    }

    let resp = tokio::select! {
        r = request.send() => r.map_err(|e| PrimaryError {
            message: format!("请求 {url} 失败: {e}"),
            allow_chat_fallback: false, // 超时或网络断开绝不重复提交占队
        })?,
        _ = cancel.changed() => return Err(PrimaryError {
            message: "生图任务已取消".to_string(),
            allow_chat_fallback: false,
        }),
    };

    let status = resp.status();
    let text = resp.text().await.map_err(|e| PrimaryError {
        message: format!("读取响应体失败: {e}"),
        allow_chat_fallback: false,
    })?;
    if !status.is_success() {
        let code = status.as_u16();
        // 仅 404 / 405 / 501 视为「端点不支持」，401/403/429/500/502/503/504 一律不重复提交
        let allow_fb = matches!(code, 404 | 405 | 501);
        return Err(PrimaryError {
            message: format!("HTTP {code}：{}", truncate_err(&text, 320)),
            allow_chat_fallback: allow_fb,
        });
    }

    let parsed: Value = serde_json::from_str(&text).map_err(|e| PrimaryError {
        message: format!("解析响应 JSON 失败: {e}"),
        allow_chat_fallback: true,
    })?;
    let first = parsed
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| PrimaryError {
            message: "响应 JSON 缺少 data[0] 图像项".to_string(),
            allow_chat_fallback: true,
        })?;

    let bytes = if let Some(b64) = first.get("b64_json").and_then(|v| v.as_str()) {
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| PrimaryError {
                message: format!("base64 图像解码失败: {e}"),
                allow_chat_fallback: false,
            })?
    } else if let Some(img_url) = first.get("url").and_then(|v| v.as_str()) {
        download_image(client, img_url, cancel)
            .await
            .map_err(|message| PrimaryError {
                message,
                allow_chat_fallback: false,
            })?
    } else {
        return Err(PrimaryError {
            message: "data[0] 既无 b64_json 也无 url".to_string(),
            allow_chat_fallback: true,
        });
    };

    Ok(GenerateOutput {
        bytes,
        mime: String::new(),
        width: req.width,
        height: req.height,
        seed: req.seed,
        provider_label: profile.name.clone(),
        model_used: model.to_string(),
    })
}

async fn call_chat_image_fallback(
    client: &reqwest::Client,
    base: &str,
    profile: &ImageGenProfile,
    model: &str,
    req: &GenerateRequest,
    mut cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    let url = format!("{base}/chat/completions");
    let body = json!({
        "model": model,
        "messages": [
            {
                "role": "user",
                "content": format!("Generate an image based on this prompt (aspect {}):\n{}", req.aspect, req.prompt)
            }
        ],
        "stream": false
    });
    let mut request = client.post(&url).json(&body);
    if !profile.api_key.trim().is_empty() {
        request = request.bearer_auth(profile.api_key.trim());
    }
    let resp = tokio::select! {
        r = request.send() => r.map_err(|e| format!("请求 {url} 失败: {e}"))?,
        _ = cancel.changed() => return Err("生图任务已取消".to_string()),
    };
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取回退响应失败: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "HTTP {}：{}",
            status.as_u16(),
            truncate_err(&text, 240)
        ));
    }
    let parsed: Value = serde_json::from_str(&text).map_err(|e| format!("解析 JSON 失败: {e}"))?;
    let content = parsed
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let bytes = extract_image_from_chat_content(client, content, cancel).await?;
    Ok(GenerateOutput {
        bytes,
        mime: String::new(),
        width: req.width,
        height: req.height,
        seed: req.seed,
        provider_label: profile.name.clone(),
        model_used: model.to_string(),
    })
}

async fn extract_image_from_chat_content(
    client: &reqwest::Client,
    content: &str,
    cancel: watch::Receiver<bool>,
) -> Result<Vec<u8>, String> {
    static RE_DATA_URL: OnceLock<Option<Regex>> = OnceLock::new();
    let re_data = RE_DATA_URL.get_or_init(|| {
        Regex::new(r"data:image/[a-zA-Z0-9.+-]+;base64,([A-Za-z0-9+/=\r\n]+)").ok()
    });
    if let Some(cap) = re_data.as_ref().and_then(|re| re.captures(content)) {
        let b64: String = cap[1].chars().filter(|c| !c.is_whitespace()).collect();
        return base64::engine::general_purpose::STANDARD
            .decode(&b64)
            .map_err(|e| format!("回退 data URL 解码失败: {e}"));
    }

    static RE_MD_IMG: OnceLock<Option<Regex>> = OnceLock::new();
    let re_md = RE_MD_IMG.get_or_init(|| Regex::new(r"!\[[^\]]*\]\((https?://[^)\s]+)\)").ok());
    if let Some(cap) = re_md.as_ref().and_then(|re| re.captures(content)) {
        return download_image(client, &cap[1], cancel).await;
    }

    Err("chat/completions 返回内容中未检测到图像 data URL 或链接".to_string())
}

async fn download_image(
    client: &reqwest::Client,
    url: &str,
    mut cancel: watch::Receiver<bool>,
) -> Result<Vec<u8>, String> {
    let resp = tokio::select! {
        r = client.get(url).send() => r.map_err(|e| format!("下载生成图像失败: {e}"))?,
        _ = cancel.changed() => return Err("生图任务已取消".to_string()),
    };
    if !resp.status().is_success() {
        return Err(format!("下载图像失败 HTTP {}", resp.status().as_u16()));
    }
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("读取图像字节失败: {e}"))
}

pub async fn probe(profile: &ImageGenProfile) -> Result<Value, String> {
    let base = trim_base(&profile.base_url);
    if base.is_empty() {
        return Err("base_url 不能为空".to_string());
    }
    let client = build_http_client(15)?;
    let url = format!("{base}/models");
    let mut req = client.get(&url);
    if !profile.api_key.trim().is_empty() {
        req = req.bearer_auth(profile.api_key.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("探测 {url} 失败: {e}"))?;
    let status = resp.status();
    let ok = status.is_success();
    let mut models: Vec<String> = Vec::new();
    if let Ok(v) = resp.json::<Value>().await {
        if let Some(arr) = v.get("data").and_then(|d| d.as_array()) {
            for item in arr.iter().take(60) {
                if let Some(id) = item.get("id").and_then(|x| x.as_str()) {
                    models.push(id.to_string());
                }
            }
        }
    }
    Ok(json!({
        "ok": ok,
        "http_status": status.as_u16(),
        "models": models,
        "message": if ok { format!("连通成功，拉取到 {} 个模型", models.len()) } else { format!("端点返回 HTTP {}", status.as_u16()) }
    }))
}

fn truncate_err(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_ref(ref_type: &str) -> (NaiReferenceItem, Vec<u8>) {
        (
            NaiReferenceItem {
                id: "r1".to_string(),
                name: "ref".to_string(),
                image_id: "img1".to_string(),
                ref_type: ref_type.to_string(),
                strength: 0.8,
                prefer_same_outfit: false,
                enabled: true,
            },
            vec![1, 2, 3],
        )
    }

    #[test]
    fn build_edits_prompt_differentiates_ref_types_and_preserves_explicit_tags() {
        let char_p = build_edits_prompt("moonlit library", &[mk_ref("character")]);
        assert!(char_p.contains("<image1>"));
        assert!(char_p.contains("do NOT copy the original pose"));
        assert!(char_p.ends_with("moonlit library"));

        let style_p = build_edits_prompt("cozy cafe", &[mk_ref("style")]);
        assert!(style_p.contains("art style, brushwork"));
        assert!(style_p.contains("do NOT copy the character"));

        let manual = build_edits_prompt("Put <image1> on a rooftop", &[mk_ref("character")]);
        assert_eq!(manual, "Put <image1> on a rooftop");
    }
}
