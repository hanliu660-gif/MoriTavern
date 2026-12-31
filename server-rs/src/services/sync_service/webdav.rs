//! 标准 WebDAV 客户端（兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud，支持自定义同步范围与端到端加密 MORIENC1）。
use super::e2ee::{decrypt_blob, derive_webdav_passphrase_key, encrypt_blob, is_encrypted_blob};
use super::{
    apply_sync_bundle_mirror_scoped, apply_sync_bundle_scoped, decode_bundle_bytes,
    encode_bundle_gz, export_sync_bundle_scoped, resolve_existing_media_path, resolve_media_path,
    scan_media_manifest_scoped, SyncConfig, SyncManifest, SyncReport,
};
use crate::models::db::Db;
use reqwest::{Client, Method, StatusCode};
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

const WEBDAV_BUNDLE_AAD: &[u8] = b"mori-webdav-bundle-v1";
const WEBDAV_MANIFEST_AAD: &[u8] = b"mori-webdav-manifest-v1";

fn build_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("moritavern-sync/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

fn normalized_base(raw: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err("请先填写 WebDAV 地址".into());
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("WebDAV 地址必须以 http:// 或 https:// 开头".into());
    }
    Ok(url.to_string())
}

fn object_id(value: &str) -> Result<&str, String> {
    uuid::Uuid::parse_str(value).map_err(|_| "WebDAV 清单对象编号无效")?;
    Ok(value)
}
fn media_url(base: &str, manifest: &SyncManifest, rel: &str) -> Result<String, String> {
    let mut url = reqwest::Url::parse(base).map_err(|_| "无效的 WebDAV 地址")?;
    let (folder, name) = rel.split_once('/').ok_or("媒体路径无效")?;
    let object = match manifest.media_objects.get(rel) {
        Some(id) => format!("sync-{}.bin", object_id(id)?),
        None => name.to_owned(),
    };
    url.path_segments_mut()
        .map_err(|_| "WebDAV 目录无效")?
        .pop_if_empty()
        .extend(["media", folder, &object]);
    Ok(url.into())
}

async fn ensure_dir(client: &Client, url: &str, user: &str, pass: &str) -> Result<(), String> {
    let mkcol = Method::from_bytes(b"MKCOL").map_err(|e| e.to_string())?;
    let mut req = client.request(mkcol, url);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("连接 WebDAV 目录失败: {e}"))?;
    let code = resp.status();
    if code.is_success()
        || code == StatusCode::METHOD_NOT_ALLOWED
        || code == StatusCode::MOVED_PERMANENTLY
        || code == StatusCode::CONFLICT
    {
        Ok(())
    } else if code == StatusCode::UNAUTHORIZED || code == StatusCode::FORBIDDEN {
        Err(format!(
            "WebDAV 鉴权失败（HTTP {}），请检查账号或应用专用密码",
            code.as_u16()
        ))
    } else {
        Err(format!("创建 WebDAV 目录失败（HTTP {}）", code.as_u16()))
    }
}

async fn get_bytes(
    client: &Client,
    url: &str,
    user: &str,
    pass: &str,
) -> Result<Option<Vec<u8>>, String> {
    Ok(get_versioned(client, url, user, pass).await?.0)
}

async fn get_versioned(
    client: &Client,
    url: &str,
    user: &str,
    pass: &str,
) -> Result<(Option<Vec<u8>>, Option<reqwest::header::HeaderValue>), String> {
    let mut req = client.get(url);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("拉取 WebDAV 文件失败: {e}"))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok((None, None));
    }
    if !resp.status().is_success() {
        return Err(format!(
            "拉取 WebDAV 文件返回 HTTP {}",
            resp.status().as_u16()
        ));
    }
    let version = resp
        .headers()
        .get(reqwest::header::ETAG)
        .filter(|v| {
            let b = v.as_bytes();
            b.len() >= 2 && b.starts_with(b"\"") && b.ends_with(b"\"")
        })
        .cloned();
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    Ok((Some(bytes.to_vec()), version))
}

async fn put_bytes(
    client: &Client,
    url: &str,
    user: &str,
    pass: &str,
    body: Vec<u8>,
    content_type: &str,
    condition: Option<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>,
) -> Result<(), String> {
    let mut req = client
        .put(url)
        .header("Content-Type", content_type)
        .body(body);
    if let Some((name, value)) = condition {
        req = req.header(name, value);
    }
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("上传 WebDAV 文件失败: {e}"))?;
    if resp.status() == StatusCode::PRECONDITION_FAILED {
        return Err("另一台设备已更新 WebDAV 清单，请重新同步".into());
    }
    if !resp.status().is_success() {
        return Err(format!(
            "上传 WebDAV 文件返回 HTTP {}",
            resp.status().as_u16()
        ));
    }
    Ok(())
}

async fn delete_remote(client: &Client, url: &str, user: &str, pass: &str) -> bool {
    let mut req = client.delete(url);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    req.send()
        .await
        .is_ok_and(|r| r.status().is_success() || r.status() == StatusCode::NOT_FOUND)
}

fn maybe_decrypt(
    bytes: Vec<u8>,
    e2ee_key: Option<&[u8; 32]>,
    aad: &[u8],
) -> Result<Vec<u8>, String> {
    if is_encrypted_blob(&bytes) {
        let Some(key) = e2ee_key else {
            return Err(
                "远端 WebDAV 数据已启用端到端加密，请先开启「WebDAV 端到端加密」并填写正确口令"
                    .into(),
            );
        };
        decrypt_blob(key, aad, &bytes)
    } else {
        Ok(bytes)
    }
}

/// 探测 WebDAV 连通性与写入权限（不留垃圾文件）。
pub async fn test_webdav(cfg: &SyncConfig) -> Result<String, String> {
    let base = normalized_base(&cfg.webdav_url)?;
    let pass = cfg.decrypt_password()?;
    let client = build_client()?;
    ensure_dir(&client, &base, &cfg.webdav_username, &pass).await?;
    let probe_url = format!("{base}/.kedai-probe.txt");
    put_bytes(
        &client,
        &probe_url,
        &cfg.webdav_username,
        &pass,
        b"kedai-sync-ok".to_vec(),
        "text/plain",
        None,
    )
    .await?;
    let mut del = client.delete(&probe_url);
    if !cfg.webdav_username.is_empty() {
        del = del.basic_auth(&cfg.webdav_username, Some(&pass));
    }
    let _ = del.send().await;
    Ok("WebDAV 连接与读写权限验证通过".into())
}

/// 执行 WebDAV 同步（支持 SyncScope 自定义范围 + 可选端到端加密 MORIENC1）。
pub async fn run_webdav_sync(
    db: &Db,
    data_dir: &Path,
    images_dir: &Path,
    cfg: &SyncConfig,
    direction: &str,
    mode: &str,
) -> Result<SyncReport, String> {
    let base = normalized_base(&cfg.webdav_url)?;
    let pass = cfg.decrypt_password()?;
    let e2ee_key = if cfg.webdav_e2ee_enabled {
        let phrase = cfg.decrypt_webdav_e2ee_passphrase()?;
        if phrase.trim().is_empty() {
            return Err("已开启 WebDAV 端到端加密，请先设置并保存加密口令".into());
        }
        Some(derive_webdav_passphrase_key(&phrase)?)
    } else {
        None
    };

    let client = build_client()?;
    let sync_mode = if mode == "mirror" { "mirror" } else { "merge" };
    let dir_mode = match direction {
        "push" | "pull" | "both" => direction,
        _ => "both",
    };
    if sync_mode == "mirror" && dir_mode == "both" {
        return Err("镜像模式仅支持单向「镜像推送」或「镜像拉取」，请选择明确方向".into());
    }

    let include_avatars = cfg.sync_media && cfg.scope.avatars;
    let include_gallery = cfg.sync_media && cfg.scope.gallery_images;
    let want_media = include_avatars || include_gallery;

    ensure_dir(&client, &base, &cfg.webdav_username, &pass).await?;
    if want_media {
        ensure_dir(
            &client,
            &format!("{base}/media"),
            &cfg.webdav_username,
            &pass,
        )
        .await?;
        if include_avatars {
            ensure_dir(
                &client,
                &format!("{base}/media/avatars"),
                &cfg.webdav_username,
                &pass,
            )
            .await?;
        }
        if include_gallery {
            ensure_dir(
                &client,
                &format!("{base}/media/images"),
                &cfg.webdav_username,
                &pass,
            )
            .await?;
        }
    }

    let manifest_url = format!("{base}/manifest.json");
    // 清单是唯一提交点。先读清单，再按其中的不可变对象名取包，兼容旧版固定文件名。
    let scope = cfg.scope.with_media(cfg.sync_media);
    let (before, version) =
        get_versioned(&client, &manifest_url, &cfg.webdav_username, &pass).await?;
    let remote_manifest: SyncManifest = match before.clone() {
        Some(bytes) => {
            let raw = maybe_decrypt(bytes, e2ee_key.as_ref(), WEBDAV_MANIFEST_AAD)?;
            serde_json::from_slice(&raw).map_err(|_| "WebDAV 媒体清单不完整，已停止同步")?
        }
        None => SyncManifest::default(),
    };
    let old_name = match &remote_manifest.bundle_object {
        Some(id) => format!("bundle-{}.gz", object_id(id)?),
        None => "bundle.json.gz".into(),
    };
    let remote = get_bytes(
        &client,
        &format!("{base}/{old_name}"),
        &cfg.webdav_username,
        &pass,
    )
    .await?
    .map(|bytes| {
        let plain = maybe_decrypt(bytes, e2ee_key.as_ref(), WEBDAV_BUNDLE_AAD)?;
        decode_bundle_bytes(&plain)
    })
    .transpose()?;
    if before.is_some() != remote.is_some() || (dir_mode == "pull" && remote.is_none()) {
        return Err("WebDAV 快照或媒体清单缺失，已停止同步".into());
    }
    if let Some(b) = &remote {
        if remote_manifest.bundle_object.is_some()
            && (b.included_scope != remote_manifest.included_scope
                || remote_manifest.schema_version != 2)
        {
            return Err("WebDAV 快照与清单不一致".into());
        }
    }
    for rel in remote_manifest.media.keys() {
        resolve_media_path(data_dir, images_dir, rel)?;
    }

    let mut report = SyncReport {
        direction: dir_mode.to_string(),
        mode: sync_mode.to_string(),
        ..Default::default()
    };

    // 1. Pull 阶段
    if dir_mode == "pull" || dir_mode == "both" {
        if let Some(remote_bundle) = remote.as_ref() {
            let included =
                super::safeguards::effective_scope(remote_bundle, &scope, sync_mode == "mirror")?;
            let mut media = super::media::MediaChanges::default();
            if included.any_media() {
                let local = scan_media_manifest_scoped(
                    data_dir,
                    images_dir,
                    &cfg.device_name,
                    included.avatars,
                    included.gallery_images,
                )?;
                for (rel, entry) in &remote_manifest.media {
                    if !included.includes_media(rel) || local.media.get(rel) == Some(entry) {
                        continue;
                    }
                    let dest = resolve_media_path(data_dir, images_dir, rel)?;
                    let bytes = get_bytes(
                        &client,
                        &media_url(&base, &remote_manifest, rel)?,
                        &cfg.webdav_username,
                        &pass,
                    )
                    .await?
                    .ok_or("WebDAV 媒体清单中的附件缺失，已停止同步")?;
                    let aad = format!("mori-webdav-media-v1:{rel}");
                    let plain = maybe_decrypt(bytes, e2ee_key.as_ref(), aad.as_bytes())?;
                    media.install(&dest, &plain, entry.size, &entry.sha256)?;
                    report.media_downloaded += 1;
                }
            }
            if sync_mode == "mirror" && included.any_media() {
                let keep_rels: HashSet<String> = remote_manifest.media.keys().cloned().collect();
                report.media_deleted += media.stage_prune(
                    data_dir,
                    images_dir,
                    &keep_rels,
                    included.avatars,
                    included.gallery_images,
                )?;
            }
            let applied = if sync_mode == "mirror" {
                apply_sync_bundle_mirror_scoped(db, data_dir, remote_bundle, &scope)?
            } else {
                apply_sync_bundle_scoped(db, data_dir, remote_bundle, &scope)?
            };
            report.script_authorization_reset_ids = applied.script_authorization_reset_ids;
            report.characters_merged = applied.characters_merged;
            report.sessions_merged = applied.sessions_merged;
            report.messages_merged = applied.messages_merged;
            report.world_books_merged = applied.world_books_merged;
            report.memory_merged = applied.memory_merged;
            report.usage_synced = applied.usage_synced;
            report.configs_updated = applied.configs_updated;
            report.configs_applied = applied.configs_applied;
            report.skipped_sessions += applied.skipped_sessions;
            report.conflicts += applied.conflicts;
            report.forks += applied.forks;
            report.characters_deleted = applied.characters_deleted;
            report.sessions_deleted = applied.sessions_deleted;
            report.world_books_deleted = applied.world_books_deleted;
            report.backup_created = applied.backup_created;
            report.backup_path = applied.backup_path;
            media.commit();
        }
    }

    if dir_mode == "push" || dir_mode == "both" {
        let mut local_bundle = export_sync_bundle_scoped(db, data_dir, &cfg.device_name, &scope)?;
        if let Some(old) = remote {
            report.remote_copies +=
                local_bundle.prepare_push(old, &scope, sync_mode == "mirror", data_dir)?;
        }
        let gz = encode_bundle_gz(&local_bundle)?;
        let (bundle_payload, bundle_ct) = if let Some(key) = e2ee_key.as_ref() {
            (
                encrypt_blob(key, WEBDAV_BUNDLE_AAD, &gz)?,
                "application/octet-stream",
            )
        } else {
            (gz, "application/gzip")
        };
        let mut local_manifest = scan_media_manifest_scoped(
            data_dir,
            images_dir,
            &cfg.device_name,
            include_avatars,
            include_gallery,
        )?;
        let new_id = uuid::Uuid::new_v4().to_string();
        local_manifest.included_scope = local_bundle.included_scope.clone();
        local_manifest.schema_version = 2;
        local_manifest.bundle_object = Some(new_id.clone());
        local_manifest.media_objects = remote_manifest.media_objects.clone();
        let bundle_url = format!("{base}/bundle-{new_id}.gz");
        if want_media {
            for (rel, l_entry) in &local_manifest.media {
                let need = remote_manifest
                    .media
                    .get(rel)
                    .is_none_or(|r| r.sha256 != l_entry.sha256);
                if !need {
                    continue;
                }
                let src = resolve_existing_media_path(data_dir, images_dir, rel)?;
                let bytes = std::fs::read(&src).map_err(|e| format!("读取本机媒体失败：{e}"))?;
                if super::media::sha256_hex(&bytes) != l_entry.sha256 {
                    return Err("上传期间媒体已变化，请重新同步".into());
                }
                {
                    let payload = if let Some(key) = e2ee_key.as_ref() {
                        let aad = format!("mori-webdav-media-v1:{rel}");
                        encrypt_blob(key, aad.as_bytes(), &bytes)?
                    } else {
                        bytes
                    };
                    // 每次上传使用独立对象。竞争发布失败时，未引用对象不能覆盖胜出设备的附件。
                    local_manifest
                        .media_objects
                        .insert(rel.clone(), uuid::Uuid::new_v4().to_string());
                    put_bytes(
                        &client,
                        &media_url(&base, &local_manifest, rel)?,
                        &cfg.webdav_username,
                        &pass,
                        payload,
                        "application/octet-stream",
                        None,
                    )
                    .await?;
                    report.media_uploaded += 1;
                }
            }
        }
        for (rel, entry) in &remote_manifest.media {
            if !scope.includes_media(rel) || sync_mode != "mirror" {
                local_manifest
                    .media
                    .entry(rel.clone())
                    .or_insert_with(|| entry.clone());
            }
        }
        local_manifest
            .media_objects
            .retain(|rel, _| local_manifest.media.contains_key(rel));
        let m_bytes = serde_json::to_vec_pretty(&local_manifest).map_err(|e| e.to_string())?;
        let (m_payload, m_ct) = if let Some(key) = e2ee_key.as_ref() {
            (
                encrypt_blob(key, WEBDAV_MANIFEST_AAD, &m_bytes)?,
                "application/octet-stream",
            )
        } else {
            (m_bytes, "application/json")
        };
        put_bytes(
            &client,
            &bundle_url,
            &cfg.webdav_username,
            &pass,
            bundle_payload,
            bundle_ct,
            None,
        )
        .await?;

        if get_bytes(&client, &manifest_url, &cfg.webdav_username, &pass).await? != before {
            return Err("另一台设备已更新 WebDAV 清单，请重新同步".into());
        }
        put_bytes(
            &client,
            &manifest_url,
            &cfg.webdav_username,
            &pass,
            m_payload,
            m_ct,
            if before.is_none() {
                Some((
                    reqwest::header::IF_NONE_MATCH,
                    reqwest::header::HeaderValue::from_static("*"),
                ))
            } else {
                version.map(|v| (reqwest::header::IF_MATCH, v))
            },
        )
        .await?;
        // 发布成功后才回收不再引用的旧对象。清理失败只会多占空间。
        if remote_manifest.bundle_object.is_some() {
            let _ = delete_remote(
                &client,
                &format!("{base}/{old_name}"),
                &cfg.webdav_username,
                &pass,
            )
            .await;
        }
        for rel in remote_manifest.media.keys() {
            let removed = !local_manifest.media.contains_key(rel);
            let replaced =
                remote_manifest.media_objects.get(rel) != local_manifest.media_objects.get(rel);
            if (removed || replaced)
                && delete_remote(
                    &client,
                    &media_url(&base, &remote_manifest, rel)?,
                    &cfg.webdav_username,
                    &pass,
                )
                .await
                && removed
            {
                report.media_deleted += 1;
            }
        }
    }

    let enc_tag = if e2ee_key.is_some() { "加密 " } else { "" };
    report.summary = if sync_mode == "mirror" {
        format!(
            "{enc_tag}WebDAV 镜像（{}）完成：对齐 {} 角色 / {} 会话 / {} 配置，清理 {} 角色 / {} 会话 / {} 世界书 / {} 媒体，媒体上传 {} / 下载 {}",
            dir_mode,
            report.characters_merged,
            report.sessions_merged,
            report.configs_updated,
            report.characters_deleted,
            report.sessions_deleted,
            report.world_books_deleted,
            report.media_deleted,
            report.media_uploaded,
            report.media_downloaded
        )
    } else {
        format!(
            "{enc_tag}WebDAV（{}）完成：合并 {} 角色 / {} 会话 / {} 消息 / {} 记忆 / {} 配置，媒体上传 {} / 下载 {}",
            dir_mode,
            report.characters_merged,
            report.sessions_merged,
            report.messages_merged,
            report.memory_merged,
            report.configs_updated,
            report.media_uploaded,
            report.media_downloaded
        )
    };
    Ok(report)
}
