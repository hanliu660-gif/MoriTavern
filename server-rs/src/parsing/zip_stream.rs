//! 磁盘流式 ZIP/ZIP64 只读索引与按需单条目解压器（L1 parsing 层，零新增依赖）。
//!
//! 专为 2 GB–10 GB 超大 SillyDroid / SillyTavern 备份包设计：
//! - 索引阶段仅读取文件末尾 64 KiB 定位 EOCD / ZIP64 EOCD，再顺序扫描 Central Directory 元数据，
//!   整个 2 GB ZIP 的索引常驻内存仅 ~1 MB；
//! - 解压阶段通过 `Seek` 精准定位单个条目、按需解压后立刻释放，峰值内存仅等于当前单文件体积；
//! - 完整支持 ZIP32 与 ZIP64（>4 GB 偏移或 >65535 条目）、Stored(0) / Deflate(8)、
//!   UTF-8 / GB18030 中文文件名，内置 Zip Slip 与 Zip Bomb 防护。

use flate2::read::DeflateDecoder;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::card_containers::sanitize_zip_entry_path;

const ZIP_LOCAL_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
const ZIP_CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
const ZIP_EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
const ZIP64_LOCATOR_SIG: [u8; 4] = [0x50, 0x4B, 0x06, 0x07];
const ZIP64_EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x06, 0x06];
const MAX_EOCD_SEARCH: u64 = 65535 + 22 + 64;

#[derive(Debug, Clone)]
pub struct ZipStreamEntryMeta {
    pub path: String,
    pub method: u16,
    pub comp_size: u64,
    pub uncomp_size: u64,
    pub local_header_offset: u64,
}

fn r_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn r_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn r_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}

fn decode_name(raw: &[u8], flags: u16) -> String {
    let utf8_flag = (flags & (1 << 11)) != 0;
    if utf8_flag || std::str::from_utf8(raw).is_ok() {
        return String::from_utf8_lossy(raw).into_owned();
    }
    let (decoded, _, _) = encoding_rs::GB18030.decode(raw);
    decoded.into_owned()
}

/// 解析 ZIP64 扩展字段（Header ID = 0x0001），回填 0xFFFFFFFF 哨兵值。
fn apply_zip64_extra(
    extra: &[u8],
    uncomp_size: &mut u64,
    comp_size: &mut u64,
    local_offset: &mut u64,
) {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let header_id = r_u16(extra, pos);
        let data_size = r_u16(extra, pos + 2) as usize;
        pos += 4;
        if pos + data_size > extra.len() {
            break;
        }
        if header_id == 0x0001 {
            let chunk = &extra[pos..pos + data_size];
            let mut c = 0usize;
            if *uncomp_size == 0xFFFF_FFFF && c + 8 <= chunk.len() {
                *uncomp_size = r_u64(chunk, c);
                c += 8;
            }
            if *comp_size == 0xFFFF_FFFF && c + 8 <= chunk.len() {
                *comp_size = r_u64(chunk, c);
                c += 8;
            }
            if *local_offset == 0xFFFF_FFFF && c + 8 <= chunk.len() {
                *local_offset = r_u64(chunk, c);
            }
            return;
        }
        pos += data_size;
    }
}

/// 从磁盘 ZIP/ZIP64 文件读取 Central Directory 元数据列表（不解压任何正文，不加载整包到内存）。
pub fn index_zip_file(path: &Path) -> Result<Vec<ZipStreamEntryMeta>, String> {
    let mut file = File::open(path).map_err(|e| format!("无法打开 ZIP 文件: {e}"))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("读取 ZIP 文件大小失败: {e}"))?
        .len();
    if file_len < 22 {
        return Err("无效 ZIP 文件（体积过小）".into());
    }

    let tail_len = file_len.min(MAX_EOCD_SEARCH) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| format!("定位 ZIP 尾部失败: {e}"))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| format!("读取 ZIP 尾部失败: {e}"))?;

    // 从后向前查找 EOCD (PK\x05\x06)
    let mut eocd_rel: Option<usize> = None;
    for i in (0..=tail.len().saturating_sub(22)).rev() {
        if tail[i..i + 4] == ZIP_EOCD_SIG {
            let comment_len = r_u16(&tail, i + 20) as usize;
            if i + 22 + comment_len == tail.len() {
                eocd_rel = Some(i);
                break;
            }
        }
    }
    let eocd_rel = eocd_rel
        .ok_or_else(|| "未找到 ZIP 结束目录标记（文件可能未完整写入或不是标准 ZIP）".to_string())?;
    let eocd_abs = tail_start + eocd_rel as u64;

    let mut cd_size = r_u32(&tail, eocd_rel + 12) as u64;
    let mut cd_offset = r_u32(&tail, eocd_rel + 16) as u64;

    // 若为 ZIP64，查找紧邻 EOCD 前 20 字节的 ZIP64 EOCD Locator (PK\x06\x07)
    if (cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF) && eocd_abs >= 20 {
        let mut loc = [0u8; 20];
        file.seek(SeekFrom::Start(eocd_abs - 20))
            .map_err(|e| format!("读取 ZIP64 定位器失败: {e}"))?;
        file.read_exact(&mut loc)
            .map_err(|e| format!("读取 ZIP64 定位器失败: {e}"))?;
        if loc[0..4] == ZIP64_LOCATOR_SIG {
            let z64_eocd_off = r_u64(&loc, 8);
            if z64_eocd_off + 56 <= file_len {
                let mut z64 = [0u8; 56];
                file.seek(SeekFrom::Start(z64_eocd_off))
                    .map_err(|e| format!("读取 ZIP64 目录尾失败: {e}"))?;
                file.read_exact(&mut z64)
                    .map_err(|e| format!("读取 ZIP64 目录尾失败: {e}"))?;
                if z64[0..4] == ZIP64_EOCD_SIG {
                    cd_size = r_u64(&z64, 40);
                    cd_offset = r_u64(&z64, 48);
                }
            }
        }
    }

    if cd_offset >= file_len || cd_size > 256 * 1024 * 1024 {
        return Err("ZIP 中央目录偏移或体积异常".into());
    }
    let cd_read_len = cd_size.min(file_len - cd_offset) as usize;
    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| format!("定位 ZIP 中央目录失败: {e}"))?;
    let mut cd_buf = vec![0u8; cd_read_len];
    file.read_exact(&mut cd_buf)
        .map_err(|e| format!("读取 ZIP 中央目录失败: {e}"))?;

    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos + 46 <= cd_buf.len() && cd_buf[pos..pos + 4] == ZIP_CD_SIG {
        let flags = r_u16(&cd_buf, pos + 8);
        let method = r_u16(&cd_buf, pos + 10);
        let mut comp_size = r_u32(&cd_buf, pos + 20) as u64;
        let mut uncomp_size = r_u32(&cd_buf, pos + 24) as u64;
        let name_len = r_u16(&cd_buf, pos + 28) as usize;
        let extra_len = r_u16(&cd_buf, pos + 30) as usize;
        let comment_len = r_u16(&cd_buf, pos + 32) as usize;
        let mut local_offset = r_u32(&cd_buf, pos + 42) as u64;

        let name_start = pos + 46;
        let name_end = name_start.saturating_add(name_len);
        let extra_end = name_end.saturating_add(extra_len);
        if extra_end > cd_buf.len() {
            break;
        }
        let raw_name = decode_name(&cd_buf[name_start..name_end], flags);
        if uncomp_size == 0xFFFF_FFFF || comp_size == 0xFFFF_FFFF || local_offset == 0xFFFF_FFFF {
            apply_zip64_extra(
                &cd_buf[name_end..extra_end],
                &mut uncomp_size,
                &mut comp_size,
                &mut local_offset,
            );
        }
        pos = extra_end.saturating_add(comment_len);

        if raw_name.ends_with('/') || raw_name.ends_with('\\') {
            continue;
        }
        let Some(clean_path) = sanitize_zip_entry_path(&raw_name) else {
            continue;
        };
        entries.push(ZipStreamEntryMeta {
            path: clean_path,
            method,
            comp_size,
            uncomp_size,
            local_header_offset: local_offset,
        });
    }

    Ok(entries)
}

/// 从已打开的磁盘 ZIP 文件按需流式解压单个条目（硬限制 `max_entry_bytes` 防 Zip Bomb）。
pub fn extract_zip_entry(
    file: &mut File,
    meta: &ZipStreamEntryMeta,
    max_entry_bytes: usize,
) -> Result<Vec<u8>, String> {
    if meta.uncomp_size > max_entry_bytes as u64 {
        return Err(format!(
            "条目 {} 体积（{} MB）超过单文件安全上限",
            meta.path,
            meta.uncomp_size / (1024 * 1024)
        ));
    }

    file.seek(SeekFrom::Start(meta.local_header_offset))
        .map_err(|e| format!("定位 ZIP 条目头失败({}): {e}", meta.path))?;
    let mut lh = [0u8; 30];
    file.read_exact(&mut lh)
        .map_err(|e| format!("读取 ZIP 条目头失败({}): {e}", meta.path))?;
    if lh[0..4] != ZIP_LOCAL_SIG {
        return Err(format!("ZIP 条目头签名损坏({})", meta.path));
    }
    let name_len = r_u16(&lh, 26) as u64;
    let extra_len = r_u16(&lh, 28) as u64;
    let data_offset = meta
        .local_header_offset
        .saturating_add(30)
        .saturating_add(name_len)
        .saturating_add(extra_len);

    file.seek(SeekFrom::Start(data_offset))
        .map_err(|e| format!("定位 ZIP 条目数据失败({}): {e}", meta.path))?;

    let limited_comp = file.take(meta.comp_size);
    match meta.method {
        0 => {
            if meta.comp_size > max_entry_bytes as u64 {
                return Err(format!("条目 {} 超出安全体积上限", meta.path));
            }
            let mut out = Vec::with_capacity(meta.comp_size.min(4 * 1024 * 1024) as usize);
            let mut bounded = limited_comp.take((max_entry_bytes as u64) + 1);
            bounded
                .read_to_end(&mut out)
                .map_err(|e| format!("读取 Stored 条目失败({}): {e}", meta.path))?;
            if out.len() > max_entry_bytes {
                return Err(format!("条目 {} 超过单文件体积上限", meta.path));
            }
            Ok(out)
        }
        8 => {
            let mut dec = DeflateDecoder::new(limited_comp).take((max_entry_bytes as u64) + 1);
            let mut out = Vec::with_capacity((meta.uncomp_size as usize).min(4 * 1024 * 1024));
            dec.read_to_end(&mut out)
                .map_err(|e| format!("解压 Deflate 条目失败({}): {e}", meta.path))?;
            if out.len() > max_entry_bytes {
                return Err(format!("条目 {} 解压后超过单文件体积上限", meta.path));
            }
            Ok(out)
        }
        other => Err(format!("条目 {} 使用不支持的压缩方式 ({other})", meta.path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn build_test_zip(items: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data, deflate) in items {
            let local_off = out.len() as u32;
            let (method, comp): (u16, Vec<u8>) = if *deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
                enc.write_all(data).unwrap();
                (8, enc.finish().unwrap())
            } else {
                (0, data.to_vec())
            };
            let name_bytes = name.as_bytes();
            // Local file header
            out.extend_from_slice(&ZIP_LOCAL_SIG);
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&(1u16 << 11).to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&comp);

            // Central directory header
            cd.extend_from_slice(&ZIP_CD_SIG);
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&(1u16 << 11).to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_off = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        // EOCD
        out.extend_from_slice(&ZIP_EOCD_SIG);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(items.len() as u16).to_le_bytes());
        out.extend_from_slice(&(items.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn indexes_and_streams_stored_and_deflated_entries_and_blocks_zip_slip() {
        let zip_bytes = build_test_zip(&[
            (
                "default-user/characters/Alice.json",
                br#"{"name":"Alice"}"#,
                true,
            ),
            ("default-user/settings.json", br#"{"ok":true}"#, false),
            ("../evil.txt", b"hack", false),
        ]);
        let tmp = std::env::temp_dir().join(format!("mori-zipstream-{}.zip", uuid::Uuid::new_v4()));
        std::fs::write(&tmp, &zip_bytes).unwrap();

        let entries = index_zip_file(&tmp).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|e| !e.path.contains("evil")));

        let mut f = File::open(&tmp).unwrap();
        let alice = entries
            .iter()
            .find(|e| e.path.ends_with("Alice.json"))
            .unwrap();
        let extracted = extract_zip_entry(&mut f, alice, 1024 * 1024).unwrap();
        assert_eq!(extracted, br#"{"name":"Alice"}"#);

        // Zip bomb / size cap check
        assert!(extract_zip_entry(&mut f, alice, 4).is_err());

        let _ = std::fs::remove_file(&tmp);
    }
}
