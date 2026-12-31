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
    if rel != cleaned
        || !super::safeguards::safe_name(file)
        || file.starts_with('.')
        || parts.next().is_some()
        || !matches!(dir, "avatars" | "images")
        || file.is_empty()
        || file == "."
        || file == ".."
        || file.contains("..")
        || file.contains('\0')
    {
        return Err(format!("非法媒体路径: {rel}"));
    }
    let base = if dir == "avatars" {
        data_dir.join("avatars")
    } else {
        images_dir.to_owned()
    };
    let file = base.join(file);
    super::safeguards::check_path(base.parent().ok_or("无效的媒体目录")?, &file)?;
    Ok(file)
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
        super::safeguards::check_path(data_dir, &legacy)?;
        if legacy.is_file() {
            return Ok(legacy);
        }
    }
    Ok(primary)
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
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
) -> Result<(), String> {
    super::safeguards::check_path(dir.parent().ok_or("媒体目录无效")?, dir)?;
    let rd = match std::fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("无法读取媒体目录，已停止同步：{e}")),
    };
    for entry in rd {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        if ty.is_symlink() {
            return Err("媒体目录包含链接，已停止同步".into());
        }
        if !ty.is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "媒体文件名格式错误")?;
        if name.starts_with('.') {
            continue;
        }
        if !super::safeguards::safe_name(&name) || name.contains("..") {
            return Err("媒体文件名无效".into());
        }
        let bytes = std::fs::read(entry.path()).map_err(|e| format!("读取媒体失败：{e}"))?;
        let rel = format!("{prefix}/{name}");
        let meta = MediaEntry {
            sha256: sha256_hex(&bytes),
            size: bytes.len() as u64,
        };
        if media
            .insert(rel, meta.clone())
            .is_some_and(|old| old != meta)
        {
            return Err("新旧画廊中存在同名不同内容，请先整理文件".into());
        }
    }
    Ok(())
}

pub fn scan_media_manifest_scoped(
    data_dir: &Path,
    images_dir: &Path,
    device_name: &str,
    include_avatars: bool,
    include_gallery: bool,
) -> Result<SyncManifest, String> {
    let mut media = BTreeMap::new();
    if include_avatars {
        scan_dir_into(&mut media, &data_dir.join("avatars"), "avatars")?;
    }
    // 扫描只读，禁止在检查阶段移动或删除旧版画廊。
    if include_gallery {
        scan_dir_into(&mut media, images_dir, "images")?;
        let legacy = data_dir.join("images");
        if legacy != images_dir {
            scan_dir_into(&mut media, &legacy, "images")?;
        }
    }
    Ok(SyncManifest {
        schema_version: 1,
        device_name: device_name.into(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        media,
        ..Default::default()
    })
}

pub fn scan_media_manifest(
    data_dir: &Path,
    images_dir: &Path,
    device_name: &str,
) -> Result<SyncManifest, String> {
    scan_media_manifest_scoped(data_dir, images_dir, device_name, true, true)
}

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

        let manifest = scan_media_manifest(&data_dir, &images_dir, "Phone").unwrap();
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

// 拉取时先校验所有附件。数据库应用失败或异步请求中断会恢复已覆盖的媒体。
#[derive(Default)]
pub struct MediaChanges(Vec<(PathBuf, Option<PathBuf>)>);
impl MediaChanges {
    pub fn stage_prune(
        &mut self,
        root: &Path,
        images: &Path,
        keep: &HashSet<String>,
        avatars: bool,
        gallery: bool,
    ) -> Result<usize, String> {
        let scan = scan_media_manifest_scoped(root, images, "", avatars, gallery)?;
        let mut n = 0;
        for rel in scan.media.keys().filter(|key| !keep.contains(*key)) {
            let primary = resolve_media_path(root, images, rel)?;
            let legacy = root.join(rel);
            for path in [&primary, &legacy] {
                if !path.try_exists().map_err(|e| e.to_string())? {
                    continue;
                }
                let tmp = path.with_file_name(format!(".sync-{}.bak", uuid::Uuid::new_v4()));
                std::fs::rename(path, &tmp).map_err(|e| format!("无法暂存待清理附件：{e}"))?;
                self.0.push((path.clone(), Some(tmp)));
            }
            n += 1;
        }
        Ok(n)
    }
    pub fn install(
        &mut self,
        path: &Path,
        data: &[u8],
        size: u64,
        digest: &str,
    ) -> Result<(), String> {
        if data.len() as u64 != size || sha256_hex(data) != digest {
            return Err("同步附件内容与清单不符，已停止拉取".into());
        }
        if path.is_symlink() || path.parent().is_some_and(Path::is_symlink) {
            return Err("媒体路径不能是符号链接".into());
        }
        let old = if path.is_file() {
            let tmp = path.with_file_name(format!(".sync-{}.bak", uuid::Uuid::new_v4()));
            std::fs::copy(path, &tmp).map_err(|e| format!("备份媒体失败：{e}"))?;
            Some(tmp)
        } else {
            None
        };
        self.0.push((path.to_owned(), old));
        crate::utils::fs_atomic::write_atomic(path, data).map_err(|e| format!("写入附件失败：{e}"))
    }
    pub fn commit(mut self) {
        for (_, backup) in self.0.drain(..) {
            if let Some(path) = backup {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}
impl Drop for MediaChanges {
    fn drop(&mut self) {
        for (path, backup) in self.0.drain(..).rev() {
            match backup {
                Some(tmp) => {
                    if std::fs::rename(tmp, path).is_err() {
                        tracing::error!("还原同步前媒体失败");
                    }
                }
                None => {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}

impl super::SyncBundle {
    /// 只传清单有变化的附件，和数据共用一次提交。接收端再检查未传文件是否仍与清单一致。
    pub fn attach_lan_media(
        &mut self,
        root: &Path,
        images: &Path,
        peer: &SyncManifest,
    ) -> Result<usize, String> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let scope = self.included_scope.as_ref().ok_or("本机缺少范围")?;
        if !scope.any_media() {
            return Ok(0);
        }
        let mut manifest = scan_media_manifest_scoped(
            root,
            images,
            &self.device_name,
            scope.avatars,
            scope.gallery_images,
        )?;
        manifest.included_scope = Some(scope.clone());
        for (rel, entry) in &manifest.media {
            if peer.media.get(rel) == Some(entry) {
                continue;
            }
            let data = std::fs::read(resolve_existing_media_path(root, images, rel)?)
                .map_err(|_| "无法读取局域网附件")?;
            if sha256_hex(&data) != entry.sha256 {
                return Err("附件已更改，请重新同步".into());
            }
            self.lan_files.insert(rel.clone(), STANDARD.encode(data));
        }
        self.lan_manifest = Some(manifest);
        Ok(self.lan_files.len())
    }
    pub fn receive_lan(
        &self,
        db: &crate::models::db::Db,
        root: &Path,
        images: &Path,
        requested: &super::SyncScope,
        mirror: bool,
    ) -> Result<super::SyncReport, String> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let sent = self
            .included_scope
            .as_ref()
            .ok_or("发送端未声明范围，请升级后再推送")?;
        let scope = super::safeguards::effective_scope(self, requested, mirror)?;
        if &scope != sent {
            return Err("主机同步范围已变化，请重新同步".into());
        }
        let mut files = MediaChanges::default();
        let mut deleted = 0;
        if scope.any_media() {
            let manifest = self
                .lan_manifest
                .as_ref()
                .filter(|m| m.included_scope.as_ref() == Some(sent))
                .ok_or("缺少本次推送的附件清单，请升级后再试")?;
            let local =
                scan_media_manifest_scoped(root, images, "", scope.avatars, scope.gallery_images)?;
            for (rel, entry) in &manifest.media {
                if !scope.includes_media(rel) {
                    return Err("附件不在约定范围内".into());
                }
                let dest = resolve_media_path(root, images, rel)?;
                if local.media.get(rel) == Some(entry) {
                    continue;
                }
                let raw = self.lan_files.get(rel).ok_or("附件已变化，请重新推送")?;
                let data = STANDARD.decode(raw).map_err(|_| "局域网附件格式错误")?;
                files.install(&dest, &data, entry.size, &entry.sha256)?;
            }
            if mirror {
                deleted = files.stage_prune(
                    root,
                    images,
                    &manifest.media.keys().cloned().collect(),
                    scope.avatars,
                    scope.gallery_images,
                )?;
            }
        }
        let mut report = if mirror {
            super::apply_sync_bundle_mirror_scoped(db, root, self, &scope)?
        } else {
            super::apply_sync_bundle_scoped(db, root, self, &scope)?
        };
        files.commit();
        report.media_deleted = deleted;
        report.media_downloaded = self.lan_files.len();
        Ok(report)
    }
}
