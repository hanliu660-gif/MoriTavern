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
pub mod lan_net;
pub mod media;
pub mod webdav;

pub use lan_net::{
    detect_lan_ipv4, detect_lan_ipv4_candidates, discover_lan_peers, normalize_http_url,
    spawn_lan_discovery_responder, DiscoveredLanPeer,
};
pub use media::{
    merge_message_extra_json, resolve_existing_media_path, resolve_media_path, scan_media_manifest,
};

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

/// 持久化配置（落盘至 DATA_DIR/sync.json，WebDAV 密码使用本机 secret_store 加密）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    #[serde(default)]
    pub webdav_url: String,
    #[serde(default)]
    pub webdav_username: String,
    #[serde(default)]
    pub webdav_password_enc: String,
    #[serde(default = "default_true")]
    pub sync_media: bool,
    #[serde(default = "default_device_name")]
    pub device_name: String,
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
                "Kedai-Android".to_string()
            } else {
                "Kedai-Desktop".to_string()
            }
        })
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            webdav_url: String::new(),
            webdav_username: String::new(),
            webdav_password_enc: String::new(),
            sync_media: true,
            device_name: default_device_name(),
            last_sync_at: None,
            last_sync_summary: String::new(),
        }
    }
}

/// 暴露给前端的安全视图（不回传明文或密文密码，仅标明是否已设置）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfigView {
    pub webdav_url: String,
    pub webdav_username: String,
    pub has_password: bool,
    pub sync_media: bool,
    pub device_name: String,
    pub last_sync_at: Option<String>,
    pub last_sync_summary: String,
}

impl SyncConfig {
    pub fn to_view(&self) -> SyncConfigView {
        SyncConfigView {
            webdav_url: self.webdav_url.clone(),
            webdav_username: self.webdav_username.clone(),
            has_password: !self.webdav_password_enc.trim().is_empty(),
            sync_media: self.sync_media,
            device_name: self.device_name.clone(),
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
}

/// 前端更新配置载荷（password 为 None 或空串时保留既有已加密密码）。
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSyncConfigInput {
    #[serde(default)]
    pub webdav_url: String,
    #[serde(default)]
    pub webdav_username: String,
    #[serde(default)]
    pub webdav_password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    #[serde(default = "default_true")]
    pub sync_media: bool,
    #[serde(default)]
    pub device_name: String,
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
        let trimmed_dav = input.webdav_url.trim();
        next.webdav_url = if trimmed_dav.is_empty() {
            String::new()
        } else {
            normalize_http_url(trimmed_dav)?
        };
        next.webdav_username = input.webdav_username.trim().to_string();
        next.sync_media = input.sync_media;
        let dname = input.device_name.trim();
        if !dname.is_empty() {
            next.device_name = dname.chars().take(48).collect();
        }
        if input.clear_password {
            next.webdav_password_enc.clear();
        } else if let Some(pw) = input.webdav_password {
            if !pw.is_empty() {
                next.webdav_password_enc = secret_store::protect(&pw)?;
            }
        }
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBundle {
    pub schema_version: u32,
    pub exported_at: String,
    pub device_name: String,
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
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncReport {
    pub direction: String,
    pub characters_merged: usize,
    pub sessions_merged: usize,
    pub messages_merged: usize,
    pub world_books_merged: usize,
    pub configs_updated: usize,
    pub media_uploaded: usize,
    pub media_downloaded: usize,
    pub backup_created: bool,
    pub summary: String,
}

// 媒体路径解析与清单扫描位于 media.rs（兼容根模式 outputs/images 与旧模式 data/images）

/// 从本地 SQLite 与便携配置文件导出完整同步快照包。
pub fn export_sync_bundle(db: &Db, data_dir: &Path, device_name: &str) -> Result<SyncBundle, String> {
    let conn = db.read().map_err(|e| format!("读取数据库失败: {e}"))?;

    let mut characters = Vec::new();
    {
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
    {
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
    }

    let mut world_books = Vec::new();
    {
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
    {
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
    }

    let mut user_scripts = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, scope, owner_id, data_json, updated_at FROM user_scripts")
            .map_err(|e| e.to_string())?;
        let rows = stmt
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
        for row in rows.flatten() {
            user_scripts.push(row);
        }
    }

    let mut config_files = BTreeMap::new();
    for file in SYNCABLE_CONFIG_FILES {
        let p = data_dir.join(file);
        if let Ok(content) = std::fs::read_to_string(&p) {
            if !content.trim().is_empty() {
                config_files.insert((*file).to_string(), content);
            }
        }
    }

    Ok(SyncBundle {
        schema_version: 1,
        exported_at: chrono::Utc::now().to_rfc3339(),
        device_name: device_name.to_string(),
        characters,
        sessions,
        world_books,
        quick_replies,
        user_scripts,
        config_files,
    })
}

/// 在拉取合并前打一份滚动本地备份，确保任何异常都可一键恢复。
fn create_pre_sync_backup(data_dir: &Path) -> bool {
    let src = data_dir.join("kedai.db");
    if !src.is_file() {
        return false;
    }
    let backup_dir = data_dir.join("backups");
    if std::fs::create_dir_all(&backup_dir).is_err() {
        return false;
    }
    let dst = backup_dir.join("pre-sync-latest.db");
    std::fs::copy(&src, &dst).is_ok()
}

/// 将远端同步包非破坏性合并进本地数据库与便携配置文件。
pub fn apply_sync_bundle(db: &Db, data_dir: &Path, bundle: &SyncBundle) -> Result<SyncReport, String> {
    let backup_created = create_pre_sync_backup(data_dir);
    let mut report = SyncReport {
        backup_created,
        ..Default::default()
    };

    let mut conn = db.write();
    let tx = conn.transaction().map_err(|e| format!("开启事务失败: {e}"))?;

    // 1. 合并角色卡（按 id 增量插入，缺失则新增，保留本地既有；avatar_path 归一化到本机 avatars/）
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

    // 2. 合并会话与消息：新会话直接插入；同 ID 会话仅在远端更新时间更新（或同时间但消息数更多）时更新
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
                // 保留本地已有画廊图/附件引用（按同角色同正文或同位置匹配并做无损并集）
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
            // 即使本地会话时间戳不旧于远端，也要把远端新增的画廊插图/附件/表格快照并回本地消息 extra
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

    // 3. 合并世界书（按 id 增量）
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

    // 4. 合并快速回复（按 name 去重增量）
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

    // 5. 合并用户脚本
    for sc in &bundle.user_scripts {
        let _ = tx.execute(
            "INSERT INTO user_scripts (id, scope, owner_id, data_json, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(scope, owner_id) DO UPDATE SET data_json = excluded.data_json, updated_at = excluded.updated_at WHERE excluded.updated_at > user_scripts.updated_at",
            params![&sc.id, &sc.scope, &sc.owner_id, &sc.data_json, &sc.updated_at],
        );
    }

    tx.commit().map_err(|e| format!("提交同步事务失败: {e}"))?;
    drop(conn);

    // 6. 合并白名单安全 JSON 配置文件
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
}
