// 五大生图引擎统一适配层：OpenAI 兼容 / Gemini 原生 / NovelAI / SD WebUI / ComfyUI。
pub mod comfyui;
pub mod gemini;
pub mod novelai;
pub mod openai;
pub mod sd_webui;

use image::codecs::jpeg::JpegEncoder;
use image::{GenericImageView, ImageFormat};
use serde_json::Value;
use std::io::Cursor;
use std::time::Duration;
use tokio::sync::watch;

use super::config::{
    ComfyWorkflowTemplate, ImageDisplayConfig, ImageGenProfile, ImageProviderKind,
    NaiReferenceItem, NaiVibeItem,
};
use crate::utils::image_sniff::sniff_image_mime;

#[derive(Debug, Clone)]
pub struct GenerateRequest {
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub aspect: String,
    pub seed: u64,
    pub active_vibes: Vec<NaiVibeItem>,
    pub active_references: Vec<(NaiReferenceItem, Vec<u8>)>,
    pub comfy_workflow: Option<ComfyWorkflowTemplate>,
    /// 局部重绘（Milestone C Inpaint）专用字段
    pub init_image: Option<Vec<u8>>,
    pub mask_image: Option<Vec<u8>>,
    pub denoising_strength: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct GenerateOutput {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    pub provider_label: String,
    pub model_used: String,
}

/// 可以补充服务商特有字段，但不能改变用户核对过的请求或把单张修改成批量生成。
fn merge_extra(body: &mut serde_json::Value, extra: &serde_json::Value) {
    if let (Some(out), Some(additions)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in additions {
            if out.contains_key(key)
                || matches!(
                    key.as_str(),
                    "n" | "n_samples"
                        | "n_iter"
                        | "batch_size"
                        | "num_images"
                        | "width"
                        | "height"
                        | "size"
                        | "model"
                        | "prompt"
                        | "negative_prompt"
                        | "steps"
                        | "images"
                        | "image"
                        | "init_images"
                        | "reference_image_multiple"
                        | "reference_strength_multiple"
                        | "director_reference_images"
                        | "override_settings"
                        | "hr_scale"
                        | "hr_resize_x"
                        | "hr_resize_y"
                        | "enable_hr"
                        | "mask"
                )
            {
                continue;
            }
            out.insert(key.clone(), value.clone());
        }
    }
}

pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(concat!("Kedai/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

/// 将画幅比例（如 "2:3" / "16:9"）映射为 64px 对齐的标准像素宽高。
pub fn dimensions_for_aspect(aspect: &str, fallback_w: u32, fallback_h: u32) -> (u32, u32) {
    match aspect.trim() {
        "2:3" => (832, 1216),
        "3:2" => (1216, 832),
        "1:1" => (1024, 1024),
        "16:9" => (1344, 768),
        "9:16" => (768, 1344),
        "4:3" => (1152, 896),
        "3:4" => (896, 1152),
        _ => (fallback_w.clamp(256, 4096), fallback_h.clamp(256, 4096)),
    }
}

fn align64(v: u32) -> u32 {
    let clamped = v.clamp(256, 4096);
    (((clamped + 32) / 64) * 64).clamp(256, 4096)
}

/// 结合画幅比例与引擎分辨率档位（fast / standard / hd / custom）计算 64px 对齐的实际像素宽高。
pub fn dimensions_for_profile(aspect: &str, profile: &ImageGenProfile) -> (u32, u32) {
    match profile
        .resolution_preset
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "custom" => (align64(profile.width), align64(profile.height)),
        "fast" => match aspect.trim() {
            "2:3" => (576, 832),
            "3:2" => (832, 576),
            "1:1" => (704, 704),
            "16:9" => (896, 512),
            "9:16" => (512, 896),
            "4:3" => (832, 640),
            "3:4" => (640, 832),
            _ => {
                let (w, h) = dimensions_for_aspect(aspect, profile.width, profile.height);
                (
                    align64(((w as f32) * 0.7).round() as u32),
                    align64(((h as f32) * 0.7).round() as u32),
                )
            }
        },
        "hd" => match aspect.trim() {
            "2:3" => (1024, 1536),
            "3:2" => (1536, 1024),
            "1:1" => (1280, 1280),
            "16:9" => (1664, 960),
            "9:16" => (960, 1664),
            "4:3" => (1472, 1152),
            "3:4" => (1152, 1472),
            _ => {
                let (w, h) = dimensions_for_aspect(aspect, profile.width, profile.height);
                (
                    align64(((w as f32) * 1.25).round() as u32),
                    align64(((h as f32) * 1.25).round() as u32),
                )
            }
        },
        _ => dimensions_for_aspect(aspect, profile.width, profile.height),
    }
}

/// 生成一个 32 位正随机种子（兼容 SD / NAI / ComfyUI 全部后端）。
pub fn random_seed() -> u64 {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    let v = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    u64::from(v.max(1))
}

/// 统一分发给 5 大引擎并执行可选落盘格式转码（original / png / jpeg / webp）。
pub async fn dispatch_generate(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    display: &ImageDisplayConfig,
    cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    if *cancel.borrow() {
        return Err("生图任务已取消".to_string());
    }

    let raw = match profile.provider {
        ImageProviderKind::OpenaiCompat => openai::generate(profile, req, cancel.clone()).await?,
        ImageProviderKind::GeminiNative => gemini::generate(profile, req, cancel.clone()).await?,
        ImageProviderKind::Novelai => novelai::generate(profile, req, cancel.clone()).await?,
        ImageProviderKind::SdWebui => sd_webui::generate(profile, req, cancel.clone()).await?,
        ImageProviderKind::Comfyui => comfyui::generate(profile, req, cancel.clone()).await?,
    };

    finalize_output(raw, display)
}

/// 探测指定引擎连通性与可用元数据（模型/采样器/LoRA 列表等）。
pub async fn probe_provider(profile: &ImageGenProfile) -> Result<Value, String> {
    match profile.provider {
        ImageProviderKind::SdWebui => sd_webui::probe(profile).await,
        ImageProviderKind::Comfyui => comfyui::probe(profile).await,
        ImageProviderKind::Novelai => novelai::probe(profile).await,
        ImageProviderKind::OpenaiCompat => openai::probe(profile).await,
        ImageProviderKind::GeminiNative => gemini::probe(profile).await,
    }
}

fn finalize_output(
    mut out: GenerateOutput,
    display: &ImageDisplayConfig,
) -> Result<GenerateOutput, String> {
    let detected_mime = sniff_image_mime(&out.bytes)
        .ok_or_else(|| "生图后端返回的不是有效图像字节（魔数校验未通过）".to_string())?;
    out.mime = detected_mime.to_string();

    // 始终用轻量头部探测真实图像宽高（不分配像素，保证宽高与实际落盘图一致）
    if let Ok(reader) = image::ImageReader::new(Cursor::new(&out.bytes)).with_guessed_format() {
        if let Ok((w, h)) = reader.into_dimensions() {
            out.width = w;
            out.height = h;
        }
    }

    let need_transcode = match display.output_format.as_str() {
        "png" => detected_mime != "image/png",
        "jpeg" => detected_mime != "image/jpeg",
        "webp" => detected_mime != "image/webp",
        _ => false,
    };

    if need_transcode {
        if let Ok(img) = crate::services::image_service::decode_bounded(&out.bytes) {
            let (w, h) = img.dimensions();
            out.width = w;
            out.height = h;
            if need_transcode {
                let mut buf = Vec::new();
                match display.output_format.as_str() {
                    "png" => {
                        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
                            .map_err(|e| format!("PNG 转码失败: {e}"))?;
                        out.bytes = buf;
                        out.mime = "image/png".to_string();
                    }
                    "jpeg" => {
                        let rgb = img.to_rgb8();
                        let mut enc = JpegEncoder::new_with_quality(
                            &mut buf,
                            display.jpeg_quality.clamp(50, 100),
                        );
                        enc.encode_image(&rgb)
                            .map_err(|e| format!("JPEG 转码失败: {e}"))?;
                        out.bytes = buf;
                        out.mime = "image/jpeg".to_string();
                    }
                    "webp" => {
                        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::WebP)
                            .map_err(|e| format!("WebP 转码失败: {e}"))?;
                        out.bytes = buf;
                        out.mime = "image/webp".to_string();
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_for_profile_respects_resolution_presets() {
        let mut p = ImageGenProfile::default();
        assert_eq!(dimensions_for_profile("2:3", &p), (832, 1216));

        p.resolution_preset = "fast".to_string();
        assert_eq!(dimensions_for_profile("2:3", &p), (576, 832));
        assert_eq!(dimensions_for_profile("1:1", &p), (704, 704));

        p.resolution_preset = "hd".to_string();
        assert_eq!(dimensions_for_profile("2:3", &p), (1024, 1536));

        p.resolution_preset = "custom".to_string();
        p.width = 600;
        p.height = 900;
        assert_eq!(dimensions_for_profile("2:3", &p), (576, 896));
    }
}
