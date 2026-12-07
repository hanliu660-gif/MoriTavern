//! 多端增量同步引擎（Phase 2.2：局域网直连 + 标准 WebDAV，兼容飞牛 fnOS / 坚果云 / Alist）。
//!
//! 设计原则：
//! 1. **绝不泄露或覆盖本机密钥**：仅同步安全便携配置（`user_persona.json` / `prompt_floors.json` /
//!    `regex_scripts.json` / `route_guard.json` / `agent_flows.json`），严格排除 `settings.json` /
//!    `image_gen.json` / `sync.json` 等含本机 DPAPI/Keystore 加密密钥的文件；
//! 2. **跨平台路径归一化**：角色头像 `avatar_path` 与附件均按相对文件名存储并在导入端重绑至本地 `DATA_DIR`，
//!    Windows 路径与 Android 路径 100% 互通；
//! 3. **非破坏性增量合并 + 拉取前自动快照**：拉取合并前自动把本地数据库备份至
//!    `DATA_DIR/backups/pre-sync-latest.db`；新会话双向保留，同 ID 会话仅当远端更新更全时才覆盖；
//! 4. **媒体按 SHA-256 增量传输**：`avatars/` 与 `images/` 仅传对端缺失或哈希不同的文件。
pub mod cloud;
pub mod e2ee;
pub mod lan_net;
pub mod media;
pub mod webdav;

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

use crate::models::db::Db;
use crate::services::secret_store;
use crate::utils::fs_atomic::write_atomic;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// 允许跨端同步的安全非敏感 JSON 配置文件白名单（绝不含 API Key 密文）。
pub const SYNCABLE_CONFIG_FILES: &[&str] = &[
    "user_persona.json",
    "prompt_floors.json",
    "regex_scripts.json",
    "route_guard.json",
    "agent_flows.json",
    "author_notes.json",
    "memory_tables.json",
    "branch_meta.json",
    "compaction_prefs.json",
    "group_chats.json",
    "phone_sim_config.json",
];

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
/// 遵循自建优先原则：`cloud_url` 默认留空，未主动配置前绝不发起任何外部联网请求。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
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
    pub active: bool,
    pub lan_url: String,
    #[serde(default)]
    pub lan_urls: Vec<String>,
    pub pair_code: String,
    pub expires_at: String,
}

pub struct SyncService {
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
        }
    }

    pub fn config(&self) -> &SyncConfig {
        &self.config
    }

    pub fn update_config(&mut self, input: UpdateSyncConfigInput) -> Result<SyncConfigView, String> {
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
        self.config = next;
        Ok(self.config.to_view())
    }

    pub fn record_sync_result(&mut self, summary: String) {
        self.config.last_sync_at = Some(chrono::Utc::now().to_rfc3339());
        self.config.last_sync_summary = summary;
        let _ = self.config.save(&self.data_dir);
    }

    pub fn set_lan_host(&mut self, handle: LanHostHandle) -> LanHostStatus {
        self.stop_lan_host();
        let status = LanHostStatus {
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
                active: true,
                lan_url: h.lan_url.clone(),
                lan_urls: h.lan_urls.clone(),
                pair_code: h.pair_code.clone(),
                expires_at: h.expires_at.clone(),
            },
            None => LanHostStatus {
                active: false,
                lan_url: String::new(),
                lan_urls: Vec::new(),
                pair_code: String::new(),
                expires_at: String::new(),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaEntry {
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncManifest {
    pub schema_version: u32,
    pub device_name: String,
    pub generated_at: String,
    #[serde(default)]
    pub media: BTreeMap<String, MediaEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncCharacter {
    pub id: String,
    pub name: String,
    pub chara_name: String,
    pub description: String,
    pub avatar_name: Option<String>,
    pub data_raw: String,
    pub created_at: String,
    pub derived_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncMessage {
    pub role: String,
    pub content: String,
    pub extra: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSession {
    pub id: String,
    pub character_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub messages: Vec<SyncMessage>,
    #[serde(default)]
    pub session_vars: BTreeMap<String, String>,
    #[serde(default)]
    pub assistant_vars: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncWorldBook {
    pub id: String,
    pub name: String,
    pub character_id: Option<String>,
    pub enabled: i64,
    pub source: String,
    pub entry_count: i64,
    pub data_raw: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncQuickReply {
    pub name: String,
    pub label: String,
    pub content: String,
    pub enabled: i64,
    pub position: i64,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncUserScript {
    pub id: String,
    pub scope: String,
    pub owner_id: String,
    pub data_json: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncGlobalUsage {
    pub total_prompt: i64,
    pub total_completion: i64,
    pub total_tokens: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSessionUsage {
    pub session_id: String,
    pub total_prompt: i64,
    pub total_completion: i64,
    pub total_tokens: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncMemoryEntry {
    pub character_id: String,
    pub source_session_id: Option<String>,
    pub kind: String,
    pub content: String,
    pub usage_count: i64,
    pub last_usage: Option<String>,
    pub selected: i64,
    pub created_at: String,
    pub updated_at: String,
    pub pinned: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSessionCompaction {
    pub session_id: String,
    pub upto_message_index: i64,
    pub summary: String,
    pub model: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBundle {
    pub schema_version: u32,
    pub exported_at: String,
    pub device_name: String,
    #[serde(default)]
    pub included_scope: Option<SyncScope>,
    #[serde(default)]
    pub characters: Vec<SyncCharacter>,
    #[serde(default)]
    pub sessions: Vec<SyncSession>,
    #[serde(default)]
    pub world_books: Vec<SyncWorldBook>,
    #[serde(default)]
    pub quick_replies: Vec<SyncQuickReply>,
    #[serde(default)]
    pub user_scripts: Vec<SyncUserScript>,
    #[serde(default)]
    pub config_files: BTreeMap<String, String>,
    #[serde(default)]
    pub global_usage: Option<SyncGlobalUsage>,
    #[serde(default)]
    pub session_usage: Vec<SyncSessionUsage>,
    #[serde(default)]
    pub memory_entries: Vec<SyncMemoryEntry>,
    #[serde(default)]
    pub session_compactions: Vec<SyncSessionCompaction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncReport {
    pub direction: String,
    #[serde(default)]
    pub mode: String,
    pub characters_merged: usize,
    pub sessions_merged: usize,
    pub messages_merged: usize,
    pub world_books_merged: usize,
    #[serde(default)]
    pub memory_merged: usize,
    #[serde(default)]
    pub usage_synced: bool,
    pub configs_updated: usize,
    pub media_uploaded: usize,
    pub media_downloaded: usize,
    #[serde(default)]
    pub characters_deleted: usize,
    #[serde(default)]
    pub sessions_deleted: usize,
    #[serde(default)]
    pub world_books_deleted: usize,
    #[serde(default)]
    pub media_deleted: usize,
    pub backup_created: bool,
    #[serde(default)]
    pub backup_path: Option<String>,
    pub summary: String,
}

// 媒体路径解析与清单扫描位于 media.rs（兼容根模式 outputs/images 与旧模式 data/images）

/// 从本地 SQLite 与便携配置文件导出完整同步快照包（兼容既有全量调用）。
pub fn export_sync_bundle(db: &Db, data_dir: &Path, device_name: &str) -> Result<SyncBundle, String> {
    export_sync_bundle_scoped(db, data_dir, device_name, &SyncScope::full())
}

/// 按 `SyncScope` 自定义范围导出同步快照包（支持累计 Token、长期记忆、会话压缩与便携配置）。
pub fn export_sync_bundle_scoped(
    db: &Db,
    data_dir: &Path,
    device_name: &str,
    scope: &SyncScope,
) -> Result<SyncBundle, String> {
    let conn = db.read().map_err(|e| format!("读取数据库失败: {e}"))?;

    let mut characters = Vec::new();
    if scope.characters_worldbooks {
        let mut stmt = conn
            .prepare(
                "SELECT id, name, chara_name, description, avatar_path, data_raw, created_at, derived_json FROM characters",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let raw_avatar: Option<String> = r.get(4)?;
                let avatar_name = raw_avatar.and_then(|p| {
                    p.rsplit(['/', '\\'])
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                });
                Ok(SyncCharacter {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    chara_name: r.get(2)?,
                    description: r.get(3)?,
                    avatar_name,
                    data_raw: r.get(5)?,
                    created_at: r.get(6)?,
                    derived_json: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            characters.push(row);
        }
    }

    let mut sessions = Vec::new();
    let mut global_usage = None;
    let mut session_usage = Vec::new();
    if scope.chats_and_usage {
        let mut s_stmt = conn
            .prepare("SELECT id, character_id, title, created_at, updated_at FROM sessions")
            .map_err(|e| e.to_string())?;
        let s_rows: Vec<(String, String, String, String, String)> = s_stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();

        let mut m_stmt = conn
            .prepare("SELECT role, content, extra, created_at FROM messages WHERE session_id = ?1 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let mut v_stmt = conn
            .prepare("SELECT key, value FROM session_vars WHERE session_id = ?1")
            .map_err(|e| e.to_string())?;
        let mut av_stmt = conn
            .prepare("SELECT data_raw FROM session_assistant_vars WHERE session_id = ?1")
            .map_err(|e| e.to_string())?;

        for (id, character_id, title, created_at, updated_at) in s_rows {
            let messages: Vec<SyncMessage> = m_stmt
                .query_map(params![&id], |r| {
                    Ok(SyncMessage {
                        role: r.get(0)?,
                        content: r.get(1)?,
                        extra: r.get(2)?,
                        created_at: r.get(3)?,
                    })
                })
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            let mut session_vars = BTreeMap::new();
            if let Ok(vr) = v_stmt.query_map(params![&id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (k, v) in vr.flatten() {
                    session_vars.insert(k, v);
                }
            }
            let assistant_vars: Option<String> = av_stmt
                .query_row(params![&id], |r| r.get(0))
                .ok();
            sessions.push(SyncSession {
                id,
                character_id,
                title,
                created_at,
                updated_at,
                messages,
                session_vars,
                assistant_vars,
            });
        }

        global_usage = conn
            .query_row(
                "SELECT total_prompt, total_completion, total_tokens, updated_at FROM global_usage WHERE id = 1",
                [],
                |r| {
                    Ok(SyncGlobalUsage {
                        total_prompt: r.get(0)?,
                        total_completion: r.get(1)?,
                        total_tokens: r.get(2)?,
                        updated_at: r.get(3)?,
                    })
                },
            )
            .ok();

        if let Ok(mut u_stmt) = conn.prepare(
            "SELECT session_id, total_prompt, total_completion, total_tokens, updated_at FROM session_usage",
        ) {
            if let Ok(rows) = u_stmt.query_map([], |r| {
                Ok(SyncSessionUsage {
                    session_id: r.get(0)?,
                    total_prompt: r.get(1)?,
                    total_completion: r.get(2)?,
                    total_tokens: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            }) {
                for row in rows.flatten() {
                    session_usage.push(row);
                }
            }
        }
    }

    let mut world_books = Vec::new();
    if scope.characters_worldbooks {
        let mut stmt = conn
            .prepare("SELECT id, name, character_id, enabled, source, entry_count, data_raw, created_at FROM world_books")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncWorldBook {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    character_id: r.get(2)?,
                    enabled: r.get(3)?,
                    source: r.get(4)?,
                    entry_count: r.get(5)?,
                    data_raw: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            world_books.push(row);
        }
    }

    let mut quick_replies = Vec::new();
    let mut user_scripts = Vec::new();
    let mut config_files = BTreeMap::new();
    if scope.configs {
        let mut stmt = conn
            .prepare("SELECT name, label, content, enabled, position, sort_order, created_at, updated_at FROM quick_replies")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncQuickReply {
                    name: r.get(0)?,
                    label: r.get(1)?,
                    content: r.get(2)?,
                    enabled: r.get(3)?,
                    position: r.get(4)?,
                    sort_order: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            quick_replies.push(row);
        }

        let mut sc_stmt = conn
            .prepare("SELECT id, scope, owner_id, data_json, updated_at FROM user_scripts")
            .map_err(|e| e.to_string())?;
        let sc_rows = sc_stmt
            .query_map([], |r| {
                Ok(SyncUserScript {
                    id: r.get(0)?,
                    scope: r.get(1)?,
                    owner_id: r.get(2)?,
                    data_json: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in sc_rows.flatten() {
            user_scripts.push(row);
        }

        for file in SYNCABLE_CONFIG_FILES {
            let p = data_dir.join(file);
            if let Ok(content) = std::fs::read_to_string(&p) {
                if !content.trim().is_empty() {
                    config_files.insert((*file).to_string(), content);
                }
            }
        }
    }

    let mut memory_entries = Vec::new();
    let mut session_compactions = Vec::new();
    if scope.memory {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT character_id, source_session_id, kind, content, usage_count, last_usage, selected, created_at, updated_at, pinned FROM memory_entries ORDER BY id ASC",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok(SyncMemoryEntry {
                    character_id: r.get(0)?,
                    source_session_id: r.get(1)?,
                    kind: r.get(2)?,
                    content: r.get(3)?,
                    usage_count: r.get(4)?,
                    last_usage: r.get(5)?,
                    selected: r.get(6)?,
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                    pinned: r.get(9)?,
                })
            }) {
                for row in rows.flatten() {
                    memory_entries.push(row);
                }
            }
        }
        if let Ok(mut stmt) = conn.prepare(
            "SELECT sc.session_id,
                    (SELECT COUNT(*) FROM messages m WHERE m.session_id = sc.session_id AND m.id <= sc.upto_message_id),
                    sc.summary, sc.model, sc.created_at
             FROM session_compactions sc",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok(SyncSessionCompaction {
                    session_id: r.get(0)?,
                    upto_message_index: r.get(1)?,
                    summary: r.get(2)?,
                    model: r.get(3)?,
                    created_at: r.get(4)?,
                })
            }) {
                for row in rows.flatten() {
                    session_compactions.push(row);
                }
            }
        }
    }

    Ok(SyncBundle {
        schema_version: 2,
        exported_at: chrono::Utc::now().to_rfc3339(),
        device_name: device_name.to_string(),
        included_scope: Some(scope.clone()),
        characters,
        sessions,
        world_books,
        quick_replies,
        user_scripts,
        config_files,
        global_usage,
        session_usage,
        memory_entries,
        session_compactions,
    })
}

/// 在拉取合并前打一份滚动本地备份，确保任何异常都可一键恢复。
fn create_pre_sync_backup(data_dir: &Path) -> Option<String> {
    let src = data_dir.join("kedai.db");
    if !src.is_file() {
        return None;
    }
    let backup_dir = data_dir.join("backups");
    if std::fs::create_dir_all(&backup_dir).is_err() {
        return None;
    }
    let dst = backup_dir.join("pre-sync-latest.db");
    if std::fs::copy(&src, &dst).is_ok() {
        Some("backups/pre-sync-latest.db".to_string())
    } else {
        None
    }
}

/// 在镜像覆盖前打一份带时间戳的独立快照，防止多次镜像把上一次回滚点冲掉。
fn create_pre_mirror_backup(data_dir: &Path) -> Option<String> {
    let src = data_dir.join("kedai.db");
    if !src.is_file() {
        return None;
    }
    let backup_dir = data_dir.join("backups");
    if std::fs::create_dir_all(&backup_dir).is_err() {
        return None;
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let filename = format!("pre-mirror-{stamp}.db");
    let dst = backup_dir.join(&filename);
    let _ = std::fs::copy(&src, backup_dir.join("pre-sync-latest.db"));
    if std::fs::copy(&src, &dst).is_ok() {
        Some(format!("backups/{filename}"))
    } else {
        None
    }
}

/// 镜像模式下清理本地不在源端清单中的孤立头像与生图文件（按开关严格限制目录）。
pub fn prune_orphan_media_scoped(
    data_dir: &Path,
    images_dir: &Path,
    keep_rels: &std::collections::HashSet<String>,
    include_avatars: bool,
    include_gallery: bool,
) -> usize {
    let local_manifest =
        scan_media_manifest_scoped(data_dir, images_dir, "", include_avatars, include_gallery);
    let mut deleted = 0usize;
    for rel in local_manifest.media.keys() {
        if keep_rels.contains(rel) {
            continue;
        }
        if let Ok(path) = resolve_existing_media_path(data_dir, images_dir, rel) {
            if std::fs::remove_file(&path).is_ok() {
                deleted += 1;
            }
        }
    }
    deleted
}

/// 镜像模式下清理本地全部孤立媒体（兼容既有局域网调用）。
pub fn prune_orphan_media(
    data_dir: &Path,
    images_dir: &Path,
    keep_rels: &std::collections::HashSet<String>,
) -> usize {
    prune_orphan_media_scoped(data_dir, images_dir, keep_rels, true, true)
}

fn merge_usage_and_memory_tx(
    tx: &rusqlite::Transaction<'_>,
    bundle: &SyncBundle,
    apply_usage: bool,
    apply_memory: bool,
    report: &mut SyncReport,
) {
    if apply_usage {
        if let Some(gu) = &bundle.global_usage {
            let local_gu: Option<(i64, i64, i64, String)> = tx
                .query_row(
                    "SELECT total_prompt, total_completion, total_tokens, updated_at FROM global_usage WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .ok();
            let (lp, lc, lt, lu) = local_gu.unwrap_or((0, 0, 0, String::new()));
            let np = lp.max(gu.total_prompt);
            let nc = lc.max(gu.total_completion);
            let nt = lt.max(gu.total_tokens);
            let nu = if gu.updated_at > lu { &gu.updated_at } else { &lu };
            if np != lp || nc != lc || nt != lt {
                let _ = tx.execute(
                    "INSERT INTO global_usage (id, total_prompt, total_completion, total_tokens, updated_at)
                     VALUES (1, ?1, ?2, ?3, ?4)
                     ON CONFLICT(id) DO UPDATE SET
                       total_prompt = excluded.total_prompt,
                       total_completion = excluded.total_completion,
                       total_tokens = excluded.total_tokens,
                       updated_at = excluded.updated_at",
                    params![np, nc, nt, nu],
                );
                report.usage_synced = true;
            }
        }
        for su in &bundle.session_usage {
            let s_exists: bool = tx
                .query_row("SELECT 1 FROM sessions WHERE id = ?1", params![&su.session_id], |_| Ok(true))
                .unwrap_or(false);
            if !s_exists {
                continue;
            }
            let local: Option<(i64, i64, i64, String)> = tx
                .query_row(
                    "SELECT total_prompt, total_completion, total_tokens, updated_at FROM session_usage WHERE session_id = ?1",
                    params![&su.session_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .ok();
            let local_missing = local.is_none();
            let (lp, lc, lt, lu) = local.unwrap_or((0, 0, 0, String::new()));
            let np = lp.max(su.total_prompt);
            let nc = lc.max(su.total_completion);
            let nt = lt.max(su.total_tokens);
            let nu = if su.updated_at > lu { &su.updated_at } else { &lu };
            if local_missing || np != lp || nc != lc || nt != lt {
                let _ = tx.execute(
                    "INSERT INTO session_usage (session_id, total_prompt, total_completion, total_tokens, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(session_id) DO UPDATE SET
                       total_prompt = excluded.total_prompt,
                       total_completion = excluded.total_completion,
                       total_tokens = excluded.total_tokens,
                       updated_at = excluded.updated_at",
                    params![&su.session_id, np, nc, nt, nu],
                );
                report.usage_synced = true;
            }
        }
    }

    if apply_memory {
        for mem in &bundle.memory_entries {
            let exists: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, updated_at FROM memory_entries WHERE character_id = ?1 AND kind = ?2 AND content = ?3 LIMIT 1",
                    params![&mem.character_id, &mem.kind, &mem.content],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();
            match exists {
                None => {
                    if tx
                        .execute(
                            "INSERT INTO memory_entries (character_id, source_session_id, kind, content, usage_count, last_usage, selected, created_at, updated_at, pinned)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                            params![
                                &mem.character_id,
                                &mem.source_session_id,
                                &mem.kind,
                                &mem.content,
                                mem.usage_count,
                                &mem.last_usage,
                                mem.selected,
                                &mem.created_at,
                                &mem.updated_at,
                                mem.pinned
                            ],
                        )
                        .is_ok()
                    {
                        report.memory_merged += 1;
                    }
                }
                Some((mid, local_upd)) if mem.updated_at > local_upd => {
                    let _ = tx.execute(
                        "UPDATE memory_entries SET usage_count = MAX(usage_count, ?1), last_usage = COALESCE(?2, last_usage), selected = ?3, updated_at = ?4, pinned = ?5 WHERE id = ?6",
                        params![mem.usage_count, &mem.last_usage, mem.selected, &mem.updated_at, mem.pinned, mid],
                    );
                }
                _ => {}
            }
        }

        for comp in &bundle.session_compactions {
            if comp.upto_message_index <= 0 {
                continue;
            }
            let target_msg_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM messages WHERE session_id = ?1 ORDER BY id ASC LIMIT 1 OFFSET ?2",
                    params![&comp.session_id, (comp.upto_message_index - 1).max(0)],
                    |r| r.get(0),
                )
                .ok();
            if let Some(msg_id) = target_msg_id {
                let _ = tx.execute(
                    "INSERT INTO session_compactions (session_id, upto_message_id, summary, model, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(session_id, upto_message_id) DO UPDATE SET
                       summary = excluded.summary,
                       model = excluded.model,
                       created_at = excluded.created_at
                     WHERE excluded.created_at > session_compactions.created_at",
                    params![&comp.session_id, msg_id, &comp.summary, &comp.model, &comp.created_at],
                );
            }
        }
    }
}

/// 将远端同步包非破坏性合并进本地数据库与便携配置文件（全量范围，兼容既有调用）。
pub fn apply_sync_bundle(db: &Db, data_dir: &Path, bundle: &SyncBundle) -> Result<SyncReport, String> {
    apply_sync_bundle_scoped(db, data_dir, bundle, &SyncScope::full())
}

/// 按 `SyncScope` 过滤非破坏性合并远端同步包。
pub fn apply_sync_bundle_scoped(
    db: &Db,
    data_dir: &Path,
    bundle: &SyncBundle,
    scope: &SyncScope,
) -> Result<SyncReport, String> {
    let backup_path = create_pre_sync_backup(data_dir);
    let mut report = SyncReport {
        mode: "merge".to_string(),
        backup_created: backup_path.is_some(),
        backup_path,
        ..Default::default()
    };

    let mut conn = db.write();
    let tx = conn.transaction().map_err(|e| format!("开启事务失败: {e}"))?;

    // 1. 合并角色卡（按 id 增量插入，缺失则新增，保留本地既有；avatar_path 归一化到本机 avatars/）
    if scope.characters_worldbooks {
        for ch in &bundle.characters {
            let exists: bool = tx
                .query_row("SELECT 1 FROM characters WHERE id = ?1", params![&ch.id], |_| Ok(true))
                .unwrap_or(false);
            let local_avatar = ch
                .avatar_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|name| data_dir.join("avatars").join(name).to_string_lossy().to_string());
            if !exists {
                let local_file = data_dir
                    .join("characters")
                    .join(format!("{}.json", ch.id))
                    .to_string_lossy()
                    .to_string();
                tx.execute(
                    "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        &ch.id,
                        &ch.name,
                        &ch.chara_name,
                        &ch.description,
                        &local_file,
                        &local_avatar,
                        &ch.data_raw,
                        &ch.created_at,
                        &ch.derived_json
                    ],
                )
                .map_err(|e| format!("合并角色失败: {e}"))?;
                report.characters_merged += 1;
            }
        }
    }

    // 2. 合并会话与消息：新会话直接插入；同 ID 会话仅在远端更新时间更新（或同时间但消息数更多）时更新
    if scope.chats_and_usage {
        for s in &bundle.sessions {
            let char_exists: bool = tx
                .query_row(
                    "SELECT 1 FROM characters WHERE id = ?1",
                    params![&s.character_id],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            if !char_exists {
                continue;
            }
            let local_meta: Option<(String, i64)> = tx
                .query_row(
                    "SELECT s.updated_at, (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id) FROM sessions s WHERE s.id = ?1",
                    params![&s.id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();

            let should_apply = match local_meta {
                None => true,
                Some((local_updated, local_count)) => {
                    s.updated_at > local_updated
                        || (s.updated_at == local_updated && (s.messages.len() as i64) > local_count)
                }
            };

            let local_msgs: Vec<(i64, String, String, String)> = {
                let mut lstmt = tx
                    .prepare("SELECT id, role, content, extra FROM messages WHERE session_id = ?1 ORDER BY id ASC")
                    .map_err(|e| e.to_string())?;
                let rows = lstmt
                    .query_map(params![&s.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .map_err(|e| e.to_string())?;
                rows.flatten().collect()
            };

            if should_apply {
                tx.execute(
                    "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET title = excluded.title, updated_at = excluded.updated_at",
                    params![&s.id, &s.character_id, &s.title, &s.created_at, &s.updated_at],
                )
                .map_err(|e| format!("合并会话失败: {e}"))?;
                tx.execute("DELETE FROM messages WHERE session_id = ?1", params![&s.id])
                    .map_err(|e| e.to_string())?;
                for (idx, m) in s.messages.iter().enumerate() {
                    let local_extra = local_msgs
                        .get(idx)
                        .filter(|(_, r, c, _)| *r == m.role && *c == m.content)
                        .or_else(|| local_msgs.iter().find(|(_, r, c, _)| *r == m.role && *c == m.content))
                        .map(|(_, _, _, e)| e.as_str())
                        .unwrap_or("{}");
                    let (merged_extra, _) = merge_message_extra_json(local_extra, &m.extra, true);
                    tx.execute(
                        "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![&s.id, &m.role, &m.content, &merged_extra, &m.created_at],
                    )
                    .map_err(|e| format!("合并消息失败: {e}"))?;
                    report.messages_merged += 1;
                }
                for (k, v) in &s.session_vars {
                    tx.execute(
                        "INSERT INTO session_vars (session_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(session_id, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                        params![&s.id, k, v, &s.updated_at],
                    )
                    .map_err(|e| e.to_string())?;
                }
                if let Some(av) = &s.assistant_vars {
                    tx.execute(
                        "INSERT INTO session_assistant_vars (session_id, data_raw, updated_at) VALUES (?1, ?2, ?3)
                         ON CONFLICT(session_id) DO UPDATE SET data_raw = excluded.data_raw, updated_at = excluded.updated_at",
                        params![&s.id, av, &s.updated_at],
                    )
                    .map_err(|e| e.to_string())?;
                }
                report.sessions_merged += 1;
            } else if !local_msgs.is_empty() {
                let mut extra_updated = false;
                for (idx, m) in s.messages.iter().enumerate() {
                    if m.extra.trim().is_empty() || m.extra.trim() == "{}" {
                        continue;
                    }
                    let matched = local_msgs
                        .get(idx)
                        .filter(|(_, r, c, _)| *r == m.role && *c == m.content)
                        .or_else(|| local_msgs.iter().find(|(_, r, c, _)| *r == m.role && *c == m.content));
                    if let Some((lid, _, _, lextra)) = matched {
                        let (merged_extra, changed) = merge_message_extra_json(lextra, &m.extra, false);
                        if changed {
                            let _ = tx.execute(
                                "UPDATE messages SET extra = ?1 WHERE id = ?2",
                                params![&merged_extra, lid],
                            );
                            extra_updated = true;
                            report.messages_merged += 1;
                        }
                    }
                }
                if extra_updated {
                    report.sessions_merged += 1;
                }
            }
        }
    }

    // 3. 合并世界书（按 id 增量）
    if scope.characters_worldbooks {
        for wb in &bundle.world_books {
            if let Some(cid) = &wb.character_id {
                let ok: bool = tx
                    .query_row("SELECT 1 FROM characters WHERE id = ?1", params![cid], |_| Ok(true))
                    .unwrap_or(false);
                if !ok {
                    continue;
                }
            }
            let inserted = tx
                .execute(
                    "INSERT OR IGNORE INTO world_books (id, name, character_id, enabled, source, entry_count, data_raw, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        &wb.id,
                        &wb.name,
                        &wb.character_id,
                        wb.enabled,
                        &wb.source,
                        wb.entry_count,
                        &wb.data_raw,
                        &wb.created_at
                    ],
                )
                .map_err(|e| format!("合并世界书失败: {e}"))?;
            if inserted > 0 {
                report.world_books_merged += 1;
            }
        }
    }

    // 4. 合并快速回复与用户脚本
    if scope.configs {
        for qr in &bundle.quick_replies {
            let exists: bool = tx
                .query_row("SELECT 1 FROM quick_replies WHERE name = ?1", params![&qr.name], |_| Ok(true))
                .unwrap_or(false);
            if !exists {
                let _ = tx.execute(
                    "INSERT INTO quick_replies (name, label, content, enabled, position, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![&qr.name, &qr.label, &qr.content, qr.enabled, qr.position, qr.sort_order, &qr.created_at, &qr.updated_at],
                );
            }
        }

        for sc in &bundle.user_scripts {
            let _ = tx.execute(
                "INSERT INTO user_scripts (id, scope, owner_id, data_json, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(scope, owner_id) DO UPDATE SET data_json = excluded.data_json, updated_at = excluded.updated_at WHERE excluded.updated_at > user_scripts.updated_at",
                params![&sc.id, &sc.scope, &sc.owner_id, &sc.data_json, &sc.updated_at],
            );
        }
    }

    // 5. 合并累计用量与长期记忆/会话压缩
    merge_usage_and_memory_tx(&tx, bundle, scope.chats_and_usage, scope.memory, &mut report);

    tx.commit().map_err(|e| format!("提交同步事务失败: {e}"))?;
    drop(conn);

    // 6. 合并白名单安全 JSON 配置文件
    if scope.configs {
        for (name, content) in &bundle.config_files {
            if !SYNCABLE_CONFIG_FILES.contains(&name.as_str()) {
                continue;
            }
            let target = data_dir.join(name);
            let same = std::fs::read_to_string(&target)
                .ok()
                .is_some_and(|cur| cur == *content);
            if !same {
                write_atomic(&target, content.as_bytes()).map_err(|e| format!("写入 {name} 失败: {e}"))?;
                report.configs_updated += 1;
            }
        }
    }

    Ok(report)
}

/// 单向严格镜像（Mirror Mode）：以源端 `bundle` 为唯一真相，在单一事务内严格对齐本地库与便携配置。
/// - 源端已删除的角色卡 / 会话 / 世界书 / 快速回复 / 用户脚本 / 便携配置将同步在本地删除；
/// - 执行前自动落盘带时间戳的 `backups/pre-mirror-*.db` 快照；
/// - 严格隔离 `settings.json` / `image_gen.json` / `sync.json` 等含本机加密 API Key 的文件。
pub fn apply_sync_bundle_mirror(
    db: &Db,
    data_dir: &Path,
    bundle: &SyncBundle,
) -> Result<SyncReport, String> {
    use std::collections::HashSet;

    let backup_path = create_pre_mirror_backup(data_dir);
    let mut report = SyncReport {
        mode: "mirror".to_string(),
        backup_created: backup_path.is_some(),
        backup_path,
        ..Default::default()
    };

    let keep_chars: HashSet<&str> = bundle.characters.iter().map(|c| c.id.as_str()).collect();
    let keep_sessions: HashSet<&str> = bundle.sessions.iter().map(|s| s.id.as_str()).collect();
    let keep_wbs: HashSet<&str> = bundle.world_books.iter().map(|w| w.id.as_str()).collect();
    let keep_qrs: HashSet<&str> = bundle.quick_replies.iter().map(|q| q.name.as_str()).collect();
    let keep_scripts: HashSet<&str> = bundle.user_scripts.iter().map(|u| u.id.as_str()).collect();

    let mut conn = db.write();
    let tx = conn.transaction().map_err(|e| format!("开启镜像事务失败: {e}"))?;

    // 1. 删除源端不存在的会话、世界书、快速回复、脚本与角色（仅删差集，保留存活会话的本地用量统计）
    {
        let existing_sessions: Vec<String> = {
            let mut st = tx.prepare("SELECT id FROM sessions").map_err(|e| e.to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for sid in existing_sessions {
            if !keep_sessions.contains(sid.as_str()) {
                tx.execute("DELETE FROM sessions WHERE id = ?1", params![&sid])
                    .map_err(|e| format!("镜像清理旧会话失败: {e}"))?;
                report.sessions_deleted += 1;
            }
        }
    }
    {
        let existing_wbs: Vec<String> = {
            let mut st = tx.prepare("SELECT id FROM world_books").map_err(|e| e.to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for wid in existing_wbs {
            if !keep_wbs.contains(wid.as_str()) {
                tx.execute("DELETE FROM world_books WHERE id = ?1", params![&wid])
                    .map_err(|e| format!("镜像清理旧世界书失败: {e}"))?;
                report.world_books_deleted += 1;
            }
        }
    }
    {
        let existing_qrs: Vec<String> = {
            let mut st = tx.prepare("SELECT name FROM quick_replies").map_err(|e| e.to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for name in existing_qrs {
            if !keep_qrs.contains(name.as_str()) {
                let _ = tx.execute("DELETE FROM quick_replies WHERE name = ?1", params![&name]);
            }
        }
    }
    {
        let existing_scripts: Vec<String> = {
            let mut st = tx.prepare("SELECT id FROM user_scripts").map_err(|e| e.to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for uid in existing_scripts {
            if !keep_scripts.contains(uid.as_str()) {
                let _ = tx.execute("DELETE FROM user_scripts WHERE id = ?1", params![&uid]);
            }
        }
    }
    {
        let existing_chars: Vec<String> = {
            let mut st = tx.prepare("SELECT id FROM characters").map_err(|e| e.to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for cid in existing_chars {
            if !keep_chars.contains(cid.as_str()) {
                tx.execute("DELETE FROM characters WHERE id = ?1", params![&cid])
                    .map_err(|e| format!("镜像清理旧角色失败: {e}"))?;
                report.characters_deleted += 1;
            }
        }
    }

    // 2. 以源端为准全量 Upsert 角色卡
    for ch in &bundle.characters {
        let local_avatar = ch
            .avatar_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|name| data_dir.join("avatars").join(name).to_string_lossy().to_string());
        let local_file = data_dir
            .join("characters")
            .join(format!("{}.json", ch.id))
            .to_string_lossy()
            .to_string();
        tx.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               chara_name = excluded.chara_name,
               description = excluded.description,
               avatar_path = excluded.avatar_path,
               data_raw = excluded.data_raw,
               derived_json = excluded.derived_json",
            params![
                &ch.id,
                &ch.name,
                &ch.chara_name,
                &ch.description,
                &local_file,
                &local_avatar,
                &ch.data_raw,
                &ch.created_at,
                &ch.derived_json
            ],
        )
        .map_err(|e| format!("镜像写入角色失败: {e}"))?;
        report.characters_merged += 1;
    }

    // 3. 以源端为准全量对齐会话、消息与变量
    for s in &bundle.sessions {
        if !keep_chars.contains(s.character_id.as_str()) {
            continue;
        }
        tx.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               character_id = excluded.character_id,
               title = excluded.title,
               updated_at = excluded.updated_at",
            params![&s.id, &s.character_id, &s.title, &s.created_at, &s.updated_at],
        )
        .map_err(|e| format!("镜像写入会话失败: {e}"))?;
        tx.execute("DELETE FROM messages WHERE session_id = ?1", params![&s.id])
            .map_err(|e| e.to_string())?;
        for m in &s.messages {
            tx.execute(
                "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![&s.id, &m.role, &m.content, &m.extra, &m.created_at],
            )
            .map_err(|e| format!("镜像写入消息失败: {e}"))?;
            report.messages_merged += 1;
        }
        let _ = tx.execute("DELETE FROM session_vars WHERE session_id = ?1", params![&s.id]);
        for (k, v) in &s.session_vars {
            tx.execute(
                "INSERT INTO session_vars (session_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![&s.id, k, v, &s.updated_at],
            )
            .map_err(|e| e.to_string())?;
        }
        let _ = tx.execute("DELETE FROM session_assistant_vars WHERE session_id = ?1", params![&s.id]);
        if let Some(av) = &s.assistant_vars {
            tx.execute(
                "INSERT INTO session_assistant_vars (session_id, data_raw, updated_at) VALUES (?1, ?2, ?3)",
                params![&s.id, av, &s.updated_at],
            )
            .map_err(|e| e.to_string())?;
        }
        report.sessions_merged += 1;
    }

    // 4. 以源端为准对齐世界书
    for wb in &bundle.world_books {
        if let Some(cid) = &wb.character_id {
            if !keep_chars.contains(cid.as_str()) {
                continue;
            }
        }
        tx.execute(
            "INSERT INTO world_books (id, name, character_id, enabled, source, entry_count, data_raw, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               character_id = excluded.character_id,
               enabled = excluded.enabled,
               source = excluded.source,
               entry_count = excluded.entry_count,
               data_raw = excluded.data_raw",
            params![
                &wb.id,
                &wb.name,
                &wb.character_id,
                wb.enabled,
                &wb.source,
                wb.entry_count,
                &wb.data_raw,
                &wb.created_at
            ],
        )
        .map_err(|e| format!("镜像写入世界书失败: {e}"))?;
        report.world_books_merged += 1;
    }

    // 5. 对齐快速回复与用户脚本
    for qr in &bundle.quick_replies {
        let _ = tx.execute("DELETE FROM quick_replies WHERE name = ?1", params![&qr.name]);
        let _ = tx.execute(
            "INSERT INTO quick_replies (name, label, content, enabled, position, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![&qr.name, &qr.label, &qr.content, qr.enabled, qr.position, qr.sort_order, &qr.created_at, &qr.updated_at],
        );
    }
    for sc in &bundle.user_scripts {
        let _ = tx.execute(
            "INSERT INTO user_scripts (id, scope, owner_id, data_json, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(scope, owner_id) DO UPDATE SET id = excluded.id, data_json = excluded.data_json, updated_at = excluded.updated_at",
            params![&sc.id, &sc.scope, &sc.owner_id, &sc.data_json, &sc.updated_at],
        );
    }

    // 5b. 镜像同步也同步合入累计用量与长期记忆
    merge_usage_and_memory_tx(&tx, bundle, true, true, &mut report);

    tx.commit().map_err(|e| format!("提交镜像事务失败: {e}"))?;
    drop(conn);

    // 6. 对齐白名单便携配置（源端缺失则移除本地对应白名单文件；绝不碰 API Key 文件）
    for file in SYNCABLE_CONFIG_FILES {
        let target = data_dir.join(file);
        if let Some(content) = bundle.config_files.get(*file) {
            let same = std::fs::read_to_string(&target)
                .ok()
                .is_some_and(|cur| cur == *content);
            if !same {
                write_atomic(&target, content.as_bytes()).map_err(|e| format!("写入 {file} 失败: {e}"))?;
                report.configs_updated += 1;
            }
        } else if target.is_file() {
            if std::fs::remove_file(&target).is_ok() {
                report.configs_updated += 1;
            }
        }
    }

    Ok(report)
}

pub fn encode_bundle_gz(bundle: &SyncBundle) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(bundle).map_err(|e| e.to_string())?;
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&json).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

pub fn decode_bundle_bytes(bytes: &[u8]) -> Result<SyncBundle, String> {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut dec = GzDecoder::new(bytes);
        let mut raw = Vec::new();
        dec.read_to_end(&mut raw).map_err(|e| format!("解压同步包失败: {e}"))?;
        serde_json::from_slice(&raw).map_err(|e| format!("解析同步包 JSON 失败: {e}"))
    } else {
        serde_json::from_slice(bytes).map_err(|e| format!("解析同步包 JSON 失败: {e}"))
    }
}

// 真实局域网 IPv4 探测逻辑位于 lan_net.rs（已过滤 Clash TUN 198.18.0.0/15）

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    #[test]
    fn bundle_export_gzip_and_non_destructive_merge() {
        let dir_a = TempDataDir::new("sync-a");
        let dir_b = TempDataDir::new("sync-b");
        let db_a = Db::open(&dir_a.path().join("kedai.db"), dir_a.path()).unwrap();
        let db_b = Db::open(&dir_b.path().join("kedai.db"), dir_b.path()).unwrap();

        {
            let conn = db_a.write();
            conn.execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Alice', 'Alice', 'desc', '/tmp/a.json', 'C:\\\\avatars\\\\a.png', '{}', '2026-12-01T00:00:00Z', '{}')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '会话1', '2026-12-01T00:00:00Z', '2026-12-05T10:00:00Z')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES ('s1', 'user', 'hello', '{}', '2026-12-05T10:00:00Z')",
                [],
            ).unwrap();
        }
        std::fs::write(dir_a.path().join("user_persona.json"), r#"{"enabled":true,"name":"千夏"}"#).unwrap();

        let bundle = export_sync_bundle(&db_a, dir_a.path(), "PC").unwrap();
        assert_eq!(bundle.characters.len(), 1);
        assert_eq!(bundle.characters[0].avatar_name.as_deref(), Some("a.png"));
        let gz = encode_bundle_gz(&bundle).unwrap();
        let decoded = decode_bundle_bytes(&gz).unwrap();

        let report = apply_sync_bundle(&db_b, dir_b.path(), &decoded).unwrap();
        assert_eq!(report.characters_merged, 1);
        assert_eq!(report.sessions_merged, 1);
        assert_eq!(report.messages_merged, 1);
        assert_eq!(report.configs_updated, 1);
        assert!(dir_b.path().join("user_persona.json").is_file());

        // 同时间戳且无新增消息时幂等跳过，不重复覆盖
        let second = apply_sync_bundle(&db_b, dir_b.path(), &decoded).unwrap();
        assert_eq!(second.characters_merged, 0);
        assert_eq!(second.sessions_merged, 0);
    }

    #[test]
    fn media_path_rejects_traversal() {
        let dir = TempDataDir::new("sync-media");
        let imgs = dir.path().join("images");
        assert!(resolve_media_path(dir.path(), &imgs, "avatars/a.png").is_ok());
        assert!(resolve_media_path(dir.path(), &imgs, "images/b.webp").is_ok());
        assert!(resolve_media_path(dir.path(), &imgs, "../settings.json").is_err());
        assert!(resolve_media_path(dir.path(), &imgs, "avatars/sub/a.png").is_err());
        assert!(resolve_media_path(dir.path(), &imgs, "secrets/a.txt").is_err());
    }

    #[test]
    fn mirror_sync_deletes_removed_items_creates_backup_and_preserves_settings() {
        let dir_a = TempDataDir::new("sync-mirror-a");
        let dir_b = TempDataDir::new("sync-mirror-b");
        let db_a = Db::open(&dir_a.path().join("kedai.db"), dir_a.path()).unwrap();
        let db_b = Db::open(&dir_b.path().join("kedai.db"), dir_b.path()).unwrap();

        // A 仅保留 c1/s1，B 额外有旧角色 c2/s2 与旧世界书 wb2、旧配置 group_chats.json、以及机密 settings.json
        {
            let conn = db_a.write();
            conn.execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Alice', 'Alice', 'new-desc', '/tmp/a.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '新标题', '2026-12-01T00:00:00Z', '2026-12-05T10:00:00Z')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES ('s1', 'user', 'hi from A', '{}', '2026-12-05T10:00:00Z')",
                [],
            ).unwrap();
        }
        {
            let conn = db_b.write();
            conn.execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Alice', 'Alice', 'old-desc', '/tmp/a.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c2', 'Zombie', 'Zombie', 'to-delete', '/tmp/b.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '旧标题', '2026-12-01T00:00:00Z', '2026-12-06T10:00:00Z')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s2', 'c2', '应被删会话', '2026-12-01T00:00:00Z', '2026-12-06T10:00:00Z')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO world_books (id, name, character_id, enabled, source, entry_count, data_raw, created_at) VALUES ('wb2', '旧世界书', NULL, 1, 'global', 1, '{}', '2026-12-01T00:00:00Z')",
                [],
            ).unwrap();
        }
        std::fs::write(dir_b.path().join("settings.json"), r#"{"api_key":"secret-stays-local"}"#).unwrap();
        std::fs::write(dir_b.path().join("group_chats.json"), r#"[{"id":"old"}]"#).unwrap();
        std::fs::create_dir_all(dir_b.path().join("avatars")).unwrap();
        std::fs::write(dir_b.path().join("avatars").join("orphan.png"), b"old").unwrap();

        let bundle_a = export_sync_bundle(&db_a, dir_a.path(), "PC").unwrap();
        let report = apply_sync_bundle_mirror(&db_b, dir_b.path(), &bundle_a).unwrap();

        assert_eq!(report.mode, "mirror");
        assert_eq!(report.characters_deleted, 1);
        assert_eq!(report.sessions_deleted, 1);
        assert_eq!(report.world_books_deleted, 1);
        assert!(report.backup_created);
        assert!(report.backup_path.as_deref().unwrap_or("").starts_with("backups/pre-mirror-"));
        assert!(dir_b.path().join(report.backup_path.as_deref().unwrap()).is_file());

        // B 端 c2 / s2 / wb2 已被清除，c1 描述与 s1 标题强制对齐 A，且 settings.json 毫发无损
        let conn = db_b.read().unwrap();
        let char_count: i64 = conn.query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0)).unwrap();
        let desc: String = conn.query_row("SELECT description FROM characters WHERE id = 'c1'", [], |r| r.get(0)).unwrap();
        let title: String = conn.query_row("SELECT title FROM sessions WHERE id = 's1'", [], |r| r.get(0)).unwrap();
        assert_eq!(char_count, 1);
        assert_eq!(desc, "new-desc");
        assert_eq!(title, "新标题");
        assert!(!dir_b.path().join("group_chats.json").exists());
        assert_eq!(
            std::fs::read_to_string(dir_b.path().join("settings.json")).unwrap(),
            r#"{"api_key":"secret-stays-local"}"#
        );

        // 孤立媒体清理只删 avatars/orphan.png，不越界
        let keep = std::collections::HashSet::new();
        let pruned = prune_orphan_media(dir_b.path(), &dir_b.path().join("images"), &keep);
        assert_eq!(pruned, 1);
        assert!(!dir_b.path().join("avatars").join("orphan.png").exists());
    }

    #[test]
    fn scoped_sync_preserves_usage_memory_and_defaults_to_self_hosted_opt_in() {
        let default_cfg = SyncConfig::default();
        assert!(default_cfg.cloud_url.is_empty());
        assert!(!default_cfg.auto_sync_enabled);
        assert!(default_cfg.scope.avatars);
        assert!(!default_cfg.scope.gallery_images);

        let dir_a = TempDataDir::new("sync-scope-a");
        let dir_b = TempDataDir::new("sync-scope-b");
        let db_a = Db::open(&dir_a.path().join("kedai.db"), dir_a.path()).unwrap();
        let db_b = Db::open(&dir_b.path().join("kedai.db"), dir_b.path()).unwrap();

        {
            let conn = db_a.write();
            conn.execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES ('c1', 'Mori', 'Mori', 'desc', '/tmp/m.json', NULL, '{}', '2026-12-01T00:00:00Z', '{}')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES ('s1', 'c1', '测试会话', '2026-12-01T00:00:00Z', '2026-12-06T00:00:00Z')",
                [],
            ).unwrap();
            conn.execute(
                "UPDATE global_usage SET total_prompt = 1200, total_completion = 800, total_tokens = 2000, updated_at = '2026-12-06T00:00:00Z' WHERE id = 1",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO session_usage (session_id, total_prompt, total_completion, total_tokens, updated_at) VALUES ('s1', 300, 200, 500, '2026-12-06T00:00:00Z')",
                [],
            ).unwrap();
            conn.execute(
                "INSERT INTO memory_entries (character_id, source_session_id, kind, content, usage_count, selected, created_at, updated_at, pinned) VALUES ('c1', 's1', 'manual', '千夏喜欢温润木屋风', 1, 1, '2026-12-06T00:00:00Z', '2026-12-06T00:00:00Z', 1)",
                [],
            ).unwrap();
        }
        std::fs::create_dir_all(dir_a.path().join("avatars")).unwrap();
        std::fs::create_dir_all(dir_a.path().join("images")).unwrap();
        std::fs::write(dir_a.path().join("avatars").join("mori.png"), b"avatar").unwrap();
        std::fs::write(dir_a.path().join("images").join("big.png"), b"gallery").unwrap();

        // 默认 SyncScope 关闭生图画廊，仅扫 avatars/ 不扫 images/
        let scope = SyncScope::default();
        let manifest = scan_media_manifest_scoped(
            dir_a.path(),
            &dir_a.path().join("images"),
            "PC",
            scope.avatars,
            scope.gallery_images,
        );
        assert!(manifest.media.contains_key("avatars/mori.png"));
        assert!(!manifest.media.contains_key("images/big.png"));

        let bundle = export_sync_bundle_scoped(&db_a, dir_a.path(), "PC", &scope).unwrap();
        let report = apply_sync_bundle_scoped(&db_b, dir_b.path(), &bundle, &scope).unwrap();
        assert!(report.usage_synced);
        assert_eq!(report.memory_merged, 1);

        // 再次同步幂等不重复写入 memory_entries
        let again = apply_sync_bundle_scoped(&db_b, dir_b.path(), &bundle, &scope).unwrap();
        assert_eq!(again.memory_merged, 0);

        let conn_b = db_b.read().unwrap();
        let gt: i64 = conn_b
            .query_row("SELECT total_tokens FROM global_usage WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        let st: i64 = conn_b
            .query_row("SELECT total_tokens FROM session_usage WHERE session_id = 's1'", [], |r| r.get(0))
            .unwrap();
        let mem_cnt: i64 = conn_b
            .query_row("SELECT COUNT(*) FROM memory_entries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(gt, 2000);
        assert_eq!(st, 500);
        assert_eq!(mem_cnt, 1);
    }
}
