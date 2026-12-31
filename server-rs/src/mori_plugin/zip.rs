//! 仅处理单卷 ZIP32。先核对中央目录与本地记录，按精确限额在内存中展开。
//! 绝不把归档条目的名字转为系统路径。写包固定顺序、时间与权限，便于复核。
use super::{package::*, *};
use flate2::{Decompress, FlushDecompress, Status};
use std::collections::HashSet;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const DESCRIPTOR: u32 = 0x0807_4b50;
fn corrupt() -> Failure {
    bad(INVALID_ZIP)
}
fn check(ok: bool) -> Result<()> {
    require(ok, INVALID_ZIP)
}

struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let bytes = self.0.get(..n).ok_or_else(corrupt)?;
        self.0 = &self.0[n..];
        Ok(bytes)
    }
    fn word(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn size(&mut self) -> Result<usize> {
        Ok(self.word()? as usize)
    }
    fn integer(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn extras(&mut self, n: usize) -> Result<()> {
        let mut extra = Input(self.take(n)?);
        while !extra.0.is_empty() {
            // 只接受时间及用户信息等不改变路径、尺寸、文件类型的扩展字段。
            check(matches!(extra.word()?, 0x5455 | 0x7875 | 0x7855 | 0x000a))?;
            let length = extra.size()?;
            extra.take(length)?;
        }
        Ok(())
    }
}
struct Record<'a> {
    name: &'a str,
    flags: u16,
    method: u16,
    crc: u32,
    compressed: u32,
    size: u32,
    offset: usize,
}
fn record<'a>(cd: &mut Input<'a>) -> Result<Record<'a>> {
    check(cd.integer()? == CENTRAL)?;
    cd.take(4)?;
    let flags = cd.word()?;
    let method = cd.word()?;
    check(matches!(method, 0 | 8) && flags & !0x080e == 0 && (method == 8 || flags & 6 == 0))?;
    cd.take(4)?;
    let crc = cd.integer()?;
    let compressed = cd.integer()?;
    let size = cd.integer()?;
    let length = cd.size()?;
    let extra = cd.size()?;
    let comment = cd.size()?;
    check(cd.word()? == 0)?;
    cd.take(2)?;
    let attributes = cd.integer()?;
    let offset = cd.integer()? as usize;
    let name = std::str::from_utf8(cd.take(length)?).map_err(|_| corrupt())?;
    let directory = name.ends_with('/');
    let kind = (attributes >> 16) & 0xf000;
    check(
        (kind == 0 || kind == if directory { 0x4000 } else { 0x8000 })
            && attributes & 0x0408 == 0
            && (directory || attributes & 0x10 == 0),
    )?;
    cd.extras(extra)?;
    cd.take(comment)?;
    Ok(Record {
        name,
        flags,
        method,
        crc,
        compressed,
        size,
        offset,
    })
}

fn extract_record(data: &[u8], r: &Record<'_>) -> Result<Vec<u8>> {
    let mut local = Input(data);
    check(local.integer()? == LOCAL)?;
    local.take(2)?;
    check(local.word()? == r.flags && local.word()? == r.method)?;
    local.take(4)?;
    let descriptor = r.flags & 8 != 0;
    for expected in [r.crc, r.compressed, r.size] {
        let value = local.integer()?;
        check(value == expected || descriptor && value == 0)?;
    }
    let length = local.size()?;
    let extra = local.size()?;
    check(local.take(length)? == r.name.as_bytes())?;
    local.extras(extra)?;
    let bytes = local.take(r.compressed as usize)?;
    if descriptor {
        if local.0.len() == 16 {
            check(local.integer()? == DESCRIPTOR)?;
        }
        check(
            local.integer()? == r.crc
                && local.integer()? == r.compressed
                && local.integer()? == r.size,
        )?;
    }
    check(local.0.is_empty())?;
    let output = if r.method == 0 {
        check(r.compressed == r.size)?;
        bytes.to_vec()
    } else {
        let mut decoder = Decompress::new(false);
        let mut out = vec![0; r.size as usize + 1];
        let status = decoder
            .decompress(bytes, &mut out, FlushDecompress::Finish)
            .map_err(|_| corrupt())?;
        check(
            status == Status::StreamEnd
                && decoder.total_in() == u64::from(r.compressed)
                && decoder.total_out() == u64::from(r.size),
        )?;
        out.truncate(r.size as usize);
        out
    };
    check(crc32fast::hash(&output) == r.crc)?;
    Ok(output)
}
pub(super) fn extract(data: &[u8]) -> Result<Files> {
    if data.len() > ZIP_LIMIT {
        return Err(quota("ZIP 文件超过 7 MiB。"));
    }
    let end = data.len().checked_sub(22).ok_or_else(corrupt)?;
    let mut tail = Input(&data[end..]);
    check(tail.integer()? == END && tail.integer()? == 0)?;
    let count = tail.size()?;
    check(count > 0 && count <= FILE_LIMIT && tail.size()? == count)?;
    let length = tail.integer()? as usize;
    let offset = tail.integer()? as usize;
    check(offset.checked_add(length) == Some(end) && tail.word()? == 0)?;
    let mut cd = Input(&data[offset..end]);
    let mut names = HashSet::new();
    let mut records = Vec::new();
    let mut total = 0;
    for _ in 0..count {
        let r = record(&mut cd)?;
        check(r.offset < offset && names.insert(r.name.trim_end_matches('/').to_lowercase()))?;
        if r.name.ends_with('/') {
            check(
                r.size == 0
                    && (matches!(r.name, "ui/" | "locales/")
                        || r.name.starts_with("assets/")
                            && limit(&format!("{}check.png", r.name)).is_ok()),
            )?;
        } else {
            let max = limit(r.name)?;
            if r.size as usize > max {
                return Err(quota(format!("{} 超出单文件上限。", r.name)));
            }
            total += r.size as usize;
            if total > TOTAL_LIMIT {
                return Err(quota("解包数据超过 6 MiB。"));
            }
        }
        records.push(r);
    }
    records.sort_by_key(|r| r.offset);
    check(cd.0.is_empty() && records.first().is_some_and(|r| r.offset == 0))?;
    let mut files = Files::new();
    for (index, r) in records.iter().enumerate() {
        let next = records.get(index + 1).map_or(offset, |n| n.offset);
        let contents = extract_record(&data[r.offset..next], r)?;
        if !r.name.ends_with('/') {
            files.insert(r.name.to_owned(), contents);
        }
    }
    Ok(files)
}

fn word(buf: &mut Vec<u8>, n: u16) {
    buf.extend(n.to_le_bytes());
}
fn long(buf: &mut Vec<u8>, n: u32) {
    buf.extend(n.to_le_bytes());
}
pub(super) fn pack(files: &Files) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (name, bytes) in files {
        let offset = out.len() as u32;
        let crc = crc32fast::hash(bytes);
        long(&mut out, LOCAL);
        long(&mut dir, CENTRAL);
        word(&mut dir, 0x0314);
        for buf in [&mut out, &mut dir] {
            for value in [20, 0x800, 0, 0, 33] {
                word(buf, value);
            }
            for value in [crc, bytes.len() as u32, bytes.len() as u32] {
                long(buf, value);
            }
            word(buf, name.len() as u16);
            word(buf, 0);
        }
        dir.extend([0u8; 6]);
        long(&mut dir, 0x81a4_0000);
        long(&mut dir, offset);
        dir.extend(name.as_bytes());
        out.extend(name.as_bytes());
        out.extend(bytes);
    }
    let offset = out.len() as u32;
    out.extend(&dir);
    long(&mut out, END);
    long(&mut out, 0);
    word(&mut out, files.len() as u16);
    word(&mut out, files.len() as u16);
    long(&mut out, dir.len() as u32);
    long(&mut out, offset);
    word(&mut out, 0);
    if out.len() > ZIP_LIMIT {
        return Err(quota("ZIP 文件超过 7 MiB。"));
    }
    Ok(out)
}
