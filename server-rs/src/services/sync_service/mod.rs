//! 多端增量同步引擎（Phase 2.2：局域网直连 + 标准 WebDAV，兼容飞牛 fnOS / 坚果云 / Alist）。
//!
//! 设计原则：
//! 1. **绝不泄露或覆盖本机密钥**：仅同步安全便携配置（`user_persona.json` / `prompt_floors.json` /
//!    `regex_scripts.json` / `route_guard.json`），严格排除 `settings.json` /
//!    `image_gen.json` / `sync.json` 等含本机 DPAPI/Keystore 加密密钥的文件；
//! 2. **跨平台路径归一化**：角色头像 `avatar_path` 与附件均按相对文件名存储并在导入端重绑至本地 `DATA_DIR`，
//!    Windows 路径与 Android 路径 100% 互通；
//! 3. **非破坏性增量合并 + 拉取前自动快照**：拉取合并前自动把本地数据库备份至
//!    `DATA_DIR/backups/pre-sync-latest.db`；新会话双向保留，同 ID 会话仅当远端更新更全时才覆盖；
//! 4. **媒体按 SHA-256 增量传输**：`avatars/` 与 `images/` 仅传对端缺失或哈希不同的文件。
mod apply;
mod bundle;
pub mod catalog;
pub use portable::sampling;
pub mod cloud;
pub mod e2ee;
mod export;
pub mod lan_net;
pub mod media;
mod portable;
mod push;
mod reconcile;
mod safeguards;
#[cfg(test)]
mod tests;
pub mod webdav;

pub use apply::{
    apply_sync_bundle, apply_sync_bundle_mirror, apply_sync_bundle_mirror_scoped,
    apply_sync_bundle_scoped, prune_orphan_media, prune_orphan_media_scoped,
};
pub use bundle::{
    decode_bundle_bytes, encode_bundle_gz, MediaEntry, SyncBundle, SyncCharacter, SyncGlobalUsage,
    SyncManifest, SyncMemoryEntry, SyncMessage, SyncQuickReply, SyncReport, SyncSession,
    SyncSessionCompaction, SyncSessionUsage, SyncUserScript, SyncWorldBook,
};
pub use export::{export_sync_bundle, export_sync_bundle_scoped};
pub use lan_net::{
    detect_lan_ipv4, detect_lan_ipv4_candidates, discover_lan_peers, normalize_http_url,
    spawn_lan_discovery_responder, DiscoveredLanPeer,
};
pub use media::{
    merge_message_extra_json, resolve_existing_media_path, resolve_media_path, scan_media_manifest,
    scan_media_manifest_scoped,
};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;

use crate::services::secret_store;
use crate::utils::fs_atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 自定义同步内容范围（6 项勾选，默认轻量优先：生图画廊默认关闭以节省云端空间）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncScope {
    #[serde(default = "default_true")]
    pub characters_worldbooks: bool,
    #[serde(default = "default_true")]
    pub chats_and_usage: bool,
    #[serde(default = "default_true")]
    pub memory: bool,
    #[serde(default = "default_true")]
    pub configs: bool,
    #[serde(default = "default_true")]
    pub avatars: bool,
    #[serde(default)]
    pub gallery_images: bool,
}

impl Default for SyncScope {
    fn default() -> Self {
        Self {
            characters_worldbooks: true,
            chats_and_usage: true,
            memory: true,
            configs: true,
            avatars: true,
            gallery_images: false,
        }
    }
}

impl SyncScope {
    pub fn intersection(&self, other: &Self) -> Self {
        Self {
            characters_worldbooks: self.characters_worldbooks && other.characters_worldbooks,
            chats_and_usage: self.chats_and_usage && other.chats_and_usage,
            memory: self.memory && other.memory,
            configs: self.configs && other.configs,
            avatars: self.avatars && other.avatars,
            gallery_images: self.gallery_images && other.gallery_images,
        }
    }
    pub fn full() -> Self {
        Self {
            characters_worldbooks: true,
            chats_and_usage: true,
            memory: true,
            configs: true,
            avatars: true,
            gallery_images: true,
        }
    }

    pub fn any_media(&self) -> bool {
        self.avatars || self.gallery_images
    }
}

/// 持久化配置（落盘至 DATA_DIR/sync.json，所有密码/令牌/密钥均走本机 secret_store 加密）。
/// 配置修订只在运行实例内有效。换库或重启后，旧页面必须重新确认。
pub const SYNC_CONFIG_CHANGED: &str = "同步设置已变化，请重新读取设置并核对同步范围。";
fn fresh_revision() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// 遵循自建优先原则：`cloud_url` 默认留空，未主动配置前绝不发起任何外部联网请求。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    #[serde(skip, default = "fresh_revision")]
    pub revision: String,
    #[serde(default)]
    pub webdav_url: String,
    #[serde(default)]
    pub webdav_username: String,
    #[serde(default)]
    pub webdav_password_enc: String,
    #[serde(default)]
    pub webdav_e2ee_enabled: bool,
    #[serde(default)]
    pub webdav_e2ee_passphrase_enc: String,
    #[serde(default = "default_true")]
    pub sync_media: bool,
    #[serde(default = "default_device_name")]
    pub device_name: String,
    #[serde(default)]
    pub cloud_url: String,
    #[serde(default)]
    pub cloud_user_id: String,
    #[serde(default)]
    pub cloud_username: String,
    #[serde(default)]
    pub cloud_token_enc: String,
    #[serde(default)]
    pub cloud_vault_key_enc: String,
    #[serde(default)]
    pub cloud_last_rev: u64,
    #[serde(default)]
    pub auto_sync_enabled: bool,
    #[serde(default)]
    pub scope: SyncScope,
    #[serde(default)]
    pub last_sync_at: Option<String>,
    #[serde(default)]
    pub last_sync_summary: String,
}

fn default_true() -> bool {
    true
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "android") {
                "MoriTavern-Android".to_string()
            } else {
                "MoriTavern-Desktop".to_string()
            }
        })
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            revision: fresh_revision(),
            webdav_url: String::new(),
            webdav_username: String::new(),
            webdav_password_enc: String::new(),
            webdav_e2ee_enabled: false,
            webdav_e2ee_passphrase_enc: String::new(),
            sync_media: true,
            device_name: default_device_name(),
            cloud_url: String::new(),
            cloud_user_id: String::new(),
            cloud_username: String::new(),
            cloud_token_enc: String::new(),
            cloud_vault_key_enc: String::new(),
            cloud_last_rev: 0,
            auto_sync_enabled: false,
            scope: SyncScope::default(),
            last_sync_at: None,
            last_sync_summary: String::new(),
        }
    }
}

/// 暴露给前端的安全视图（不回传明文或密文密码/令牌/密钥，仅标明状态）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfigView {
    #[serde(default)]
    pub revision: String,
    pub webdav_url: String,
    pub webdav_username: String,
    pub has_password: bool,
    pub webdav_e2ee_enabled: bool,
    pub has_webdav_e2ee_passphrase: bool,
    pub sync_media: bool,
    pub device_name: String,
    pub cloud_url: String,
    pub cloud_username: String,
    pub cloud_logged_in: bool,
    pub cloud_last_rev: u64,
    pub auto_sync_enabled: bool,
    pub scope: SyncScope,
    pub last_sync_at: Option<String>,
    pub last_sync_summary: String,
}

impl SyncConfig {
    pub fn is_cloud_logged_in(&self) -> bool {
        !self.cloud_url.trim().is_empty()
            && !self.cloud_token_enc.trim().is_empty()
            && !self.cloud_vault_key_enc.trim().is_empty()
    }

    pub fn to_view(&self) -> SyncConfigView {
        SyncConfigView {
            revision: self.revision.clone(),
            webdav_url: self.webdav_url.clone(),
            webdav_username: self.webdav_username.clone(),
            has_password: !self.webdav_password_enc.trim().is_empty(),
            webdav_e2ee_enabled: self.webdav_e2ee_enabled,
            has_webdav_e2ee_passphrase: !self.webdav_e2ee_passphrase_enc.trim().is_empty(),
            sync_media: self.sync_media,
            device_name: self.device_name.clone(),
            cloud_url: self.cloud_url.clone(),
            cloud_username: self.cloud_username.clone(),
            cloud_logged_in: self.is_cloud_logged_in(),
            cloud_last_rev: self.cloud_last_rev,
            auto_sync_enabled: self.auto_sync_enabled,
            scope: self.scope.clone(),
            last_sync_at: self.last_sync_at.clone(),
            last_sync_summary: self.last_sync_summary.clone(),
        }
    }

    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("sync.json");
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Self>(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(&data_dir.join("sync.json"), text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn decrypt_password(&self) -> Result<String, String> {
        let raw = self.webdav_password_enc.trim();
        if raw.is_empty() {
            return Ok(String::new());
        }
        Ok(secret_store::unprotect(raw))
    }

    pub fn decrypt_webdav_e2ee_passphrase(&self) -> Result<String, String> {
        let raw = self.webdav_e2ee_passphrase_enc.trim();
        if raw.is_empty() {
            return Ok(String::new());
        }
        Ok(secret_store::unprotect(raw))
    }

    pub fn decrypt_cloud_token(&self) -> Result<String, String> {
        let raw = self.cloud_token_enc.trim();
        if raw.is_empty() {
            return Err("尚未登录云同步账号".into());
        }
        Ok(secret_store::unprotect(raw))
    }

    pub fn decrypt_cloud_vault_key(&self) -> Result<[u8; 32], String> {
        let raw = self.cloud_vault_key_enc.trim();
        if raw.is_empty() {
            return Err("本地缺少端到端加密主密钥，请重新登录云同步账号".into());
        }
        let b64 = secret_store::unprotect(raw);
        let decoded = B64
            .decode(b64.trim())
            .map_err(|_| "本地加密主密钥解码失败，请重新登录".to_string())?;
        if decoded.len() != 32 {
            return Err("本地加密主密钥长度异常，请重新登录".into());
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&decoded);
        Ok(key)
    }
}

/// 前端更新配置载荷（password/passphrase 为 None 或空串时保留既有已加密值）。
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSyncConfigInput {
    #[serde(default)]
    pub expected_revision: Option<String>,
    #[serde(default)]
    pub webdav_url: Option<String>,
    #[serde(default)]
    pub webdav_username: Option<String>,
    #[serde(default)]
    pub webdav_password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    #[serde(default)]
    pub webdav_e2ee_enabled: Option<bool>,
    #[serde(default)]
    pub webdav_e2ee_passphrase: Option<String>,
    #[serde(default)]
    pub clear_webdav_e2ee_passphrase: bool,
    #[serde(default)]
    pub sync_media: Option<bool>,
    #[serde(default)]
    pub device_name: Option<String>,
    #[serde(default)]
    pub cloud_url: Option<String>,
    #[serde(default)]
    pub auto_sync_enabled: Option<bool>,
    #[serde(default)]
    pub scope: Option<SyncScope>,
}

/// 局域网同步主机状态（由 api/sync.rs 驱动，L1 仅持元数据与关闭通道）。
pub struct LanHostHandle {
    pub host_id: String,
    pub lan_url: String,
    pub lan_urls: Vec<String>,
    pub pair_code: String,
    pub expires_at: String,
    pub shutdown: Option<tokio::sync::watch::Sender<bool>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanHostStatus {
    #[serde(default)]
    pub receive_revision: u64,
    #[serde(default)]
    pub receiving: bool,
    pub active: bool,
    pub lan_url: String,
    #[serde(default)]
    pub lan_urls: Vec<String>,
    pub pair_code: String,
    pub expires_at: String,
}

// 等待已经获准的收件结束，即使此时用户已关闭主机。状态仅驻留本机进程。
pub struct LanReceive(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Drop for LanReceive {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::Release);
    }
}

pub struct SyncService {
    receive_revision: u64,
    receiving: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    data_dir: PathBuf,
    config: SyncConfig,
    lan_host: Option<LanHostHandle>,
}

impl SyncService {
    pub fn new(data_dir: PathBuf) -> Self {
        let config = SyncConfig::load(&data_dir);
        Self {
            data_dir,
            config,
            lan_host: None,
            receive_revision: 0,
            receiving: Default::default(),
        }
    }

    pub fn config(&self) -> &SyncConfig {
        &self.config
    }

    pub fn update_config(
        &mut self,
        input: UpdateSyncConfigInput,
    ) -> Result<SyncConfigView, String> {
        if input
            .expected_revision
            .as_deref()
            .is_some_and(|r| r != self.config.revision)
        {
            return Err(SYNC_CONFIG_CHANGED.into());
        }
        let mut next = self.config.clone();
        if let Some(raw_dav) = input.webdav_url {
            let trimmed_dav = raw_dav.trim();
            next.webdav_url = if trimmed_dav.is_empty() {
                String::new()
            } else {
                normalize_http_url(trimmed_dav)?
            };
        }
        if let Some(user) = input.webdav_username {
            next.webdav_username = user.trim().to_string();
        }
        if let Some(sm) = input.sync_media {
            next.sync_media = sm;
        }
        if let Some(raw_name) = input.device_name {
            let dname = raw_name.trim();
            if !dname.is_empty() {
                next.device_name = dname.chars().take(48).collect();
            }
        }
        if input.clear_password {
            next.webdav_password_enc.clear();
        } else if let Some(pw) = input.webdav_password {
            if !pw.is_empty() {
                next.webdav_password_enc = secret_store::protect(&pw)?;
            }
        }
        if let Some(e2ee_on) = input.webdav_e2ee_enabled {
            next.webdav_e2ee_enabled = e2ee_on;
        }
        if input.clear_webdav_e2ee_passphrase {
            next.webdav_e2ee_passphrase_enc.clear();
        } else if let Some(pass) = input.webdav_e2ee_passphrase {
            if !pass.is_empty() {
                next.webdav_e2ee_passphrase_enc = secret_store::protect(&pass)?;
            }
        }
        if let Some(raw_cloud) = input.cloud_url {
            let trimmed = raw_cloud.trim();
            next.cloud_url = if trimmed.is_empty() {
                String::new()
            } else {
                normalize_http_url(trimmed)?
            };
        }
        if let Some(auto_on) = input.auto_sync_enabled {
            next.auto_sync_enabled = auto_on;
        }
        if let Some(scope) = input.scope {
            next.scope = scope;
        }
        next.save(&self.data_dir)?;
        next.revision = fresh_revision();
        self.config = next;
        Ok(self.config.to_view())
    }

    pub fn save_cloud_session(
        &mut self,
        cloud_url: String,
        user_id: String,
        username: String,
        access_token: &str,
        vault_key: &[u8; 32],
        rev: u64,
    ) -> Result<SyncConfigView, String> {
        let mut next = self.config.clone();
        next.cloud_url = normalize_http_url(cloud_url.trim())?;
        next.cloud_user_id = user_id;
        next.cloud_username = username;
        next.cloud_token_enc = secret_store::protect(access_token)?;
        next.cloud_vault_key_enc = secret_store::protect(&B64.encode(vault_key))?;
        next.cloud_last_rev = rev;
        next.save(&self.data_dir)?;
        next.revision = fresh_revision();
        self.config = next;
        Ok(self.config.to_view())
    }

    pub fn update_cloud_rev(&mut self, rev: u64) {
        self.config.cloud_last_rev = rev;
        let _ = self.config.save(&self.data_dir);
    }

    pub fn clear_cloud_session(&mut self) -> Result<SyncConfigView, String> {
        let mut next = self.config.clone();
        next.cloud_user_id.clear();
        next.cloud_username.clear();
        next.cloud_token_enc.clear();
        next.cloud_vault_key_enc.clear();
        next.cloud_last_rev = 0;
        next.save(&self.data_dir)?;
        next.revision = fresh_revision();
        self.config = next;
        Ok(self.config.to_view())
    }

    pub fn record_sync_result(&mut self, summary: String) {
        self.config.last_sync_at = Some(chrono::Utc::now().to_rfc3339());
        self.config.last_sync_summary = summary;
        let _ = self.config.save(&self.data_dir);
    }

    pub fn begin_lan_receive(&self) -> LanReceive {
        self.receiving
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        LanReceive(self.receiving.clone())
    }

    pub fn note_lan_receive(&mut self) {
        self.receive_revision = self.receive_revision.wrapping_add(1);
    }

    pub fn set_lan_host(&mut self, handle: LanHostHandle) -> LanHostStatus {
        self.stop_lan_host();
        let status = LanHostStatus {
            receive_revision: self.receive_revision,
            receiving: self.receiving.load(std::sync::atomic::Ordering::Acquire) > 0,
            active: true,
            lan_url: handle.lan_url.clone(),
            lan_urls: handle.lan_urls.clone(),
            pair_code: handle.pair_code.clone(),
            expires_at: handle.expires_at.clone(),
        };
        self.lan_host = Some(handle);
        status
    }

    pub fn stop_lan_host(&mut self) {
        if let Some(mut h) = self.lan_host.take() {
            if let Some(tx) = h.shutdown.take() {
                let _ = tx.send(true);
            }
        }
    }

    pub fn active_lan_host_id(&self) -> Option<String> {
        self.lan_host.as_ref().map(|h| h.host_id.clone())
    }

    pub fn lan_status(&mut self) -> LanHostStatus {
        if let Some(h) = &self.lan_host {
            if let Ok(exp) = chrono::DateTime::parse_from_rfc3339(&h.expires_at) {
                if exp <= chrono::Utc::now() {
                    self.stop_lan_host();
                }
            }
        }
        match &self.lan_host {
            Some(h) => LanHostStatus {
                receive_revision: self.receive_revision,
                receiving: self.receiving.load(std::sync::atomic::Ordering::Acquire) > 0,
                active: true,
                lan_url: h.lan_url.clone(),
                lan_urls: h.lan_urls.clone(),
                pair_code: h.pair_code.clone(),
                expires_at: h.expires_at.clone(),
            },
            None => LanHostStatus {
                receive_revision: self.receive_revision,
                receiving: self.receiving.load(std::sync::atomic::Ordering::Acquire) > 0,
                active: false,
                lan_url: String::new(),
                lan_urls: Vec::new(),
                pair_code: String::new(),
                expires_at: String::new(),
            },
        }
    }
}
