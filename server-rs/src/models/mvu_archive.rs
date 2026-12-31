//! 手动整理历史变量时，只缩减派生的显示值和变化量。stat_data、schema、世界书
//! 及其他字段仍在原位，上一版客户端也能从完整的变量树恢复会话。
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{write::ZlibEncoder, Compression, Decompress, FlushDecompress, Status};
use serde_json::{json, Value};
use std::io::Write;

const ARCHIVE: &str = "_mori_view_v1";
const MAX: usize = 1024 * 1024;
const DERIVED: [&str; 2] = ["display_data", "delta_data"];

fn fingerprint(stat: &Value) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(stat.to_string().as_bytes());
    crc.sum()
}

fn invalid() -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        4,
        rusqlite::types::Type::Text,
        "无法完整读取变量显示归档".into(),
    )
}

// 在一次有界解压内核验 zlib 校验和、实际长度和数据结束位置。
fn decode(size: usize, payload: &str) -> rusqlite::Result<Value> {
    if size == 0 || size > MAX || payload.len() > MAX * 2 {
        return Err(invalid());
    }
    let raw = STANDARD.decode(payload).map_err(|_| invalid())?;
    let mut z = Decompress::new(true);
    let mut out = vec![0; size + 1];
    let status = z
        .decompress(&raw, &mut out, FlushDecompress::Finish)
        .map_err(|_| invalid())?;
    if status != Status::StreamEnd
        || z.total_in() != raw.len() as u64
        || z.total_out() != size as u64
    {
        return Err(invalid());
    }
    let fields = serde_json::from_slice::<Value>(&out[..size]).map_err(|_| invalid())?;
    if !fields
        .as_object()
        .is_some_and(|obj| !obj.is_empty() && obj.keys().all(|key| DERIVED.contains(&key.as_str())))
    {
        return Err(invalid());
    }
    Ok(fields)
}

/// 同一条记录存在旧客户端写回的普通字段时，普通字段优先。
pub fn unpack_mvu(extra: &mut Value) -> rusqlite::Result<()> {
    let Some(mvu) = extra.get_mut("mvu").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    let Some(marker) = mvu.get(ARCHIVE) else {
        return Ok(());
    };
    let stat = mvu
        .get("stat_data")
        .filter(|s| s.is_object())
        .ok_or_else(invalid)?;
    if marker == &Value::Bool(true) {
        if !mvu.contains_key("display_data") {
            mvu.insert("display_data".into(), stat.clone());
        }
    } else {
        let (crc, size, payload): (u32, usize, &str) =
            <_ as serde::Deserialize>::deserialize(marker).map_err(|_| invalid())?;
        // 旧客户端可能只更新基础变量；不把旧显示值套到新进度上。
        if fingerprint(stat) == crc {
            let mut fields = decode(size, payload)?;
            for key in DERIVED {
                if let Some(v) = fields.get_mut(key) {
                    mvu.entry(key).or_insert_with(|| v.take());
                }
            }
        }
    }
    mvu.remove(ARCHIVE);
    Ok(())
}

/// 分支和同步直接读取 extra 原文，须在离开本库之前展开。
pub fn expand_mvu_extra(raw: String) -> rusqlite::Result<String> {
    if !raw.contains(ARCHIVE) {
        return Ok(raw);
    }
    let mut extra: Value = serde_json::from_str(&raw).map_err(|_| invalid())?;
    unpack_mvu(&mut extra)?;
    Ok(extra.to_string())
}

/// 比较原记录和派生字段归档，返回可无损还原且更短的存储结果。
pub fn smaller_extra(raw: &str) -> rusqlite::Result<Option<String>> {
    if raw.len() > MAX * 2 || !raw.contains("\"mvu\"") {
        return Ok(None);
    }
    let mut extra: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
    if extra.get("swipes").is_some() || extra.get("swipe_id").is_some_and(|s| s.as_u64() != Some(0))
    {
        return Ok(None);
    }
    let Some(mvu) = extra.get_mut("mvu").and_then(Value::as_object_mut) else {
        return Ok(None);
    };
    if mvu.contains_key(ARCHIVE) {
        unpack_mvu(&mut extra)?;
        return Ok(None);
    }
    let Some(stat) = mvu.get("stat_data").filter(|v| v.is_object()) else {
        return Ok(None);
    };
    if mvu.get("snapshot") == Some(&Value::Bool(true)) {
        return Ok(None);
    }
    let fields: serde_json::Map<_, _> = DERIVED
        .into_iter()
        .filter_map(|key| mvu.get(key).map(|val| (key.to_string(), val.clone())))
        .collect();
    if fields.is_empty() {
        return Ok(None);
    }
    let data = serde_json::to_vec(&fields).map_err(|_| invalid())?;
    if data.len() > MAX {
        return Ok(None);
    }
    // 同值显示直接复用 stat_data。只有另存的显示值或变化量值得压缩时才写压缩包。
    let mirror = mvu.get("display_data") == Some(stat);
    let mut encode = ZlibEncoder::new(Vec::new(), Compression::fast());
    encode.write_all(&data).map_err(|_| invalid())?;
    let raw_z = encode.finish().map_err(|_| invalid())?;
    let marker = json!([fingerprint(stat), data.len(), STANDARD.encode(raw_z)]);
    let mirror_size = mvu
        .get("delta_data")
        .map_or(0, |d| d.to_string().len() + r#","delta_data":"#.len())
        + "true".len();
    if mirror && mirror_size <= marker.to_string().len() {
        mvu.remove("display_data");
        mvu.insert(ARCHIVE.into(), Value::Bool(true));
    } else {
        for key in DERIVED {
            mvu.remove(key);
        }
        mvu.insert(ARCHIVE.into(), marker);
    }
    let packed = extra.to_string();
    if packed.len() >= raw.len() {
        return Ok(None);
    }
    // 写回之前，以普通读取路径校验完整 extra，包括非 MVU 字段。
    let mut checked: Value = serde_json::from_str(&packed).map_err(|_| invalid())?;
    unpack_mvu(&mut checked)?;
    if checked != serde_json::from_str::<Value>(raw).map_err(|_| invalid())? {
        return Err(invalid());
    }
    Ok(Some(packed))
}
