//! 标准 WebDAV 客户端（兼容飞牛 fnOS / 坚果云 / Alist / Nextcloud，支持自定义同步范围与端到端加密 MORIENC1）。
use super::e2ee::{decrypt_blob, derive_webdav_passphrase_key, encrypt_blob, is_encrypted_blob};
use super::{
    apply_sync_bundle_mirror, apply_sync_bundle_scoped, decode_bundle_bytes, encode_bundle_gz,
    export_sync_bundle_scoped, prune_orphan_media_scoped, resolve_existing_media_path,
    resolve_media_path, scan_media_manifest_scoped, SyncConfig, SyncManifest, SyncReport,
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
    let mut req = client.get(url);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("拉取 WebDAV 文件失败: {e}"))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!(
            "拉取 WebDAV 文件返回 HTTP {}",
            resp.status().as_u16()
        ));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    Ok(Some(bytes.to_vec()))
}

async fn put_bytes(
    client: &Client,
    url: &str,
    user: &str,
    pass: &str,
    body: Vec<u8>,
    content_type: &str,
) -> Result<(), String> {
    let mut req = client
        .put(url)
        .header("Content-Type", content_type)
        .body(body);
    if !user.is_empty() {
        req = req.basic_auth(user, Some(pass));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("上传 WebDAV 文件失败: {e}"))?;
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
    let bundle_url = format!("{base}/bundle.json.gz");
    let remote_manifest: SyncManifest =
        match get_bytes(&client, &manifest_url, &cfg.webdav_username, &pass).await? {
            Some(bytes) => {
                let raw = maybe_decrypt(bytes, e2ee_key.as_ref(), WEBDAV_MANIFEST_AAD)?;
                serde_json::from_slice(&raw).unwrap_or_default()
            }
            None => SyncManifest::default(),
        };

    let mut report = SyncReport {
        direction: dir_mode.to_string(),
        mode: sync_mode.to_string(),
        ..Default::default()
    };

    // 1. Pull 阶段
    if dir_mode == "pull" || dir_mode == "both" {
        if let Some(bytes) = get_bytes(&client, &bundle_url, &cfg.webdav_username, &pass).await? {
            let plain = maybe_decrypt(bytes, e2ee_key.as_ref(), WEBDAV_BUNDLE_AAD)?;
            let remote_bundle = decode_bundle_bytes(&plain)?;
            let applied = if sync_mode == "mirror" {
                apply_sync_bundle_mirror(db, data_dir, &remote_bundle)?
            } else {
                apply_sync_bundle_scoped(db, data_dir, &remote_bundle, &cfg.scope)?
            };
            report.characters_merged = applied.characters_merged;
            report.sessions_merged = applied.sessions_merged;
            report.messages_merged = applied.messages_merged;
            report.world_books_merged = applied.world_books_merged;
            report.memory_merged = applied.memory_merged;
            report.usage_synced = applied.usage_synced;
            report.configs_updated = applied.configs_updated;
            report.characters_deleted = applied.characters_deleted;
            report.sessions_deleted = applied.sessions_deleted;
            report.world_books_deleted = applied.world_books_deleted;
            report.backup_created = applied.backup_created;
            report.backup_path = applied.backup_path;
        } else if sync_mode == "mirror" {
            return Err("WebDAV 远端尚无同步快照包，已中止镜像拉取以防清空本地数据".into());
        }
        if want_media {
            let local_manifest = scan_media_manifest_scoped(
                data_dir,
                images_dir,
                &cfg.device_name,
                include_avatars,
                include_gallery,
            );
            for (rel, r_entry) in &remote_manifest.media {
                let is_avatar = rel.starts_with("avatars/");
                let is_image = rel.starts_with("images/");
                if (is_avatar && !include_avatars) || (is_image && !include_gallery) {
                    continue;
                }
                let need = local_manifest
                    .media
                    .get(rel)
                    .is_none_or(|l| l.sha256 != r_entry.sha256);
                if !need {
                    continue;
                }
                let Ok(dest) = resolve_media_path(data_dir, images_dir, rel) else {
                    continue;
                };
                if let Some(bytes) = get_bytes(
                    &client,
                    &format!("{base}/media/{rel}"),
                    &cfg.webdav_username,
                    &pass,
                )
                .await?
                {
                    let aad = format!("mori-webdav-media-v1:{rel}");
                    let plain = maybe_decrypt(bytes, e2ee_key.as_ref(), aad.as_bytes())?;
                    if let Some(parent) = dest.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::write(&dest, &plain).is_ok() {
                        report.media_downloaded += 1;
                    }
                }
            }
            if sync_mode == "mirror" {
                let keep_rels: HashSet<String> = remote_manifest.media.keys().cloned().collect();
                report.media_deleted += prune_orphan_media_scoped(
                    data_dir,
                    images_dir,
                    &keep_rels,
                    include_avatars,
                    include_gallery,
                );
            }
        }
    }

    // 2. Push 阶段
    if dir_mode == "push" || dir_mode == "both" {
        let local_bundle = export_sync_bundle_scoped(db, data_dir, &cfg.device_name, &cfg.scope)?;
        let gz = encode_bundle_gz(&local_bundle)?;
        let (bundle_payload, bundle_ct) = if let Some(key) = e2ee_key.as_ref() {
            (
                encrypt_blob(key, WEBDAV_BUNDLE_AAD, &gz)?,
                "application/octet-stream",
            )
        } else {
            (gz, "application/gzip")
        };
        put_bytes(
            &client,
            &bundle_url,
            &cfg.webdav_username,
            &pass,
            bundle_payload,
            bundle_ct,
        )
        .await?;

        let local_manifest = scan_media_manifest_scoped(
            data_dir,
            images_dir,
            &cfg.device_name,
            include_avatars,
            include_gallery,
        );
        if want_media {
            for (rel, l_entry) in &local_manifest.media {
                let need = remote_manifest
                    .media
                    .get(rel)
                    .is_none_or(|r| r.sha256 != l_entry.sha256);
                if !need {
                    continue;
                }
                let Ok(src) = resolve_existing_media_path(data_dir, images_dir, rel) else {
                    continue;
                };
                if let Ok(bytes) = std::fs::read(&src) {
                    let payload = if let Some(key) = e2ee_key.as_ref() {
                        let aad = format!("mori-webdav-media-v1:{rel}");
                        encrypt_blob(key, aad.as_bytes(), &bytes)?
                    } else {
                        bytes
                    };
                    put_bytes(
                        &client,
                        &format!("{base}/media/{rel}"),
                        &cfg.webdav_username,
                        &pass,
                        payload,
                        "application/octet-stream",
                    )
                    .await?;
                    report.media_uploaded += 1;
                }
            }
            if sync_mode == "mirror" {
                for rel in remote_manifest.media.keys() {
                    if !local_manifest.media.contains_key(rel)
                        && delete_remote(
                            &client,
                            &format!("{base}/media/{rel}"),
                            &cfg.webdav_username,
                            &pass,
                        )
                        .await
                    {
                        report.media_deleted += 1;
                    }
                }
            }
        }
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
            &manifest_url,
            &cfg.webdav_username,
            &pass,
            m_payload,
            m_ct,
        )
        .await?;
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
