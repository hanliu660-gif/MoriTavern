//! 轻量化前端热补丁（Web Patch）管理服务：
//!
//! 职责：
//! - 支持纯前端/UI/教程/前端卡兼容垫片的 ~1.4 MB 秒级热补丁（Windows & Android 通用，省 ~97% 流量）；
//! - 绝不静默联网：仅用户于「关于 → 检查更新」手动点击「安装轻量化热补丁」后才触发下载；
//! - 严格安全门：仅放行官方 HTTPS 白名单（`ota.huyasi.top/dl/Apps/MoriTavern-WebPatch/` 与官方 GitHub Releases），
//!   强制校验 64 位 SHA-256，校验失败立刻删除临时包并中止；
//! - 基线强绑定：补丁绑定核心三段版本（如 `0.4.7`），后续安装新整包（如 `0.4.8`）时旧补丁自动失效并被忽略；
//! - 随时回滚：支持一键「回滚内置界面」清空补丁，回到二进制编译期嵌入的 `web/dist`。

use crate::parsing::card_containers::read_zip_entries_filtered;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const MAX_WEB_PATCH_BYTES: u64 = 25 * 1024 * 1024;
const MAX_WEB_PATCH_ENTRY_BYTES: usize = 12 * 1024 * 1024;
const MAX_WEB_PATCH_TOTAL_BYTES: usize = 40 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebPatchMeta {
    pub base_core: String,
    pub patch_version: String,
    pub sha256: String,
    pub applied_at: String,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebPatchStatus {
    pub active: bool,
    pub base_core: String,
    pub patch_version: Option<String>,
    pub sha256: Option<String>,
    pub applied_at: Option<String>,
    pub file_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApplyWebPatchRequest {
    pub url: String,
    pub expected_sha256: String,
    pub patch_version: String,
}

type ActivePatchCache = Option<(PathBuf, Option<WebPatchMeta>)>;

static ACTIVE_CACHE: OnceLock<Mutex<ActivePatchCache>> = OnceLock::new();

fn active_cache() -> &'static Mutex<ActivePatchCache> {
    ACTIVE_CACHE.get_or_init(|| Mutex::new(None))
}

/// 提取核心三段版本号 `major.minor.patch`（如 `0.4.7+1` / `0.4.7.2` → `0.4.7`）。
pub fn core_semver(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let parts: Vec<&str> = trimmed
        .split(['+', '-'])
        .next()
        .unwrap_or(trimmed)
        .split('.')
        .take(3)
        .collect();
    if parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    {
        parts.join(".")
    } else {
        trimmed.to_string()
    }
}

pub fn current_base_core() -> String {
    core_semver(env!("CARGO_PKG_VERSION"))
}

pub fn patch_root_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("web-patches")
}

pub fn active_patch_dir(data_dir: &Path) -> PathBuf {
    patch_root_dir(data_dir).join("active")
}

/// 读取当前与运行中二进制兼容的已激活前端热补丁元数据；不兼容或损坏时返回 None。
pub fn load_compatible_meta(data_dir: &Path) -> Option<WebPatchMeta> {
    let active_dir = active_patch_dir(data_dir);
    let meta_path = active_dir.join("patch.json");
    let index_path = active_dir.join("index.html");
    if !meta_path.is_file() || !index_path.is_file() {
        return None;
    }
    let raw = std::fs::read_to_string(&meta_path).ok()?;
    let meta: WebPatchMeta = serde_json::from_str(&raw).ok()?;
    if meta.base_core != current_base_core() {
        return None;
    }
    Some(meta)
}

/// 供 `static_files.rs` 在热路径快速读取当前激活热补丁目录（带内存缓存，零频繁磁盘 IO）。
pub fn active_patch_dir_if_valid(data_dir: &Path) -> Option<PathBuf> {
    let mut guard = active_cache().lock().unwrap_or_else(|e| e.into_inner());
    let active_dir = active_patch_dir(data_dir);
    if let Some((cached_dir, cached_meta)) = guard.as_ref() {
        if cached_dir == &active_dir {
            return cached_meta.as_ref().map(|_| active_dir);
        }
    }
    let meta = load_compatible_meta(data_dir);
    let result = meta.as_ref().map(|_| active_dir.clone());
    *guard = Some((active_dir, meta));
    result
}

pub fn invalidate_cache() {
    let mut guard = active_cache().lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

pub fn get_web_patch_status(data_dir: &Path) -> WebPatchStatus {
    let meta = load_compatible_meta(data_dir);
    match meta {
        Some(m) => WebPatchStatus {
            active: true,
            base_core: current_base_core(),
            patch_version: Some(m.patch_version),
            sha256: Some(m.sha256),
            applied_at: Some(m.applied_at),
            file_count: m.file_count,
        },
        None => WebPatchStatus {
            active: false,
            base_core: current_base_core(),
            patch_version: None,
            sha256: None,
            applied_at: None,
            file_count: 0,
        },
    }
}

/// 严格校验热补丁来源白名单：仅允许官方 OTA `MoriTavern-WebPatch/` 与官方 GitHub Releases 的 `.zip`。
pub fn validate_web_patch_url(raw_url: &str) -> Result<String, String> {
    let url = raw_url.trim();
    if url.is_empty() || url.bytes().any(|b| b < 0x20 || b == 0x7f) || url.contains("..") {
        return Err("热补丁链接包含非法字符".into());
    }
    if !url.starts_with("https://") {
        return Err("仅允许 HTTPS 官方热补丁链接".into());
    }
    let lower = url.to_lowercase();
    let clean = lower.split('?').next().unwrap_or(&lower);
    if !clean.ends_with(".zip") {
        return Err("热补丁包必须是 .zip 文件".into());
    }
    let allowed = [
        "https://ota.huyasi.top/dl/apps/moritavern-webpatch/",
        "https://github.com/hanliu660-gif/moritavern/releases/download/",
    ];
    if !allowed.iter().any(|p| lower.starts_with(p)) {
        return Err("拒绝非官方白名单热补丁地址".into());
    }
    Ok(url.to_string())
}

/// 校验并解包热补丁 ZIP 到 `<data_dir>/web-patches/active/`（纯同步核心，便于单测）。
pub fn install_web_patch_bytes(
    data_dir: &Path,
    zip_bytes: &[u8],
    expected_sha256: &str,
    patch_version: &str,
) -> Result<WebPatchStatus, String> {
    let expected = crate::services::app_update_service::validate_sha256_hex(expected_sha256)?;
    let patch_ver = patch_version.trim();
    if patch_ver.is_empty() {
        return Err("缺少热补丁版本号".into());
    }
    let patch_core = core_semver(patch_ver);
    let cur_core = current_base_core();
    if patch_core != cur_core {
        return Err(format!(
            "热补丁基线版本不匹配：当前主程序为 {cur_core}，补丁面向 {patch_core}，请下载完整安装包"
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(zip_bytes);
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != expected {
        return Err(format!(
            "热补丁 SHA-256 校验失败：期望 {}…，实际 {}…",
            &expected[..12],
            &actual[..12]
        ));
    }

    let entries = read_zip_entries_filtered(
        zip_bytes,
        MAX_WEB_PATCH_ENTRY_BYTES,
        MAX_WEB_PATCH_TOTAL_BYTES,
        |_| true,
    )
    .map_err(|e| format!("热补丁压缩包解析失败: {e}"))?;

    // 剥离可能存在的单层 dist/ 前缀
    let strip_dist = !entries.contains_key("index.html") && entries.contains_key("dist/index.html");
    let mut normalized: Vec<(String, Vec<u8>)> = Vec::with_capacity(entries.len());
    let mut has_index = false;
    for (k, v) in entries {
        let rel = if strip_dist {
            k.strip_prefix("dist/").unwrap_or(&k).to_string()
        } else {
            k
        };
        if rel.is_empty() || rel == "patch.json" {
            continue;
        }
        if rel == "index.html" {
            has_index = true;
        }
        normalized.push((rel, v));
    }
    if !has_index {
        return Err("热补丁包缺少 index.html，已拒绝安装".into());
    }

    let root = patch_root_dir(data_dir);
    std::fs::create_dir_all(&root).map_err(|e| format!("创建热补丁目录失败: {e}"))?;
    let staging = root.join(format!("staging-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&staging).map_err(|e| format!("创建暂存目录失败: {e}"))?;

    let write_res: Result<usize, String> = (|| {
        for (rel, data) in &normalized {
            let target = staging.join(rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建补丁子目录失败({rel}): {e}"))?;
            }
            std::fs::write(&target, data).map_err(|e| format!("写入补丁文件失败({rel}): {e}"))?;
        }
        let meta = WebPatchMeta {
            base_core: cur_core.clone(),
            patch_version: patch_ver.to_string(),
            sha256: actual.clone(),
            applied_at: chrono::Utc::now().to_rfc3339(),
            file_count: normalized.len(),
        };
        let meta_json = serde_json::to_string_pretty(&meta)
            .map_err(|e| format!("序列化补丁元数据失败: {e}"))?;
        std::fs::write(staging.join("patch.json"), meta_json)
            .map_err(|e| format!("写入 patch.json 失败: {e}"))?;
        Ok(normalized.len())
    })();

    if let Err(e) = write_res {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }

    let active = active_patch_dir(data_dir);
    let backup = root.join(format!("prev-{}", uuid::Uuid::new_v4()));
    let had_active = active.exists();
    if had_active {
        if let Err(e) = std::fs::rename(&active, &backup) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("切换旧补丁目录失败: {e}"));
        }
    }
    if let Err(e) = std::fs::rename(&staging, &active) {
        if had_active {
            let _ = std::fs::rename(&backup, &active);
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("激活新热补丁失败（已回滚）: {e}"));
    }
    if had_active {
        let _ = std::fs::remove_dir_all(&backup);
    }

    invalidate_cache();
    Ok(get_web_patch_status(data_dir))
}

/// 异步下载、强校验并安装前端热补丁。
pub async fn download_and_install_web_patch(
    data_dir: PathBuf,
    req: ApplyWebPatchRequest,
) -> Result<WebPatchStatus, String> {
    let url = validate_web_patch_url(&req.url)?;
    let expected = crate::services::app_update_service::validate_sha256_hex(&req.expected_sha256)?;
    let patch_ver = req.patch_version.trim().to_string();
    if core_semver(&patch_ver) != current_base_core() {
        return Err(format!(
            "热补丁基线版本不匹配：当前主程序为 {}，请下载完整安装包",
            current_base_core()
        ));
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .user_agent(format!("MoriTavern-WebPatch/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化下载客户端失败: {e}"))?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("下载热补丁失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("热补丁服务器返回状态 {}", resp.status().as_u16()));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_WEB_PATCH_BYTES {
            return Err("热补丁包超出 25MB 安全上限".into());
        }
    }

    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("热补丁下载中断: {e}"))?;
        if (buf.len() as u64).saturating_add(chunk.len() as u64) > MAX_WEB_PATCH_BYTES {
            return Err("热补丁包超出 25MB 安全上限".into());
        }
        buf.extend_from_slice(&chunk);
    }

    tokio::task::spawn_blocking(move || {
        install_web_patch_bytes(&data_dir, &buf, &expected, &patch_ver)
    })
    .await
    .map_err(|e| format!("热补丁安装线程异常: {e}"))?
}

/// 一键回滚至二进制内置界面（清空已激活热补丁目录）。
pub fn rollback_web_patch(data_dir: &Path) -> Result<WebPatchStatus, String> {
    let active = active_patch_dir(data_dir);
    if active.exists() {
        std::fs::remove_dir_all(&active).map_err(|e| format!("清理热补丁目录失败: {e}"))?;
    }
    invalidate_cache();
    Ok(get_web_patch_status(data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in entries {
            let local_off = buf.len() as u32;
            let nb = name.as_bytes();
            buf.write_all(b"PK\x03\x04").unwrap();
            buf.write_all(&20u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(&0u32.to_le_bytes()).unwrap();
            buf.write_all(&0u32.to_le_bytes()).unwrap();
            buf.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            buf.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            buf.write_all(&(nb.len() as u16).to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(nb).unwrap();
            buf.write_all(data).unwrap();

            cd.write_all(b"PK\x01\x02").unwrap();
            cd.write_all(&20u16.to_le_bytes()).unwrap();
            cd.write_all(&20u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u32.to_le_bytes()).unwrap();
            cd.write_all(&0u32.to_le_bytes()).unwrap();
            cd.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            cd.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            cd.write_all(&(nb.len() as u16).to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u32.to_le_bytes()).unwrap();
            cd.write_all(&local_off.to_le_bytes()).unwrap();
            cd.write_all(nb).unwrap();
        }
        let cd_off = buf.len() as u32;
        buf.write_all(&cd).unwrap();
        buf.write_all(b"PK\x05\x06").unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf.write_all(&(entries.len() as u16).to_le_bytes())
            .unwrap();
        buf.write_all(&(entries.len() as u16).to_le_bytes())
            .unwrap();
        buf.write_all(&(cd.len() as u32).to_le_bytes()).unwrap();
        buf.write_all(&cd_off.to_le_bytes()).unwrap();
        buf.write_all(&0u16.to_le_bytes()).unwrap();
        buf
    }

    fn sha256_hex(data: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(data);
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn core_semver_normalizes_four_part_and_build_versions() {
        assert_eq!(core_semver("0.4.7.1"), "0.4.7");
        assert_eq!(core_semver("v0.4.7+1"), "0.4.7");
        assert_eq!(core_semver("0.4.5+st.2"), "0.4.5");
    }

    #[test]
    fn url_allowlist_restricts_webpatch_sources() {
        assert!(validate_web_patch_url(
            "https://ota.huyasi.top/dl/Apps/MoriTavern-WebPatch/MoriTavern-v0.4.7.2-webpatch.zip"
        )
        .is_ok());
        assert!(validate_web_patch_url(
            "https://evil.example.com/MoriTavern-v0.4.7.2-webpatch.zip"
        )
        .is_err());
        assert!(validate_web_patch_url(
            "https://ota.huyasi.top/dl/Apps/MoriTavern-WebPatch/evil.exe"
        )
        .is_err());
    }

    #[test]
    fn install_verify_and_rollback_web_patch_lifecycle() {
        let tmp = std::env::temp_dir().join(format!("mori-webpatch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let zip = build_zip(&[
            ("dist/index.html", b"<!doctype html><title>Patched</title>"),
            ("dist/assets/app.js", b"console.log('patched')"),
        ]);
        let sha = sha256_hex(&zip);
        let base = current_base_core();
        let patch_ver = format!("{base}.9");

        // Reject wrong SHA
        assert!(install_web_patch_bytes(&tmp, &zip, &"0".repeat(64), &patch_ver).is_err());
        // Reject incompatible base major.minor.patch
        assert!(install_web_patch_bytes(&tmp, &zip, &sha, "9.9.9.1").is_err());

        // Install valid patch
        let st = install_web_patch_bytes(&tmp, &zip, &sha, &patch_ver).unwrap();
        assert!(st.active);
        assert_eq!(st.patch_version.as_deref(), Some(patch_ver.as_str()));
        assert_eq!(st.file_count, 2);
        let dir = active_patch_dir_if_valid(&tmp).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("index.html")).unwrap(),
            "<!doctype html><title>Patched</title>"
        );

        // Rollback clears active patch cleanly
        let rolled = rollback_web_patch(&tmp).unwrap();
        assert!(!rolled.active);
        assert!(active_patch_dir_if_valid(&tmp).is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
