//! 同步媒体路径解析（兼容根模式 `<root>/outputs/images` 与旧模式 `<data_dir>/images`）
//! 及消息 `extra`（`generated_images` 艺术画廊 / `image_refs` / `memory_table_snapshot`）无损并集合并。

use super::{MediaEntry, SyncManifest};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// 校验并解析媒体相对路径（严格仅允许 `avatars/<单段文件名>` 或 `images/<单段文件名>`，严防路径穿越）。
/// - `avatars/<file>` -> `<data_dir>/avatars/<file>`
/// - `images/<file>`  -> `<images_dir>/<file>`（根模式下为 `<root>/outputs/images/<file>`）
pub fn resolve_media_path(
    data_dir: &Path,
    images_dir: &Path,
    rel: &str,
) -> Result<PathBuf, String> {
    let cleaned = rel.trim().replace('\\', "/");
    let mut parts = cleaned.split('/');
    let dir = parts.next().unwrap_or("");
    let file = parts.next().unwrap_or("");
    if parts.next().is_some()
        || !matches!(dir, "avatars" | "images")
        || file.is_empty()
        || file == "."
        || file == ".."
        || file.contains("..")
        || file.contains('\0')
    {
        return Err(format!("非法媒体路径: {rel}"));
    }
    if dir == "avatars" {
        Ok(data_dir.join("avatars").join(file))
    } else {
        Ok(images_dir.join(file))
    }
}

/// 读取媒体时的兼容查找：优先 `images_dir`（`<root>/outputs/images`），若缺失再兜底旧目录 `<data_dir>/images`。
pub fn resolve_existing_media_path(
    data_dir: &Path,
    images_dir: &Path,
    rel: &str,
) -> Result<PathBuf, String> {
    let primary = resolve_media_path(data_dir, images_dir, rel)?;
    if primary.is_file() {
        return Ok(primary);
    }
    if let Some(file) = rel.trim().replace('\\', "/").strip_prefix("images/") {
        let legacy = data_dir.join("images").join(file);
        if legacy.is_file() {
            return Ok(legacy);
        }
    }
    Ok(primary)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn scan_dir_into(
    media: &mut BTreeMap<String, MediaEntry>,
    dir: &Path,
    prefix: &str,
    overwrite: bool,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let rel = format!("{prefix}/{name}");
        if !overwrite && media.contains_key(&rel) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path) {
            media.insert(
                rel,
                MediaEntry {
                    sha256: sha256_hex(&bytes),
                    size: bytes.len() as u64,
                },
            );
        }
    }
}

/// 若旧版同步曾把图片误写入 `<data_dir>/images` 而当前处于根模式（`images_dir = <root>/outputs/images`），
/// 自动将滞留文件迁入 `images_dir`（不覆盖既有文件），确保图库与消息插图立刻可见。
fn heal_stray_data_images(data_dir: &Path, images_dir: &Path) {
    let legacy = data_dir.join("images");
    if legacy == images_dir || !legacy.is_dir() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(&legacy) else {
        return;
    };
    let _ = std::fs::create_dir_all(images_dir);
    for entry in rd.flatten() {
        let src = entry.path();
        if !src.is_file() {
            continue;
        }
        let Some(name) = src.file_name() else {
            continue;
        };
        if name.to_str().is_some_and(|s| s.starts_with('.')) {
            continue;
        }
        let dst = images_dir.join(name);
        if !dst.exists()
            && std::fs::rename(&src, &dst).is_err()
            && std::fs::copy(&src, &dst).is_ok()
        {
            let _ = std::fs::remove_file(&src);
        }
    }
}

/// 扫描本地 `avatars/`（`data_dir/avatars`）与图像产物目录（`images_dir`，根模式下即 `<root>/outputs/images`）
/// 构建按内容哈希索引的增量媒体清单（按开关分别控制头像与生图画廊）。
pub fn scan_media_manifest_scoped(
    data_dir: &Path,
    images_dir: &Path,
    device_name: &str,
    include_avatars: bool,
    include_gallery: bool,
) -> SyncManifest {
    if include_gallery {
        heal_stray_data_images(data_dir, images_dir);
    }
    let mut media = BTreeMap::new();
    if include_avatars {
        scan_dir_into(&mut media, &data_dir.join("avatars"), "avatars", true);
    }
    if include_gallery {
        scan_dir_into(&mut media, images_dir, "images", true);
    }
    SyncManifest {
        schema_version: 1,
        device_name: device_name.to_string(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        media,
    }
}

/// 扫描本地全部媒体（头像 + 画廊），兼容既有局域网同步调用方。
pub fn scan_media_manifest(data_dir: &Path, images_dir: &Path, device_name: &str) -> SyncManifest {
    scan_media_manifest_scoped(data_dir, images_dir, device_name, true, true)
}

/// 合并两条消息的 `extra` JSON：对 `generated_images`（艺术画廊槽位）、`image_refs` 与
/// `memory_table_snapshot` 做无损并集，避免电脑与手机各自生图后同步互相覆盖。
/// 返回 `(merged_json, changed_vs_base)`，`base_is_remote` 控制基础字段以哪一侧为准。
pub fn merge_message_extra_json(
    local_raw: &str,
    remote_raw: &str,
    base_is_remote: bool,
) -> (String, bool) {
    let local_val =
        serde_json::from_str::<Value>(local_raw).unwrap_or_else(|_| Value::Object(Map::new()));
    let remote_val =
        serde_json::from_str::<Value>(remote_raw).unwrap_or_else(|_| Value::Object(Map::new()));
    let (base_obj, other_obj) = match (local_val.as_object(), remote_val.as_object()) {
        (Some(l), Some(r)) => {
            if base_is_remote {
                (r, l)
            } else {
                (l, r)
            }
        }
        _ => {
            let chosen = if base_is_remote {
                remote_raw
            } else {
                local_raw
            };
            return (chosen.to_string(), false);
        }
    };

    let mut merged = base_obj.clone();
    let mut changed = false;

    // 1. 无损合并 generated_images 槽位与每槽位 items（按 slot_id + image_id 去重）
    if let Some(other_slots) = other_obj.get("generated_images").and_then(|v| v.as_array()) {
        if !other_slots.is_empty() {
            let mut base_slots = merged
                .get("generated_images")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            for oslot in other_slots {
                let o_sid = oslot.get("slot_id").and_then(|v| v.as_str()).unwrap_or("");
                if let Some(existing) = base_slots.iter_mut().find(|s| {
                    s.get("slot_id").and_then(|v| v.as_str()).unwrap_or("") == o_sid
                        && !o_sid.is_empty()
                }) {
                    if let (Some(b_items), Some(o_items)) = (
                        existing.get_mut("items").and_then(|v| v.as_array_mut()),
                        oslot.get("items").and_then(|v| v.as_array()),
                    ) {
                        let mut seen: HashSet<String> = b_items
                            .iter()
                            .filter_map(|it| {
                                it.get("id")
                                    .or_else(|| it.get("image_id"))
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string)
                            })
                            .collect();
                        for it in o_items {
                            let img_id = it
                                .get("id")
                                .or_else(|| it.get("image_id"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            if !img_id.is_empty() && seen.insert(img_id.to_string()) {
                                b_items.push(it.clone());
                                changed = true;
                            }
                        }
                    }
                } else {
                    base_slots.push(oslot.clone());
                    changed = true;
                }
            }
            if changed || !merged.contains_key("generated_images") {
                merged.insert("generated_images".to_string(), Value::Array(base_slots));
            }
        }
    }

    // 2. 无损合并 image_refs（聊天附件图，按 id 去重）
    if let Some(other_refs) = other_obj.get("image_refs").and_then(|v| v.as_array()) {
        if !other_refs.is_empty() {
            let mut base_refs = merged
                .get("image_refs")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut seen: HashSet<String> = base_refs
                .iter()
                .filter_map(|it| it.get("id").and_then(|v| v.as_str()).map(str::to_string))
                .collect();
            for it in other_refs {
                let id = it.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if !id.is_empty() && seen.insert(id.to_string()) {
                    base_refs.push(it.clone());
                    changed = true;
                }
            }
            if changed || !merged.contains_key("image_refs") {
                merged.insert("image_refs".to_string(), Value::Array(base_refs));
            }
        }
    }

    // 3. 若基础端缺失 memory_table_snapshot 而对端有，则补齐
    if !merged.contains_key("memory_table_snapshot") {
        if let Some(snap) = other_obj.get("memory_table_snapshot") {
            merged.insert("memory_table_snapshot".to_string(), snap.clone());
            changed = true;
        }
    }

    if !changed {
        let base_str = if base_is_remote {
            remote_raw
        } else {
            local_raw
        };
        return (base_str.to_string(), false);
    }
    let out = serde_json::to_string(&Value::Object(merged)).unwrap_or_else(|_| {
        if base_is_remote {
            remote_raw
        } else {
            local_raw
        }
        .to_string()
    });
    (out, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    #[test]
    fn scans_root_mode_outputs_images_and_avatars() {
        let root = TempDataDir::new("sync-root-media");
        let data_dir = root.path().join("data");
        let images_dir = root.path().join("outputs").join("images");
        std::fs::create_dir_all(data_dir.join("avatars")).unwrap();
        std::fs::create_dir_all(&images_dir).unwrap();
        std::fs::write(data_dir.join("avatars").join("c1.png"), b"avatar-bytes").unwrap();
        std::fs::write(images_dir.join("gal-1.png"), b"gallery-bytes").unwrap();

        let manifest = scan_media_manifest(&data_dir, &images_dir, "Phone");
        assert!(manifest.media.contains_key("avatars/c1.png"));
        assert!(manifest.media.contains_key("images/gal-1.png"));

        let resolved = resolve_media_path(&data_dir, &images_dir, "images/gal-1.png").unwrap();
        assert_eq!(resolved, images_dir.join("gal-1.png"));
        assert!(resolve_media_path(&data_dir, &images_dir, "../secret.json").is_err());
    }

    #[test]
    fn merges_generated_images_slots_bidirectionally_without_loss() {
        let local = r#"{"generated_images":[{"slot_id":"s1","swipe_index":0,"active_index":0,"items":[{"id":"pc-1.png"}]}]}"#;
        let remote = r#"{"generated_images":[{"slot_id":"s1","swipe_index":0,"active_index":0,"items":[{"id":"phone-1.png"}]},{"slot_id":"s2","swipe_index":0,"active_index":0,"items":[{"id":"phone-2.png"}]}]}"#;
        let (merged, changed) = merge_message_extra_json(local, remote, false);
        assert!(changed);
        assert!(merged.contains("pc-1.png"));
        assert!(merged.contains("phone-1.png"));
        assert!(merged.contains("phone-2.png"));
    }
}
