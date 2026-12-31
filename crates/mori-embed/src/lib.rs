//! 编译期按块压缩，运行时只按构建索引中的原长分配内存。
//! 所有输入来自构建产物，不用于解析用户上传的压缩文件。
use std::borrow::Cow;

pub fn pack(bytes: &[u8]) -> Cow<'_, [u8]> {
    if bytes.len() >= 256 {
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(bytes, 9);
        if compressed.len() + 32 < bytes.len() {
            return Cow::Owned(compressed);
        }
    }
    Cow::Borrowed(bytes)
}

pub fn unpack(data: &[u8], size: usize) -> Option<Vec<u8>> {
    if data.len() == size {
        return Some(data.to_vec());
    }
    if data.len() > size {
        return None;
    }
    let mut buf = vec![0; size];
    let n = miniz_oxide::inflate::decompress_slice_iter_to_slice(
        &mut buf,
        std::iter::once(data),
        true,
        false,
    )
    .ok()?;
    (n == size).then_some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_and_compressed_blocks_roundtrip() {
        let large = vec![81; 1024];
        for raw in [&[][..], b"web", &large] {
            let stored = pack(raw);
            assert_eq!(unpack(&stored, raw.len()).as_deref(), Some(raw));
            assert_eq!(stored.len() < raw.len(), raw.len() == large.len());
        }
        let mut stored = pack(&large).into_owned();
        assert!(unpack(&stored, large.len() - 1).is_none());
        assert!(unpack(&stored, large.len() + 1).is_none());
        assert!(unpack(&stored, 1).is_none());
        *stored.last_mut().unwrap() ^= 1;
        assert!(unpack(&stored, large.len()).is_none());
    }
}
