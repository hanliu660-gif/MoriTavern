use super::*;
use image::{ImageFormat, ImageReader, Limits};
use std::io::Cursor;

fn wav(bytes: &[u8]) -> bool {
    if !riff(bytes, b"WAVE") {
        return false;
    }
    let mut sections = &bytes[12..];
    let mut fmt = false;
    let mut audio = false;
    while sections.len() >= 8 {
        let size =
            u32::from_le_bytes([sections[4], sections[5], sections[6], sections[7]]) as usize;
        if size > sections.len() - 8 {
            return false;
        }
        let body = &sections[8..8 + size];
        match &sections[..4] {
            b"fmt " if size >= 16 => {
                let codec = u16::from_le_bytes([body[0], body[1]]);
                let channels = u16::from_le_bytes([body[2], body[3]]);
                let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
                fmt = matches!(codec, 1 | 3 | 0xfffe) && channels > 0 && rate > 0;
            }
            b"data" => audio = fmt && size > 0,
            _ => (),
        }
        let next = 8 + size + size % 2;
        if sections.len() < next {
            return false;
        }
        sections = &sections[next..];
    }
    fmt && audio && sections.is_empty()
}

fn riff(bytes: &[u8], tag: &[u8; 4]) -> bool {
    bytes.len() >= 12
        && bytes.starts_with(b"RIFF")
        && &bytes[8..12] == tag
        && u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize == bytes.len() - 8
}

fn mp3(bytes: &[u8]) -> bool {
    let mut frames = bytes;
    if bytes.starts_with(b"ID3") {
        if bytes.len() < 10 || !(2..=4).contains(&bytes[3]) || bytes[6..10].iter().any(|b| *b > 127)
        {
            return false;
        }
        let size = bytes[6..10]
            .iter()
            .fold(0usize, |s, b| s * 128 + usize::from(*b));
        let footer = if bytes[3] == 4 && bytes[5] & 16 != 0 {
            10
        } else {
            0
        };
        let Some(data) = bytes.get(10 + size + footer..) else {
            return false;
        };
        frames = data;
    }
    let mut any = false;
    while frames.len() >= 4 {
        if frames.len() == 128 && frames.starts_with(b"TAG") {
            return any;
        }
        let version = (frames[1] >> 3) & 3;
        let sample = (frames[2] >> 2) & 3;
        let index = usize::from(frames[2] >> 4);
        if frames[0] != 255
            || frames[1] & 224 != 224
            || version == 1
            || (frames[1] >> 1) & 3 != 1
            || sample == 3
            || index == 0
            || index == 15
        {
            return false;
        }
        let rate = [44100, 48000, 32000][sample as usize]
            >> match version {
                0 => 2,
                2 => 1,
                _ => 0,
            };
        let kbps = if version == 3 {
            [
                0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
            ]
        } else {
            [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]
        }[index];
        let size = (if version == 3 { 144_000 } else { 72_000 }) * kbps / rate
            + usize::from((frames[2] >> 1) & 1);
        let Some(rest) = frames.get(size..) else {
            return false;
        };
        frames = rest;
        any = true;
    }
    any && frames.is_empty()
}
pub(super) fn picture(path: &str) -> bool {
    matches!(
        path.rsplit('.').next(),
        Some("png" | "jpg" | "jpeg" | "webp")
    )
}
pub(super) fn verify(path: &str, bytes: &[u8]) -> Result<()> {
    let ext = path.rsplit('.').next().unwrap_or_default();
    let invalid = || bad("媒体的文件类型、帧结构或尺寸无效。");
    let format = match ext {
        "png" if bytes.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82") => ImageFormat::Png,
        "jpg" | "jpeg" if bytes.ends_with(&[0xff, 0xd9]) => ImageFormat::Jpeg,
        "webp" if riff(bytes, b"WEBP") => ImageFormat::WebP,
        "wav" if wav(bytes) => return Ok(()),
        "mp3" if mp3(bytes) => return Ok(()),
        _ => return Err(invalid()),
    };
    if image::guess_format(bytes).ok() != Some(format) {
        return Err(invalid());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * MIB as u64);
    let mut image = ImageReader::with_format(Cursor::new(bytes), format);
    image.limits(limits);
    image.decode().map_err(|_| invalid())?;
    Ok(())
}
pub(super) fn user_media(v: &Value) -> Result<()> {
    fields(v, &["name", "mime", "base64"], &[])?;
    let name = label(&v["name"], 120)?;
    require(
        !name.contains(['/', '\\', ':']) && !name.starts_with('.'),
        "所选媒体名称不能含路径。",
    )?;
    let ext = match v["mime"].as_str() {
        Some("image/jpeg") => "jpg",
        Some("image/png") => "png",
        Some("image/webp") => "webp",
        Some("audio/mpeg") => "mp3",
        Some("audio/wav" | "audio/x-wav") => "wav",
        _ => return Err(bad("不支持的媒体格式。")),
    };
    verify(ext, &decode(&v["base64"], MIB)?)
}
