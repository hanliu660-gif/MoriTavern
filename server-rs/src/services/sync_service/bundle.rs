// 同步快照包线格式 DTO 与 gzip 编解码。
use super::SyncScope;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};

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
        dec.read_to_end(&mut raw)
            .map_err(|e| format!("解压同步包失败: {e}"))?;
        serde_json::from_slice(&raw).map_err(|e| format!("解析同步包 JSON 失败: {e}"))
    } else {
        serde_json::from_slice(bytes).map_err(|e| format!("解析同步包 JSON 失败: {e}"))
    }
}

// 真实局域网 IPv4 探测逻辑位于 lan_net.rs（已过滤 Clash TUN 198.18.0.0/15）
