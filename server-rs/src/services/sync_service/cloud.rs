//! MoriSync 自建零知识端到端加密（E2EE）云同步客户端。
//!
//! 关键零知识保证：
//! - 主密码永不离机：仅上传不可逆 `AuthHash` 与由 `WrapKey` 包裹的 `wrapped_vault_key`；
//! - 所有快照（含角色、聊天、记忆、累计用量、白名单配置与媒体文件名索引）均在本地 gzip + AES-256-GCM
//!   封装为 `MORIENC1` 后上传；
//! - 媒体文件使用每用户独立的 HMAC 盲索引 `blind_id` 上传密文，服务端无法获知文件名或跨用户指纹比对；
//! - `settings.json` 与一切 API Key 永久不进入同步包。

use super::e2ee::{
    blind_media_id, decode_recovery_key, decrypt_blob, derive_master_keys,
    derive_recovery_auth_hash, encode_recovery_key, encrypt_blob, generate_kdf_salt,
    generate_vault_key, unwrap_vault_key, wrap_vault_key, DEFAULT_KDF_ITERS,
};
use super::{
    apply_sync_bundle_mirror, apply_sync_bundle_scoped, export_sync_bundle_scoped,
    normalize_http_url, prune_orphan_media_scoped, resolve_existing_media_path, resolve_media_path,
    scan_media_manifest_scoped, SyncBundle, SyncConfig, SyncReport,
};
use crate::models::db::Db;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

const SNAPSHOT_AAD: &[u8] = b"mori-cloud-snapshot-v1";

fn build_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("moritavern-sync/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

fn clean_cloud_base(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请先填写自建同步服务器地址（例如 https://your-sync.example/sync）".into());
    }
    normalize_http_url(trimmed)
}

async fn extract_server_error(resp: reqwest::Response, fallback: &str) -> String {
    let status = resp.status();
    if let Ok(text) = resp.text().await {
        if let Ok(val) = serde_json::from_str::<Value>(&text) {
            if let Some(msg) = val.get("error").and_then(|v| v.as_str()) {
                if !msg.trim().is_empty() {
                    return msg.to_string();
                }
            }
        }
        let trimmed = text.trim();
        if !trimmed.is_empty() && trimmed.len() < 240 {
            return format!("{fallback}（HTTP {}：{trimmed}）", status.as_u16());
        }
    }
    format!("{fallback}（HTTP {}）", status.as_u16())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudServerInfo {
    pub service: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub e2ee: bool,
    #[serde(default)]
    pub register_mode: String,
    #[serde(default)]
    pub default_quota_bytes: u64,
    #[serde(default)]
    pub max_snapshot_bytes: u64,
    #[serde(default)]
    pub max_media_bytes: u64,
    #[serde(default)]
    pub max_total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudVaultMeta {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub snapshot_bytes: u64,
    #[serde(default)]
    pub media_bytes: u64,
    #[serde(default)]
    pub media_count: usize,
    #[serde(default)]
    pub used_bytes: u64,
    #[serde(default)]
    pub quota_bytes: u64,
    #[serde(default)]
    pub max_snapshot_bytes: u64,
    #[serde(default)]
    pub max_media_bytes: u64,
    #[serde(default)]
    pub active_media_ids: Vec<String>,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct CloudAuthOutcome {
    pub cloud_url: String,
    pub user_id: String,
    pub username: String,
    pub access_token: String,
    pub vault_key: [u8; 32],
    pub quota_bytes: u64,
    pub used_bytes: u64,
    pub snapshot_bytes: u64,
    pub media_bytes: u64,
    pub rev: u64,
    pub recovery_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudMediaClearResult {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CloudMediaIndexEntry {
    sha256: String,
    blind_id: String,
    size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CloudSnapshotEnvelope {
    schema_version: u32,
    bundle: SyncBundle,
    #[serde(default)]
    media_index: BTreeMap<String, CloudMediaIndexEntry>,
}

fn encode_encrypted_envelope(
    vault_key: &[u8; 32],
    env: &CloudSnapshotEnvelope,
) -> Result<Vec<u8>, String> {
    let json_bytes = serde_json::to_vec(env).map_err(|e| format!("序列化同步快照失败: {e}"))?;
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&json_bytes).map_err(|e| e.to_string())?;
    let gz = enc.finish().map_err(|e| e.to_string())?;
    encrypt_blob(vault_key, SNAPSHOT_AAD, &gz)
}

fn decode_encrypted_envelope(
    vault_key: &[u8; 32],
    cipher: &[u8],
) -> Result<CloudSnapshotEnvelope, String> {
    let gz = decrypt_blob(vault_key, SNAPSHOT_AAD, cipher)?;
    let mut dec = GzDecoder::new(&gz[..]);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)
        .map_err(|e| format!("解压云端同步快照失败: {e}"))?;
    serde_json::from_slice::<CloudSnapshotEnvelope>(&raw)
        .map_err(|e| format!("解析云端同步快照失败: {e}"))
}

/// 探测目标自建同步节点状态（注册模式、配额上限、单文件上限）。
pub async fn fetch_cloud_info(cloud_url: &str) -> Result<CloudServerInfo, String> {
    let base = clean_cloud_base(cloud_url)?;
    let client = build_client()?;
    let resp = client
        .get(format!("{base}/health"))
        .send()
        .await
        .map_err(|e| format!("连接同步服务器失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(extract_server_error(resp, "同步节点状态异常").await);
    }
    let info = resp
        .json::<CloudServerInfo>()
        .await
        .map_err(|e| format!("同步节点返回格式无效（请确认该地址为 MoriSync 服务端）: {e}"))?;
    if info.service != "mori-sync-server" {
        return Err("目标地址不是有效的 MoriSync 零知识同步服务端".into());
    }
    Ok(info)
}

/// 本地派生零知识密钥并注册新账号，返回仅展示一次的恢复密钥（Recovery Key）。
pub async fn register_cloud(
    cloud_url: &str,
    username: &str,
    password: &str,
    invite_code: Option<&str>,
) -> Result<CloudAuthOutcome, String> {
    let base = clean_cloud_base(cloud_url)?;
    let uname = username.trim();
    if uname.len() < 3 || uname.len() > 32 {
        return Err("用户名长度须为 3–32 个字符".into());
    }
    let salt = generate_kdf_salt()?;
    let vault_key = generate_vault_key()?;
    let derived = derive_master_keys(password, &salt, DEFAULT_KDF_ITERS)?;
    let wrapped_vault_key = wrap_vault_key(&derived.wrap_key, &vault_key)?;
    let recovery_auth_hash = derive_recovery_auth_hash(&vault_key);
    let recovery_key = encode_recovery_key(&vault_key);

    let client = build_client()?;
    let resp = client
        .post(format!("{base}/v1/auth/register"))
        .json(&json!({
            "username": uname,
            "kdf_salt": salt,
            "kdf_iters": DEFAULT_KDF_ITERS,
            "auth_hash": derived.auth_hash_b64,
            "recovery_auth_hash": recovery_auth_hash,
            "wrapped_vault_key": wrapped_vault_key,
            "invite_code": invite_code.map(str::trim).filter(|s| !s.is_empty()),
        }))
        .send()
        .await
        .map_err(|e| format!("连接同步服务器失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(extract_server_error(resp, "注册失败").await);
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析注册响应失败: {e}"))?;
    Ok(CloudAuthOutcome {
        cloud_url: base,
        user_id: val["user_id"].as_str().unwrap_or("").to_string(),
        username: val["username"].as_str().unwrap_or(uname).to_string(),
        access_token: val["access_token"].as_str().unwrap_or("").to_string(),
        vault_key,
        quota_bytes: val["quota_bytes"].as_u64().unwrap_or(0),
        used_bytes: val["used_bytes"].as_u64().unwrap_or(0),
        snapshot_bytes: val["snapshot_bytes"].as_u64().unwrap_or(0),
        media_bytes: val["media_bytes"].as_u64().unwrap_or(0),
        rev: val["rev"].as_u64().unwrap_or(0),
        recovery_key: Some(recovery_key),
    })
}

/// 零知识登录：先取盐值在本地派生 AuthHash 与 WrapKey，登录后在本地解包 VaultKey。
pub async fn login_cloud(
    cloud_url: &str,
    username: &str,
    password: &str,
) -> Result<CloudAuthOutcome, String> {
    let base = clean_cloud_base(cloud_url)?;
    let uname = username.trim();
    if uname.is_empty() {
        return Err("请输入用户名".into());
    }
    let client = build_client()?;
    let params_resp = client
        .get(format!("{base}/v1/auth/params"))
        .query(&[("username", uname)])
        .send()
        .await
        .map_err(|e| format!("连接同步服务器失败: {e}"))?;
    if !params_resp.status().is_success() {
        return Err(extract_server_error(params_resp, "获取登录参数失败").await);
    }
    let pval: Value = params_resp
        .json()
        .await
        .map_err(|e| format!("解析登录参数失败: {e}"))?;
    let kdf_salt = pval["kdf_salt"].as_str().ok_or("服务端缺少 kdf_salt")?;
    let kdf_iters = pval["kdf_iters"]
        .as_u64()
        .unwrap_or(DEFAULT_KDF_ITERS as u64) as u32;

    let derived = derive_master_keys(password, kdf_salt, kdf_iters)?;
    let login_resp = client
        .post(format!("{base}/v1/auth/login"))
        .json(&json!({
            "username": uname,
            "auth_hash": derived.auth_hash_b64,
        }))
        .send()
        .await
        .map_err(|e| format!("登录请求失败: {e}"))?;
    if !login_resp.status().is_success() {
        return Err(extract_server_error(login_resp, "登录失败").await);
    }
    let val: Value = login_resp
        .json()
        .await
        .map_err(|e| format!("解析登录响应失败: {e}"))?;
    let wrapped = val["wrapped_vault_key"]
        .as_str()
        .ok_or("服务端未返回 wrapped_vault_key")?;
    let vault_key = unwrap_vault_key(&derived.wrap_key, wrapped)?;

    Ok(CloudAuthOutcome {
        cloud_url: base,
        user_id: val["user_id"].as_str().unwrap_or("").to_string(),
        username: val["username"].as_str().unwrap_or(uname).to_string(),
        access_token: val["access_token"].as_str().unwrap_or("").to_string(),
        vault_key,
        quota_bytes: val["quota_bytes"].as_u64().unwrap_or(0),
        used_bytes: val["used_bytes"].as_u64().unwrap_or(0),
        snapshot_bytes: val["snapshot_bytes"].as_u64().unwrap_or(0),
        media_bytes: val["media_bytes"].as_u64().unwrap_or(0),
        rev: val["rev"].as_u64().unwrap_or(0),
        recovery_key: None,
    })
}

/// 忘记主密码时，凭注册时保存的恢复密钥（Recovery Key）在本地重设主密码并无缝找回全部加密数据。
pub async fn recover_cloud(
    cloud_url: &str,
    username: &str,
    recovery_key: &str,
    new_password: &str,
) -> Result<CloudAuthOutcome, String> {
    let base = clean_cloud_base(cloud_url)?;
    let uname = username.trim();
    if uname.is_empty() {
        return Err("请输入用户名".into());
    }
    let vault_key = decode_recovery_key(recovery_key)?;
    let recovery_auth_hash = derive_recovery_auth_hash(&vault_key);
    let new_salt = generate_kdf_salt()?;
    let new_derived = derive_master_keys(new_password, &new_salt, DEFAULT_KDF_ITERS)?;
    let new_wrapped = wrap_vault_key(&new_derived.wrap_key, &vault_key)?;

    let client = build_client()?;
    let resp = client
        .post(format!("{base}/v1/auth/recover"))
        .json(&json!({
            "username": uname,
            "recovery_auth_hash": recovery_auth_hash,
            "new_kdf_salt": new_salt,
            "new_kdf_iters": DEFAULT_KDF_ITERS,
            "new_auth_hash": new_derived.auth_hash_b64,
            "new_wrapped_vault_key": new_wrapped,
        }))
        .send()
        .await
        .map_err(|e| format!("请求找回密码失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(extract_server_error(resp, "恢复密钥校验失败").await);
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析找回响应失败: {e}"))?;
    Ok(CloudAuthOutcome {
        cloud_url: base,
        user_id: val["user_id"].as_str().unwrap_or("").to_string(),
        username: val["username"].as_str().unwrap_or(uname).to_string(),
        access_token: val["access_token"].as_str().unwrap_or("").to_string(),
        vault_key,
        quota_bytes: val["quota_bytes"].as_u64().unwrap_or(0),
        used_bytes: val["used_bytes"].as_u64().unwrap_or(0),
        snapshot_bytes: val["snapshot_bytes"].as_u64().unwrap_or(0),
        media_bytes: val["media_bytes"].as_u64().unwrap_or(0),
        rev: val["rev"].as_u64().unwrap_or(0),
        recovery_key: None,
    })
}

pub async fn get_cloud_meta(cfg: &SyncConfig) -> Result<CloudVaultMeta, String> {
    let base = clean_cloud_base(&cfg.cloud_url)?;
    let token = cfg.decrypt_cloud_token()?;
    let client = build_client()?;
    let resp = client
        .get(format!("{base}/v1/vault/meta"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("获取云端空间状态失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(extract_server_error(resp, "获取云端空间状态失败").await);
    }
    resp.json::<CloudVaultMeta>()
        .await
        .map_err(|e| format!("解析云端空间元数据失败: {e}"))
}

pub async fn clear_cloud_media(cfg: &SyncConfig) -> Result<CloudMediaClearResult, String> {
    let base = clean_cloud_base(&cfg.cloud_url)?;
    let token = cfg.decrypt_cloud_token()?;
    let client = build_client()?;
    let resp = client
        .delete(format!("{base}/v1/vault/media"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("清空云端媒体缓存失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(extract_server_error(resp, "清空云端媒体缓存失败").await);
    }
    resp.json::<CloudMediaClearResult>()
        .await
        .map_err(|e| format!("解析清理结果失败: {e}"))
}

async fn pull_cloud_snapshot(
    client: &Client,
    base: &str,
    token: &str,
    vault_key: &[u8; 32],
) -> Result<Option<(CloudSnapshotEnvelope, u64)>, String> {
    let resp = client
        .get(format!("{base}/v1/vault/snapshot"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("拉取云端加密快照失败: {e}"))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(extract_server_error(resp, "拉取云端加密快照失败").await);
    }
    let rev = resp
        .headers()
        .get("x-vault-rev")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let env = decode_encrypted_envelope(vault_key, &bytes)?;
    Ok(Some((env, rev)))
}

/// 执行零知识端到端加密云同步（支持 both / push / pull + merge / mirror + 409 乐观锁自动重试）。
pub async fn run_cloud_sync(
    db: &Db,
    data_dir: &Path,
    images_dir: &Path,
    cfg: &SyncConfig,
    direction: &str,
    mode: &str,
) -> Result<(SyncReport, u64, CloudVaultMeta), String> {
    let base = clean_cloud_base(&cfg.cloud_url)?;
    let token = cfg.decrypt_cloud_token()?;
    let vault_key = cfg.decrypt_cloud_vault_key()?;
    let client = build_client()?;

    let sync_mode = if mode == "mirror" { "mirror" } else { "merge" };
    let dir_mode = match direction {
        "push" | "pull" | "both" => direction,
        _ => "both",
    };
    if sync_mode == "mirror" && dir_mode == "both" {
        return Err("镜像模式仅支持单向「镜像推送」或「镜像拉取」，请明确选择方向".into());
    }

    let mut meta = get_cloud_meta(cfg).await?;
    let mut current_rev = meta.rev;
    let mut remote_media_index: BTreeMap<String, CloudMediaIndexEntry> = BTreeMap::new();

    let mut report = SyncReport {
        direction: dir_mode.to_string(),
        mode: sync_mode.to_string(),
        ..Default::default()
    };

    // 1. Pull 阶段
    if dir_mode == "pull" || dir_mode == "both" {
        if let Some((env, rev)) = pull_cloud_snapshot(&client, &base, &token, &vault_key).await? {
            current_rev = rev.max(current_rev);
            remote_media_index = env.media_index.clone();
            let applied = if sync_mode == "mirror" {
                apply_sync_bundle_mirror(db, data_dir, &env.bundle)?
            } else {
                apply_sync_bundle_scoped(db, data_dir, &env.bundle, &cfg.scope)?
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

            if cfg.scope.any_media() {
                let local_manifest = scan_media_manifest_scoped(
                    data_dir,
                    images_dir,
                    &cfg.device_name,
                    cfg.scope.avatars,
                    cfg.scope.gallery_images,
                );
                for (rel, entry) in &env.media_index {
                    let is_avatar = rel.starts_with("avatars/");
                    let is_image = rel.starts_with("images/");
                    if (is_avatar && !cfg.scope.avatars) || (is_image && !cfg.scope.gallery_images)
                    {
                        continue;
                    }
                    let need = local_manifest
                        .media
                        .get(rel)
                        .is_none_or(|l| l.sha256 != entry.sha256);
                    if !need {
                        continue;
                    }
                    let Ok(dest) = resolve_media_path(data_dir, images_dir, rel) else {
                        continue;
                    };
                    if let Ok(resp) = client
                        .get(format!("{base}/v1/vault/media/{}", entry.blind_id))
                        .bearer_auth(&token)
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            if let Ok(cipher) = resp.bytes().await {
                                let aad = format!("mori-cloud-media-v1:{}", entry.blind_id);
                                if let Ok(plain) = decrypt_blob(&vault_key, aad.as_bytes(), &cipher)
                                {
                                    if let Some(parent) = dest.parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    if std::fs::write(&dest, &plain).is_ok() {
                                        report.media_downloaded += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                if sync_mode == "mirror" {
                    let keep_rels: HashSet<String> = env.media_index.keys().cloned().collect();
                    report.media_deleted += prune_orphan_media_scoped(
                        data_dir,
                        images_dir,
                        &keep_rels,
                        cfg.scope.avatars,
                        cfg.scope.gallery_images,
                    );
                }
            }
        } else if sync_mode == "mirror" {
            return Err("云端尚无加密同步快照，已中止镜像拉取以防清空本地数据".into());
        }
    }

    // 2. Push 阶段
    let mut skipped_oversize_media = 0usize;
    if dir_mode == "push" || dir_mode == "both" {
        let mut remote_active_ids: HashSet<String> =
            meta.active_media_ids.iter().cloned().collect();
        let max_media_bytes = if meta.max_media_bytes > 0 {
            meta.max_media_bytes
        } else {
            5 * 1024 * 1024
        };

        // 计算本地勾选范围内的媒体索引并增量上传缺失密文
        let mut next_media_index: BTreeMap<String, CloudMediaIndexEntry> = if sync_mode == "mirror"
        {
            BTreeMap::new()
        } else {
            remote_media_index.clone()
        };

        if cfg.scope.any_media() {
            let local_manifest = scan_media_manifest_scoped(
                data_dir,
                images_dir,
                &cfg.device_name,
                cfg.scope.avatars,
                cfg.scope.gallery_images,
            );
            for (rel, entry) in &local_manifest.media {
                let bid = blind_media_id(&vault_key, &entry.sha256);
                if !remote_active_ids.contains(&bid) {
                    let Ok(src) = resolve_existing_media_path(data_dir, images_dir, rel) else {
                        continue;
                    };
                    let Ok(plain) = std::fs::read(&src) else {
                        continue;
                    };
                    // 预留 36B 密文容器头开销，超过单文件上限则跳过，不阻断核心文本快照
                    if (plain.len() as u64).saturating_add(64) > max_media_bytes {
                        skipped_oversize_media += 1;
                        continue;
                    }
                    let aad = format!("mori-cloud-media-v1:{bid}");
                    let cipher = encrypt_blob(&vault_key, aad.as_bytes(), &plain)?;
                    let resp = client
                        .put(format!("{base}/v1/vault/media/{bid}"))
                        .bearer_auth(&token)
                        .header("Content-Type", "application/octet-stream")
                        .body(cipher)
                        .send()
                        .await
                        .map_err(|e| format!("上传加密媒体失败: {e}"))?;
                    if !resp.status().is_success() {
                        return Err(extract_server_error(resp, "上传加密媒体失败").await);
                    }
                    remote_active_ids.insert(bid.clone());
                    report.media_uploaded += 1;
                }
                next_media_index.insert(
                    rel.clone(),
                    CloudMediaIndexEntry {
                        sha256: entry.sha256.clone(),
                        blind_id: bid,
                        size: entry.size,
                    },
                );
            }
        }

        // 提交加密快照（若遇 409 并发冲突则自动拉取合并并重试 1 次）
        for attempt in 0..2 {
            let bundle = export_sync_bundle_scoped(db, data_dir, &cfg.device_name, &cfg.scope)?;
            let envelope = CloudSnapshotEnvelope {
                schema_version: 1,
                bundle,
                media_index: next_media_index.clone(),
            };
            let cipher_snap = encode_encrypted_envelope(&vault_key, &envelope)?;
            let resp = client
                .put(format!("{base}/v1/vault/snapshot"))
                .bearer_auth(&token)
                .header("Content-Type", "application/octet-stream")
                .header("If-Match", current_rev.to_string())
                .body(cipher_snap)
                .send()
                .await
                .map_err(|e| format!("推送加密快照失败: {e}"))?;

            if resp.status() == StatusCode::CONFLICT && attempt == 0 && sync_mode != "mirror" {
                if let Some((latest_env, latest_rev)) =
                    pull_cloud_snapshot(&client, &base, &token, &vault_key).await?
                {
                    let _ = apply_sync_bundle_scoped(db, data_dir, &latest_env.bundle, &cfg.scope)?;
                    current_rev = latest_rev;
                    for (k, v) in latest_env.media_index {
                        next_media_index.entry(k).or_insert(v);
                    }
                    continue;
                }
            }
            if !resp.status().is_success() {
                return Err(extract_server_error(resp, "推送加密快照失败").await);
            }
            let val: Value = resp
                .json()
                .await
                .map_err(|e| format!("解析推送响应失败: {e}"))?;
            current_rev = val["rev"].as_u64().unwrap_or(current_rev + 1);
            break;
        }

        // 镜像推送完成后触发服务端孤立媒体 GC，立刻释放云端配额
        if sync_mode == "mirror" {
            let keep_ids: Vec<String> = next_media_index
                .values()
                .map(|e| e.blind_id.clone())
                .collect();
            if let Ok(resp) = client
                .post(format!("{base}/v1/vault/media/gc"))
                .bearer_auth(&token)
                .json(&json!({ "keep_ids": keep_ids }))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(v) = resp.json::<Value>().await {
                        report.media_deleted += v["deleted_count"].as_u64().unwrap_or(0) as usize;
                    }
                }
            }
        }
    }

    if let Ok(fresh_meta) = get_cloud_meta(cfg).await {
        meta = fresh_meta;
    }

    let oversize_note = if skipped_oversize_media > 0 {
        format!("（另有 {skipped_oversize_media} 个超大媒体超过单文件上限已跳过）")
    } else {
        String::new()
    };

    report.summary = if sync_mode == "mirror" {
        format!(
            "加密云镜像（{} · r{}）完成：对齐 {} 角色 / {} 会话 / {} 配置，清理 {} 角色 / {} 会话 / {} 媒体，媒体上传 {} / 下载 {}{}",
            dir_mode,
            current_rev,
            report.characters_merged,
            report.sessions_merged,
            report.configs_updated,
            report.characters_deleted,
            report.sessions_deleted,
            report.media_deleted,
            report.media_uploaded,
            report.media_downloaded,
            oversize_note
        )
    } else {
        format!(
            "加密云同步（{} · r{}）完成：合并 {} 角色 / {} 会话 / {} 消息 / {} 记忆 / {} 配置，媒体上传 {} / 下载 {}{}",
            dir_mode,
            current_rev,
            report.characters_merged,
            report.sessions_merged,
            report.messages_merged,
            report.memory_merged,
            report.configs_updated,
            report.media_uploaded,
            report.media_downloaded,
            oversize_note
        )
    };

    Ok((report, current_rev, meta))
}
