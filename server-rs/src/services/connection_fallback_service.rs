//! 连接备用 Base URL 自动故障转移（防 DNS 污染 / ECONNRESET / 524 超时）：
//! 落盘至 `DATA_DIR/connection_fallbacks.json`（按 connection_id 存储备用地址列表），
//! 并在内存中维护 `normalized_primary_base_url -> Vec<fallback_base_url>` 快查表，
//! 供 OpenAiCompatibleConnector 在主域名建连受阻或遇 502/503/504/524 时自动无缝切备用镜像重试。

use crate::services::settings_service::ConnectionProfile;
use crate::utils::fs_atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

pub const CONNECTION_FALLBACKS_FILE: &str = "connection_fallbacks.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConnectionFallbacksFile {
    #[serde(default)]
    pub fallbacks: HashMap<String, Vec<String>>,
}

pub use mori_connectors::{fallbacks_for_base_url, normalize_base_url};

pub fn sanitize_map(raw: HashMap<String, Vec<String>>) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    for (cid, urls) in raw {
        let key = cid.trim().to_string();
        if key.is_empty() {
            continue;
        }
        let mut clean = Vec::new();
        for u in urls {
            if let Some(norm) = normalize_base_url(&u) {
                if !clean.contains(&norm) {
                    clean.push(norm);
                }
            }
        }
        if !clean.is_empty() {
            out.insert(key, clean);
        }
    }
    out
}

pub fn load_map(data_dir: &Path) -> HashMap<String, Vec<String>> {
    let path = data_dir.join(CONNECTION_FALLBACKS_FILE);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return HashMap::new();
    };
    serde_json::from_str::<ConnectionFallbacksFile>(&raw)
        .map(|f| sanitize_map(f.fallbacks))
        .unwrap_or_default()
}

pub fn save_map(
    data_dir: &Path,
    raw: HashMap<String, Vec<String>>,
) -> Result<HashMap<String, Vec<String>>, String> {
    let clean = sanitize_map(raw);
    let payload = ConnectionFallbacksFile {
        fallbacks: clean.clone(),
    };
    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    write_atomic(&data_dir.join(CONNECTION_FALLBACKS_FILE), text.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(clean)
}

/// 按当前全部连接配置刷新内存快查表（启动与保存配置时调用）。
pub fn refresh_runtime_index(data_dir: &Path, connections: &[ConnectionProfile]) {
    let map = load_map(data_dir);
    let mut by_primary: HashMap<String, Vec<String>> = HashMap::new();
    for conn in connections {
        let Some(primary) = normalize_base_url(&conn.base_url) else {
            continue;
        };
        let Some(list) = map.get(&conn.id) else {
            continue;
        };
        let entry = by_primary.entry(primary.clone()).or_default();
        for fb in list {
            if fb != &primary && !entry.contains(fb) {
                entry.push(fb.clone());
            }
        }
    }
    mori_connectors::set_fallback_index(by_primary);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_persists_and_resolves_fallback_urls() {
        let dir = std::env::temp_dir().join(format!("kedai-fb-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut raw = HashMap::new();
        raw.insert(
            "conn-gg".into(),
            vec![
                "gcli2.ggchan.dev/v1/".into(),
                "https://goldenglow.webn.cc/v1".into(),
                "https://gcli2.ggchan.dev/v1".into(), // duplicate
                "   ".into(),
            ],
        );
        let saved = save_map(&dir, raw).unwrap();
        assert_eq!(
            saved.get("conn-gg").unwrap(),
            &vec![
                "https://gcli2.ggchan.dev/v1".to_string(),
                "https://goldenglow.webn.cc/v1".to_string()
            ]
        );

        let loaded = load_map(&dir);
        assert_eq!(loaded, saved);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
