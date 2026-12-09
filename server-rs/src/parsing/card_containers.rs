// 角色卡高级容器与导出工具(L1 老层 · parsing):
//   1. CHARX ZIP 容器读取(PK\x03\x04):读根目录 card.json + 解析 data.assets[] 的
//      `embeded://` / `embedded://` / `__asset:` 三前缀,提取主头像 icon(优先 name=main)。
//      纯 Rust + 既有 flate2(零新增 crate,双 Cargo.lock 零漂移),内置 Zip Slip 与 Zip Bomb 护栏。
//   2. V1 → V2 字段迁移:creatorcomment → creator_notes(不覆盖已有非空值)。
//   3. PNG 双写导出(embed_card_in_png):剔除旧 chara/ccv3 块,在 IEND 前同时写入
//      V2(`chara`) 与 V3(`ccv3`) 两个 base64 tEXt 块,对齐上游 SillyTavern 导出契约。
use base64::Engine;
use flate2::read::DeflateDecoder;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;

use super::character_card::{fallback_name, finalize_card, ParsedCard};

/// CHARX 单文件最大解压体积(16 MiB)
const MAX_CHARX_ENTRY_BYTES: usize = 16 * 1024 * 1024;
/// CHARX 归档累计最大解压体积(64 MiB)
const MAX_CHARX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

pub(crate) const ZIP_LOCAL_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
const ZIP_CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
const ZIP_EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// 最小合法 1×1 透明 PNG(当角色无 PNG 头像时作为导出载体兜底)。
const FALLBACK_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG sig
    0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R', // IHDR
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // 1x1
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, // RGBA + CRC
    0x00, 0x00, 0x00, 0x0A, b'I', b'D', b'A', b'T', // IDAT
    0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, // zlib 1x1 transparent
    0x0D, 0x0A, 0x2D, 0xB4, // IDAT CRC
    0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', // IEND
    0xAE, 0x42, 0x60, 0x82, // IEND CRC
];

/// V1 → V2 兼容迁移:`creatorcomment` → `creator_notes`(顶层与 data 均兼容,不覆盖已有非空值)。
pub fn migrate_v1_fields(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        let comment = obj
            .get("creatorcomment")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        if let Some(text) = comment {
            let needs_notes = obj
                .get("creator_notes")
                .and_then(|x| x.as_str())
                .map(str::is_empty)
                .unwrap_or(true);
            if needs_notes {
                obj.insert("creator_notes".into(), Value::String(text));
            }
        }
        if let Some(data_obj) = obj.get_mut("data").and_then(|d| d.as_object_mut()) {
            let d_comment = data_obj
                .get("creatorcomment")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            if let Some(text) = d_comment {
                let needs_notes = data_obj
                    .get("creator_notes")
                    .and_then(|x| x.as_str())
                    .map(str::is_empty)
                    .unwrap_or(true);
                if needs_notes {
                    data_obj.insert("creator_notes".into(), Value::String(text));
                }
            }
        }
    }
}

/// 校验 ZIP 内部相对路径安全性(防 Zip Slip:拒绝 `..`、前导 `/` `\`、盘符 `:` 与 NUL)。
pub fn sanitize_zip_entry_path(raw: &str) -> Option<String> {
    let normalized = raw.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.contains('\0')
        || normalized.contains(':')
    {
        return None;
    }
    let mut parts = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// 剥离 CHARX 资产 URI 的三种兼容前缀(`embeded://` 单 d、`embedded://` 双 d、`__asset:`)。
pub fn strip_charx_asset_prefix(uri: &str) -> Option<&str> {
    let t = uri.trim();
    t.strip_prefix("embeded://")
        .or_else(|| t.strip_prefix("embedded://"))
        .or_else(|| t.strip_prefix("__asset:"))
}

/// 解码 ZIP 条目文件名：优先 UTF-8；若未置 UTF-8 标志且非合法 UTF-8，回退 GB18030（兼容 Windows 中文压缩包）。
fn decode_zip_entry_name(raw: &[u8], flags: u16) -> String {
    let utf8_flag = (flags & (1 << 11)) != 0;
    if utf8_flag || std::str::from_utf8(raw).is_ok() {
        return String::from_utf8_lossy(raw).into_owned();
    }
    let (decoded, _, _) = encoding_rs::GB18030.decode(raw);
    decoded.into_owned()
}

/// 按路径过滤器读取 ZIP 容器中的条目(Stored=0 与 Deflate=8),含 Zip Slip 与 Zip Bomb 防护。
/// 不命中的条目在解压前直接跳过(避免 ST 备份 ZIP 中的 backups/、thumbnails/、secrets.json 占用内存)。
pub fn read_zip_entries_filtered<F>(
    buf: &[u8],
    max_entry_bytes: usize,
    max_total_bytes: usize,
    mut keep: F,
) -> Result<HashMap<String, Vec<u8>>, String>
where
    F: FnMut(&str) -> bool,
{
    let mut files = HashMap::new();
    let mut total_bytes = 0usize;

    // 优先经 EOCD → Central Directory 读取(完整支持 data descriptor / 压缩尺寸=0 的标准 ZIP)
    if let Some(eocd_pos) = find_eocd(buf) {
        if eocd_pos + 22 <= buf.len() {
            let cd_size = read_u32_le(buf, eocd_pos + 12) as usize;
            let cd_offset = read_u32_le(buf, eocd_pos + 16) as usize;
            let cd_end = cd_offset.saturating_add(cd_size).min(buf.len());
            let mut pos = cd_offset;
            while pos + 46 <= cd_end && buf[pos..pos + 4] == ZIP_CD_SIG {
                let flags = read_u16_le(buf, pos + 8);
                let method = read_u16_le(buf, pos + 10);
                let comp_size = read_u32_le(buf, pos + 20) as usize;
                let uncomp_size = read_u32_le(buf, pos + 24) as usize;
                let name_len = read_u16_le(buf, pos + 28) as usize;
                let extra_len = read_u16_le(buf, pos + 30) as usize;
                let comment_len = read_u16_le(buf, pos + 32) as usize;
                let local_offset = read_u32_le(buf, pos + 42) as usize;

                let name_start = pos + 46;
                let name_end = name_start.saturating_add(name_len);
                if name_end > cd_end {
                    break;
                }
                let raw_name = decode_zip_entry_name(&buf[name_start..name_end], flags);
                pos = name_end
                    .saturating_add(extra_len)
                    .saturating_add(comment_len);

                if raw_name.ends_with('/') {
                    continue;
                }
                let Some(safe_path) = sanitize_zip_entry_path(&raw_name) else {
                    return Err(format!("ZIP 包含不安全路径(已拦截): {raw_name}"));
                };
                if !keep(&safe_path) {
                    continue;
                }
                if uncomp_size > max_entry_bytes {
                    return Err(format!(
                        "ZIP 单个条目超过上限({} MB): {safe_path}",
                        max_entry_bytes / (1024 * 1024)
                    ));
                }
                let data =
                    extract_local_entry(buf, local_offset, method, comp_size, max_entry_bytes)?;
                total_bytes = total_bytes.saturating_add(data.len());
                if total_bytes > max_total_bytes {
                    return Err(format!(
                        "ZIP 累计解压体积超过上限({} MB)",
                        max_total_bytes / (1024 * 1024)
                    ));
                }
                files.insert(safe_path, data);
            }
            return Ok(files);
        }
    }
    Err("文件不是有效的 ZIP 归档(缺少 Central Directory)".into())
}

/// 读取 CHARX ZIP 容器中的所有文件(Stored=0 与 Deflate=8),含 Zip Slip 与 Zip Bomb 防护。
fn read_zip_entries(buf: &[u8]) -> Result<HashMap<String, Vec<u8>>, String> {
    read_zip_entries_filtered(buf, MAX_CHARX_ENTRY_BYTES, MAX_CHARX_TOTAL_BYTES, |_| true)
}

fn find_eocd(buf: &[u8]) -> Option<usize> {
    if buf.len() < 22 {
        return None;
    }
    let min_pos = buf.len().saturating_sub(22 + 65535);
    let mut pos = buf.len() - 22;
    loop {
        if buf[pos..pos + 4] == ZIP_EOCD_SIG {
            return Some(pos);
        }
        if pos <= min_pos {
            break;
        }
        pos -= 1;
    }
    None
}

fn extract_local_entry(
    buf: &[u8],
    local_offset: usize,
    method: u16,
    comp_size: usize,
    max_entry_bytes: usize,
) -> Result<Vec<u8>, String> {
    if local_offset + 30 > buf.len() || buf[local_offset..local_offset + 4] != ZIP_LOCAL_SIG {
        return Err("ZIP 本地文件头损坏".into());
    }
    let name_len = read_u16_le(buf, local_offset + 26) as usize;
    let extra_len = read_u16_le(buf, local_offset + 28) as usize;
    let data_start = local_offset + 30 + name_len + extra_len;
    let data_end = data_start.saturating_add(comp_size);
    if data_end > buf.len() {
        return Err("ZIP 条目数据越界".into());
    }
    let slice = &buf[data_start..data_end];
    match method {
        0 => {
            if slice.len() > max_entry_bytes {
                return Err("ZIP 条目超过大小上限".into());
            }
            Ok(slice.to_vec())
        }
        8 => {
            let mut dec = DeflateDecoder::new(slice).take((max_entry_bytes + 1) as u64);
            let mut out = Vec::new();
            dec.read_to_end(&mut out)
                .map_err(|e| format!("ZIP Deflate 解压失败: {e}"))?;
            if out.len() > max_entry_bytes {
                return Err("ZIP 条目解压后超过大小上限".into());
            }
            Ok(out)
        }
        other => Err(format!("ZIP 不支持的压缩方式: {other}")),
    }
}

fn read_u16_le(buf: &[u8], pos: usize) -> u16 {
    u16::from_le_bytes([buf[pos], buf[pos + 1]])
}

fn read_u32_le(buf: &[u8], pos: usize) -> u32 {
    u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]])
}

/// 解析 `.charx` ZIP 角色卡容器:读 `card.json` + 按 `data.assets[]` 提取主头像(`icon` + 优先 `main`)。
pub fn parse_charx_card(buffer: &[u8], original_name: &str) -> Result<ParsedCard, String> {
    let entries = read_zip_entries(buffer)?;
    let card_bytes = entries
        .get("card.json")
        .ok_or_else(|| format!("无法解析 CHARX \"{original_name}\":压缩包根目录缺少 card.json"))?;
    let card_text = String::from_utf8_lossy(card_bytes);
    let raw_json: Value = serde_json::from_str(card_text.trim())
        .map_err(|e| format!("无法解析 CHARX \"{original_name}\" 中的 card.json: {e}"))?;
    if !raw_json.is_object() {
        return Err(format!(
            "CHARX \"{original_name}\" 的 card.json 顶层必须为 JSON 对象"
        ));
    }
    let data = finalize_card(raw_json);
    let name = fallback_name(&data, original_name);
    let avatar = pick_charx_icon(&data, &entries);
    Ok(ParsedCard { data, name, avatar })
}

/// 从 `data.assets[]` 中按优先级选取主头像:
/// 1) `type == "icon" && name == "main"`
/// 2) 首个 `type == "icon"`
fn pick_charx_icon(card: &Value, entries: &HashMap<String, Vec<u8>>) -> Option<Vec<u8>> {
    let assets = card
        .get("data")
        .and_then(|d| d.get("assets"))
        .or_else(|| card.get("assets"))
        .and_then(|a| a.as_array())?;

    let mut fallback_icon: Option<Vec<u8>> = None;
    for asset in assets {
        let obj = asset.as_object()?;
        let kind = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if !kind.eq_ignore_ascii_case("icon") {
            continue;
        }
        let uri = obj.get("uri").and_then(|v| v.as_str()).unwrap_or("");
        let Some(rel) = strip_charx_asset_prefix(uri) else {
            continue;
        };
        let Some(safe_path) = sanitize_zip_entry_path(rel) else {
            continue;
        };
        let Some(bytes) = entries.get(&safe_path) else {
            continue;
        };
        let is_main = obj
            .get("name")
            .and_then(|v| v.as_str())
            .map(|n| n.eq_ignore_ascii_case("main"))
            .unwrap_or(false);
        if is_main {
            return Some(bytes.clone());
        }
        if fallback_icon.is_none() {
            fallback_icon = Some(bytes.clone());
        }
    }
    fallback_icon
}

// ===================== PNG 双写导出(chara + ccv3) =====================

/// 将角色卡 JSON 双写嵌入 PNG 的 `tEXt` 块(`chara` V2 + `ccv3` V3),插在 `IEND` 之前。
/// 若传入源图不是合法 PNG(例如 JSON 卡无头像或头像为 JPEG/WebP),自动回退 1×1 透明 PNG 载体。
pub fn embed_card_in_png(base_png: Option<&[u8]>, card_raw: &Value) -> Result<Vec<u8>, String> {
    let png = match base_png {
        Some(b) if b.len() >= 8 && b[..8] == PNG_SIG => b,
        _ => FALLBACK_1X1_PNG,
    };

    // 构造 V2 与 V3 两个 payload(V3 与 V2 同构,仅切换 spec/spec_version)
    let v2 = build_v2_export_payload(card_raw);
    let mut v3 = v2.clone();
    if let Some(obj) = v3.as_object_mut() {
        obj.insert("spec".into(), json!("chara_card_v3"));
        obj.insert("spec_version".into(), json!("3.0"));
    }

    let v2_b64 = base64::engine::general_purpose::STANDARD
        .encode(serde_json::to_vec(&v2).map_err(|e| format!("序列化 V2 角色卡失败: {e}"))?);
    let v3_b64 = base64::engine::general_purpose::STANDARD
        .encode(serde_json::to_vec(&v3).map_err(|e| format!("序列化 V3 角色卡失败: {e}"))?);

    let chara_chunk = build_png_text_chunk("chara", &v2_b64);
    let ccv3_chunk = build_png_text_chunk("ccv3", &v3_b64);

    let mut out = Vec::with_capacity(png.len() + chara_chunk.len() + ccv3_chunk.len());
    out.extend_from_slice(&PNG_SIG);

    let mut pos = 8usize;
    let mut inserted = false;
    while pos + 8 <= png.len() {
        let len = u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
        let ctype = &png[pos + 4..pos + 8];
        let data_start = pos + 8;
        let chunk_end = data_start.saturating_add(len).saturating_add(4);
        if chunk_end > png.len() {
            return Err("源 PNG 块结构截断".into());
        }
        // 剔除旧的 chara / ccv3 tEXt/iTXt 块
        if ctype == b"tEXt" || ctype == b"iTXt" {
            let payload = &png[data_start..data_start + len];
            if let Some(nul) = payload.iter().position(|&b| b == 0) {
                let kw = String::from_utf8_lossy(&payload[..nul]);
                if kw.eq_ignore_ascii_case("chara") || kw.eq_ignore_ascii_case("ccv3") {
                    pos = chunk_end;
                    continue;
                }
            }
        }
        if ctype == b"IEND" && !inserted {
            out.extend_from_slice(&chara_chunk);
            out.extend_from_slice(&ccv3_chunk);
            inserted = true;
        }
        out.extend_from_slice(&png[pos..chunk_end]);
        pos = chunk_end;
    }
    if !inserted {
        out.extend_from_slice(&chara_chunk);
        out.extend_from_slice(&ccv3_chunk);
        // 兜底补齐 IEND
        out.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]);
    }
    Ok(out)
}

fn build_v2_export_payload(raw: &Value) -> Value {
    let mut v = raw.clone();
    migrate_v1_fields(&mut v);
    let Some(obj) = v.as_object_mut() else {
        return json!({ "spec": "chara_card_v2", "spec_version": "2.0", "data": {} });
    };
    obj.insert("spec".into(), json!("chara_card_v2"));
    obj.insert("spec_version".into(), json!("2.0"));
    if !obj.get("data").map(|d| d.is_object()).unwrap_or(false) {
        let mut data_map = serde_json::Map::new();
        for (k, val) in obj.iter() {
            if k != "spec" && k != "spec_version" && k != "data" {
                data_map.insert(k.clone(), val.clone());
            }
        }
        obj.insert("data".into(), Value::Object(data_map));
    }
    v
}

fn build_png_text_chunk(keyword: &str, value: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(keyword.len() + 1 + value.len());
    data.extend_from_slice(keyword.as_bytes());
    data.push(0);
    data.extend_from_slice(value.as_bytes());

    let mut chunk = Vec::with_capacity(12 + data.len());
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(b"tEXt");
    chunk.extend_from_slice(&data);
    let crc = png_crc32(b"tEXt", &data);
    chunk.extend_from_slice(&crc.to_be_bytes());
    chunk
}

fn png_crc32(chunk_type: &[u8], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsing::character_card::parse_character_card;
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use std::io::Write;

    /// 构造最小标准 ZIP 归档(支持 Stored=0 与 Deflate=8)供测试使用。
    fn build_test_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut cd = Vec::new();
        for (name, raw, compress) in entries {
            let local_offset = buf.len() as u32;
            let (method, payload): (u16, Vec<u8>) = if *compress {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(raw).unwrap();
                (8, enc.finish().unwrap())
            } else {
                (0, raw.to_vec())
            };
            let name_bytes = name.as_bytes();
            let comp_len = payload.len() as u32;
            let uncomp_len = raw.len() as u32;
            // Local file header
            buf.extend_from_slice(&ZIP_LOCAL_SIG);
            buf.extend_from_slice(&20u16.to_le_bytes()); // version
            buf.extend_from_slice(&0u16.to_le_bytes()); // flags
            buf.extend_from_slice(&method.to_le_bytes());
            buf.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
            buf.extend_from_slice(&0u32.to_le_bytes()); // crc
            buf.extend_from_slice(&comp_len.to_le_bytes());
            buf.extend_from_slice(&uncomp_len.to_le_bytes());
            buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
            buf.extend_from_slice(name_bytes);
            buf.extend_from_slice(&payload);

            // Central directory header
            cd.extend_from_slice(&ZIP_CD_SIG);
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&comp_len.to_le_bytes());
            cd.extend_from_slice(&uncomp_len.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_offset = buf.len() as u32;
        let cd_size = cd.len() as u32;
        buf.extend_from_slice(&cd);
        // EOCD
        buf.extend_from_slice(&ZIP_EOCD_SIG);
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        buf.extend_from_slice(&cd_size.to_le_bytes());
        buf.extend_from_slice(&cd_offset.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf
    }

    #[test]
    fn charx_parses_deflated_card_and_embeded_main_icon() {
        let card_json = serde_json::to_vec(&json!({
            "spec": "chara_card_v3",
            "spec_version": "3.0",
            "data": {
                "name": "星野",
                "description": "CHARX 测试角色",
                "first_mes": "你好！",
                "assets": [
                    { "type": "icon", "name": "alt", "ext": "png", "uri": "__asset:assets/icon/alt.png" },
                    { "type": "icon", "name": "main", "ext": "png", "uri": "embeded://assets/icon/main.png" }
                ]
            }
        }))
        .unwrap();
        let zip = build_test_zip(&[
            ("card.json", &card_json, true),
            ("assets/icon/alt.png", b"ALT_ICON", false),
            ("assets/icon/main.png", FALLBACK_1X1_PNG, true),
        ]);
        let parsed = parse_character_card(&zip, "hoshino.charx").expect("应解析 CHARX");
        assert_eq!(parsed.name, "星野");
        assert_eq!(parsed.data["description"], json!("CHARX 测试角色"));
        assert_eq!(parsed.avatar.as_deref(), Some(FALLBACK_1X1_PNG));
    }

    #[test]
    fn charx_rejects_zip_slip_paths() {
        let zip = build_test_zip(&[("../evil.txt", b"boom", false)]);
        let err = parse_charx_card(&zip, "bad.charx").unwrap_err();
        assert!(err.contains("不安全路径"), "err: {err}");
    }

    #[test]
    fn png_dual_write_embeds_both_chara_and_ccv3_before_iend() {
        let card = json!({
            "name": "双写卡",
            "description": "测试正文",
            "creatorcomment": "V1 作者注",
            "first_mes": "开场白"
        });
        let png = embed_card_in_png(None, &card).expect("应生成双写 PNG");
        // 同时包含 chara 与 ccv3 两个 tEXt 块
        let raw_str = String::from_utf8_lossy(&png);
        assert!(raw_str.contains("tEXtchara\0"));
        assert!(raw_str.contains("tEXtccv3\0"));

        // 回读验证:ccv3 优先且 V1 creatorcomment 已映射 creator_notes
        let parsed = parse_character_card(&png, "dual.png").expect("双写 PNG 应可回读");
        assert_eq!(parsed.name, "双写卡");
        assert_eq!(parsed.data["spec"], json!("chara_card_v3"));
        assert_eq!(parsed.data["creator_notes"], json!("V1 作者注"));
    }
}
