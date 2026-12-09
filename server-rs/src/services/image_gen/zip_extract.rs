// 零新增依赖的轻量 ZIP 图像解包器（NovelAI 返回单图 ZIP）与 PNG 工作流元数据读取器（ComfyUI）。
//
// 仅复用既有 flate2，避免给 Cargo.lock 引入外部 zip crate。
// 严格设 20 MiB 解压硬上限，防止恶意/畸形 ZIP 解压炸弹。
use flate2::read::{DeflateDecoder, ZlibDecoder};
use std::io::Read;

use crate::utils::image_sniff::sniff_image_mime;

const MAX_UNZIPPED_BYTES: usize = 20 * 1024 * 1024;
const LOCAL_HEADER_SIG: u32 = 0x0403_4b50;
const CENTRAL_DIR_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;

fn read_u16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(off)?, *b.get(off + 1)?]))
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *b.get(off)?,
        *b.get(off + 1)?,
        *b.get(off + 2)?,
        *b.get(off + 3)?,
    ]))
}

fn read_u32_be(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(off)?,
        *b.get(off + 1)?,
        *b.get(off + 2)?,
        *b.get(off + 3)?,
    ]))
}

/// 从 ZIP 字节流中提取第一张有效图像（PNG/JPEG/WebP/GIF）。
/// 若输入本身就是图像字节（某些公益站直接返回 PNG 而非 ZIP），直接透传返回。
pub fn extract_first_image_from_zip_or_raw(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if sniff_image_mime(bytes).is_some() {
        return Ok(bytes.to_vec());
    }
    if bytes.len() < 30 || read_u32(bytes, 0) != Some(LOCAL_HEADER_SIG) {
        return Err("响应既不是有效图像，也不是有效 ZIP 压缩包".to_string());
    }

    // 优先经 Central Directory 解析（完整支持 Data Descriptor bit 3）
    if let Ok(img) = extract_via_central_directory(bytes) {
        return Ok(img);
    }
    // 回退：顺序扫描 Local File Header
    extract_via_local_headers(bytes)
}

fn extract_via_central_directory(bytes: &[u8]) -> Result<Vec<u8>, String> {
    // 从末尾向前查找 End of Central Directory (EOCD)
    let search_start = bytes.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    for pos in (search_start..=bytes.len().saturating_sub(22)).rev() {
        if read_u32(bytes, pos) == Some(EOCD_SIG) {
            eocd_pos = Some(pos);
            break;
        }
    }
    let eocd = eocd_pos.ok_or_else(|| "未找到 ZIP EOCD 目录".to_string())?;
    let total_entries = read_u16(bytes, eocd + 10).ok_or("EOCD 损坏")? as usize;
    let cd_offset = read_u32(bytes, eocd + 16).ok_or("EOCD 偏移损坏")? as usize;

    let mut cursor = cd_offset;
    for _ in 0..total_entries {
        if read_u32(bytes, cursor) != Some(CENTRAL_DIR_SIG) {
            break;
        }
        let method = read_u16(bytes, cursor + 10).ok_or("CD 头损坏")?;
        let comp_size = read_u32(bytes, cursor + 20).ok_or("CD 尺寸损坏")? as usize;
        let uncomp_size = read_u32(bytes, cursor + 24).ok_or("CD 原始尺寸损坏")? as usize;
        let name_len = read_u16(bytes, cursor + 28).ok_or("CD 文件名长损坏")? as usize;
        let extra_len = read_u16(bytes, cursor + 30).ok_or("CD 扩展长损坏")? as usize;
        let comment_len = read_u16(bytes, cursor + 32).ok_or("CD 注释长损坏")? as usize;
        let local_off = read_u32(bytes, cursor + 42).ok_or("CD 本地偏移损坏")? as usize;
        cursor = cursor
            .saturating_add(46)
            .saturating_add(name_len)
            .saturating_add(extra_len)
            .saturating_add(comment_len);

        if uncomp_size > MAX_UNZIPPED_BYTES {
            return Err("ZIP 内图像超过 20MB 安全上限".to_string());
        }
        if read_u32(bytes, local_off) != Some(LOCAL_HEADER_SIG) {
            continue;
        }
        let lh_name_len = read_u16(bytes, local_off + 26).unwrap_or(0) as usize;
        let lh_extra_len = read_u16(bytes, local_off + 28).unwrap_or(0) as usize;
        let data_start = local_off + 30 + lh_name_len + lh_extra_len;
        let Some(slice) = bytes.get(data_start..data_start.saturating_add(comp_size)) else {
            continue;
        };
        if let Ok(decoded) = decompress_entry(method, slice) {
            if sniff_image_mime(&decoded).is_some() {
                return Ok(decoded);
            }
        }
    }
    Err("ZIP 中未找到有效图像文件".to_string())
}

fn extract_via_local_headers(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut off = 0usize;
    while off + 30 <= bytes.len() && read_u32(bytes, off) == Some(LOCAL_HEADER_SIG) {
        let method = read_u16(bytes, off + 8).unwrap_or(0);
        let comp_size = read_u32(bytes, off + 18).unwrap_or(0) as usize;
        let uncomp_size = read_u32(bytes, off + 22).unwrap_or(0) as usize;
        let name_len = read_u16(bytes, off + 26).unwrap_or(0) as usize;
        let extra_len = read_u16(bytes, off + 28).unwrap_or(0) as usize;
        if uncomp_size > MAX_UNZIPPED_BYTES {
            return Err("ZIP 内图像超过 20MB 安全上限".to_string());
        }
        let data_start = off + 30 + name_len + extra_len;
        if comp_size == 0 || data_start + comp_size > bytes.len() {
            break;
        }
        let slice = &bytes[data_start..data_start + comp_size];
        if let Ok(decoded) = decompress_entry(method, slice) {
            if sniff_image_mime(&decoded).is_some() {
                return Ok(decoded);
            }
        }
        off = data_start + comp_size;
    }
    Err("无法从 ZIP 中解出有效图像".to_string())
}

fn decompress_entry(method: u16, data: &[u8]) -> Result<Vec<u8>, String> {
    match method {
        0 => {
            if data.len() > MAX_UNZIPPED_BYTES {
                return Err("ZIP 条目超限".to_string());
            }
            Ok(data.to_vec())
        }
        8 => {
            let mut decoder = DeflateDecoder::new(data).take((MAX_UNZIPPED_BYTES + 1) as u64);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| format!("ZIP DEFLATE 解压失败: {e}"))?;
            if out.len() > MAX_UNZIPPED_BYTES {
                return Err("ZIP 解压后超出 20MB 安全上限".to_string());
            }
            Ok(out)
        }
        other => Err(format!("不支持的 ZIP 压缩算法: {other}")),
    }
}

/// 从 ComfyUI 生成的 PNG 原图中读取 `prompt`（API Format 工作流）或 `workflow` 文本块。
pub fn extract_comfy_prompt_from_png(bytes: &[u8]) -> Option<String> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 16 || &bytes[..8] != PNG_SIG {
        return None;
    }
    let mut off = 8usize;
    let mut workflow_fallback: Option<String> = None;
    while off + 12 <= bytes.len() {
        let len = read_u32_be(bytes, off)? as usize;
        let chunk_type = &bytes[off + 4..off + 8];
        let data_start = off + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end + 4 > bytes.len() {
            break;
        }
        let data = &bytes[data_start..data_end];
        if chunk_type == b"tEXt" {
            if let Some(nul) = data.iter().position(|&b| b == 0) {
                let key = std::str::from_utf8(&data[..nul]).unwrap_or("");
                let val = String::from_utf8_lossy(&data[nul + 1..]).to_string();
                if key == "prompt" && val.trim().starts_with('{') {
                    return Some(val);
                }
                if key == "workflow" && workflow_fallback.is_none() {
                    workflow_fallback = Some(val);
                }
            }
        } else if chunk_type == b"iTXt" {
            if let Some((key, val)) = parse_itxt_chunk(data) {
                if key == "prompt" && val.trim().starts_with('{') {
                    return Some(val);
                }
                if key == "workflow" && workflow_fallback.is_none() {
                    workflow_fallback = Some(val);
                }
            }
        } else if chunk_type == b"IEND" {
            break;
        }
        off = data_end + 4;
    }
    workflow_fallback
}

/// 从 PNG 原图中提取 SD WebUI (`parameters`)、NovelAI (`Description` / `Comment`) 或 ComfyUI (`prompt`) 内嵌生图元数据，供「吸收画风」提纯。
pub fn extract_png_prompt_metadata(bytes: &[u8]) -> Option<String> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 16 || &bytes[..8] != PNG_SIG {
        return None;
    }
    let mut off = 8usize;
    let mut parts: Vec<String> = Vec::new();
    while off + 12 <= bytes.len() {
        let len = read_u32_be(bytes, off)? as usize;
        let chunk_type = &bytes[off + 4..off + 8];
        let data_start = off + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end + 4 > bytes.len() {
            break;
        }
        let data = &bytes[data_start..data_end];
        let kv = if chunk_type == b"tEXt" {
            data.iter().position(|&b| b == 0).map(|nul| {
                (
                    String::from_utf8_lossy(&data[..nul]).to_string(),
                    String::from_utf8_lossy(&data[nul + 1..]).to_string(),
                )
            })
        } else if chunk_type == b"iTXt" {
            parse_itxt_chunk(data)
        } else {
            if chunk_type == b"IEND" {
                break;
            }
            None
        };
        if let Some((key, val)) = kv {
            if matches!(
                key.as_str(),
                "parameters" | "Description" | "Comment" | "prompt"
            ) {
                let snippet: String = val.trim().chars().take(2400).collect();
                if !snippet.is_empty() {
                    parts.push(format!("[{key}]\n{snippet}"));
                }
            }
        }
        off = data_end + 4;
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

fn parse_itxt_chunk(data: &[u8]) -> Option<(String, String)> {
    let nul1 = data.iter().position(|&b| b == 0)?;
    let key = std::str::from_utf8(&data[..nul1]).ok()?.to_string();
    let comp_flag = *data.get(nul1 + 1)?;
    let rest = data.get(nul1 + 3..)?;
    let nul2 = rest.iter().position(|&b| b == 0)?;
    let rest2 = rest.get(nul2 + 1..)?;
    let nul3 = rest2.iter().position(|&b| b == 0)?;
    let payload = rest2.get(nul3 + 1..)?;
    let text = if comp_flag == 1 {
        let mut dec = ZlibDecoder::new(payload).take(2 * 1024 * 1024);
        let mut out = String::new();
        dec.read_to_string(&mut out).ok()?;
        out
    } else {
        String::from_utf8_lossy(payload).to_string()
    };
    Some((key, text))
}
