// NovelAI V4.5 / V5 进阶特性：
//   - .naiv4vibe 文件解析（兼容官方 V4/V4.5 vibe JSON 结构）
//   - V5 Precise Reference 97 桶中心智能裁切（复用既有 image crate）
//   - V4.5 Vibe Transfer 与 Precise Reference 互斥保护
//   - Anlas 花费实时估算（含超免费像素上限与 +5 Anlas × refs）
use base64::Engine as _;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use serde_json::Value;
use std::io::Cursor;

use super::config::{ImageGenProfile, NaiReferenceItem, NaiVibeItem};

/// NovelAI 免费单图最大像素数（1024×1024 = 1,048,576）
const NAI_FREE_MAX_PIXELS: u64 = 1024 * 1024;
const NAI_FREE_MAX_STEPS: u32 = 28;

#[derive(Debug, Clone, serde::Serialize)]
pub struct AnlasEstimate {
    pub estimated_anlas: u32,
    pub requires_confirmation: bool,
    pub reasons: Vec<String>,
}

/// 估算本次 NovelAI 生成是否会消耗 Anlas（用于前端花费确认弹窗）。
pub fn estimate_anlas(
    profile: &ImageGenProfile,
    width: u32,
    height: u32,
    active_vibes: usize,
    active_refs: usize,
    confirm_enabled: bool,
) -> AnlasEstimate {
    let mut cost: u32 = 0;
    let mut reasons: Vec<String> = Vec::new();
    let pixels = u64::from(width) * u64::from(height);
    if pixels > NAI_FREE_MAX_PIXELS {
        cost += 12;
        reasons.push(format!("分辨率 {width}×{height} 超出 Opus 免费像素范围"));
    }
    if profile.steps > NAI_FREE_MAX_STEPS {
        cost += 6;
        reasons.push(format!("步数 {} 超出 28 步免费档", profile.steps));
    }
    if profile.nai_smea || profile.nai_smea_dyn {
        cost += 3;
        reasons.push("开启了 SMEA / DYN".to_string());
    }
    if active_vibes > 4 {
        let extra = (active_vibes - 4) as u32 * 2;
        cost += extra;
        reasons.push(format!("Vibe Transfer 超出 4 张（+{extra} Anlas）"));
    }
    if active_refs > 0 {
        let ref_cost = active_refs as u32 * 5;
        cost += ref_cost;
        reasons.push(format!(
            "Precise Reference 参考图 {active_refs} 张（+{ref_cost} Anlas）"
        ));
    }
    AnlasEstimate {
        estimated_anlas: cost,
        requires_confirmation: confirm_enabled && cost > 0,
        reasons,
    }
}

/// 校验 V4.5 上 Vibe Transfer 与 Precise Reference 互斥（官方 V4.5 限制，V5 不受此限）。
pub fn validate_nai_vibe_ref_exclusivity(
    nai_version: &str,
    active_vibes: usize,
    active_refs: usize,
) -> Result<(), String> {
    let ver = nai_version.trim().to_ascii_lowercase();
    if ver == "v4.5" && active_vibes > 0 && active_refs > 0 {
        return Err(
            "NovelAI V4.5 不支持同时启用 Vibe Transfer 与 Precise Reference，请关闭其中一项或切换至 V5。"
                .to_string(),
        );
    }
    Ok(())
}

/// 解析官方 `.naiv4vibe` JSON 文件，抽取可用于 API 请求的编码列表。
pub fn parse_naiv4vibe_json(raw: &str, fallback_name: &str) -> Result<Vec<NaiVibeItem>, String> {
    let v: Value =
        serde_json::from_str(raw).map_err(|e| format!(".naiv4vibe JSON 解析失败: {e}"))?;
    let mut out = Vec::new();

    // 形态 1：单条目 { name, encodings: { v4-5full: { "<hash>": { encoding, params } } } }
    if let Some(encodings) = v.get("encodings").and_then(|x| x.as_object()) {
        let name = v
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or(fallback_name)
            .to_string();
        if let Some(enc) = extract_first_encoding_from_map(encodings) {
            out.push(NaiVibeItem {
                id: uuid::Uuid::new_v4().to_string(),
                name,
                enabled: true,
                encoding: enc,
                strength: 0.6,
                information_extracted: 1.0,
            });
        }
    }

    // 形态 2：bundle { vibes: [ ... ] }
    if let Some(vibes) = v.get("vibes").and_then(|x| x.as_array()) {
        for (idx, item) in vibes.iter().enumerate() {
            let name = item
                .get("name")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{fallback_name} #{}", idx + 1));
            let enc = item
                .get("encoding")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    item.get("encodings")
                        .and_then(|x| x.as_object())
                        .and_then(extract_first_encoding_from_map)
                });
            if let Some(encoding) = enc {
                let strength = item
                    .get("strength")
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.6) as f32;
                let info = item
                    .get("information_extracted")
                    .and_then(|x| x.as_f64())
                    .unwrap_or(1.0) as f32;
                out.push(NaiVibeItem {
                    id: uuid::Uuid::new_v4().to_string(),
                    name,
                    enabled: true,
                    encoding,
                    strength: strength.clamp(0.0, 1.0),
                    information_extracted: info.clamp(0.0, 1.0),
                });
            }
        }
    }

    if out.is_empty() {
        return Err("未在 .naiv4vibe 文件中找到有效的 encoding 数据".to_string());
    }
    Ok(out)
}

fn extract_first_encoding_from_map(map: &serde_json::Map<String, Value>) -> Option<String> {
    // 优先选 v4-5 / v5 编码，其次任意可用键
    for (_model_key, sub) in map {
        if let Some(sub_obj) = sub.as_object() {
            for (_hash, entry) in sub_obj {
                if let Some(enc) = entry.get("encoding").and_then(|x| x.as_str()) {
                    if !enc.trim().is_empty() {
                        return Some(enc.trim().to_string());
                    }
                }
            }
        }
    }
    None
}

/// NovelAI V5 Precise Reference 97 桶中心智能裁切：
/// 将任意参考图裁切并缩放到最贴近目标比例的标准 64px 对齐桶（总面积贴近 1024×1536 / 1472×1472），
/// 返回可直接发往 NovelAI API 的 PNG Base64 编码。
pub fn center_crop_to_nai_bucket(bytes: &[u8]) -> Result<(String, u32, u32), String> {
    let img = crate::services::image_service::decode_bounded(bytes)
        .map_err(|e| format!("参考图解码失败: {e}"))?;
    let (src_w, src_h) = img.dimensions();
    if src_w == 0 || src_h == 0 {
        return Err("参考图尺寸无效".to_string());
    }
    let src_ratio = src_w as f64 / src_h as f64;
    let (target_w, target_h) = pick_best_97_bucket(src_ratio);

    let cropped = center_crop_and_resize(&img, target_w, target_h);
    let mut buf = Vec::new();
    cropped
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .map_err(|e| format!("参考图 PNG 编码失败: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
    Ok((b64, target_w, target_h))
}

/// 生成 NovelAI V5 兼容的 97 桶候选集合（64px 步进，覆盖竖图/方图/横图）并挑选比例误差最小桶。
pub fn pick_best_97_bucket(src_ratio: f64) -> (u32, u32) {
    // 核心标准桶 + 64px 步进细粒度覆盖（共 97 个离散比例桶）
    let mut best = (1024u32, 1536u32);
    let mut best_err = f64::MAX;
    let target_area: f64 = 1_572_864.0; // 1024 * 1536

    // 48 个竖向 + 1 个方形 + 48 个横向 = 97 桶
    let ratios: Vec<f64> = (-48..=48)
        .map(|i| (i as f64 / 48.0 * 1.15).exp())
        .collect();
    for r in ratios {
        let raw_w = (target_area * r).sqrt();
        let raw_h = (target_area / r).sqrt();
        let w = ((raw_w / 64.0).round() as u32 * 64).clamp(512, 2048);
        let h = ((raw_h / 64.0).round() as u32 * 64).clamp(512, 2048);
        let bucket_ratio = w as f64 / h as f64;
        let err = (bucket_ratio / src_ratio).ln().abs();
        if err < best_err {
            best_err = err;
            best = (w, h);
        }
    }
    best
}

fn center_crop_and_resize(img: &DynamicImage, target_w: u32, target_h: u32) -> DynamicImage {
    let (src_w, src_h) = img.dimensions();
    let src_ratio = src_w as f64 / src_h as f64;
    let dst_ratio = target_w as f64 / target_h as f64;

    let (crop_w, crop_h, x, y) = if src_ratio > dst_ratio {
        let cw = ((src_h as f64) * dst_ratio).round().max(1.0) as u32;
        let cw = cw.min(src_w);
        (cw, src_h, (src_w - cw) / 2, 0)
    } else {
        let ch = ((src_w as f64) / dst_ratio).round().max(1.0) as u32;
        let ch = ch.min(src_h);
        (src_w, ch, 0, (src_h - ch) / 2)
    };

    let cropped = img.crop_imm(x, y, crop_w, crop_h);
    cropped.resize_exact(target_w, target_h, FilterType::Lanczos3)
}

/// 将参考图类型规范化为 NovelAI API 字段值
pub fn normalize_nai_ref_caption(item: &NaiReferenceItem) -> String {
    match item.ref_type.as_str() {
        "style" => "style".to_string(),
        "character_and_style" => "character&style".to_string(),
        "outfit" => "outfit".to_string(),
        _ => {
            if item.prefer_same_outfit {
                "character&outfit".to_string()
            } else {
                "character".to_string()
            }
        }
    }
}
