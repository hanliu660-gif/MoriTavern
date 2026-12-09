//! 森屿酒馆开放生态：扩展与皮肤工坊后端存储与校验服务（零新增外部依赖，Windows/Android 全通用）。
//! - 持久化根目录：`<data_dir>/extensions/`
//! - 支持两类包：`theme`（声明式皮肤令牌/字体/CSS）与 `widget`（沙箱 HTML/CSS/JS 小挂件）
//! - 支持三种安装方式：本地 `.zip`/`.json`、免 Git 的 GitHub/Gitee/HTTPS 直链（含来源域名审批与 SSRF 防护）、内置官方示例包
//! - 支持「安全模式（Safe Mode）」一键禁用全部第三方扩展与皮肤。
use crate::parsing::card_containers::read_zip_entries_filtered;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

const STATE_FILE: &str = "_state.json";
const MAX_PACK_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTRY_BYTES: usize = 2 * 1024 * 1024;

const BUILTIN_TRUSTED_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "codeload.github.com",
    "gitee.com",
    "gitlab.com",
    "ota.huyasi.top",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionKind {
    Theme,
    Widget,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ThemeManifestSpec {
    #[serde(default)]
    pub tokens: HashMap<String, String>,
    #[serde(default)]
    pub css_file: Option<String>,
    #[serde(default)]
    pub css: Option<String>,
    #[serde(default)]
    pub class_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: String,
    pub name: String,
    #[serde(default = "default_version")]
    pub version: String,
    pub kind: ExtensionKind,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    /// widget 类型的入口 HTML 相对路径（默认 index.html）
    #[serde(default)]
    pub entry: Option<String>,
    /// theme 类型的声明式令牌与 CSS
    #[serde(default)]
    pub theme: Option<ThemeManifestSpec>,
    /// 兼容顶层直接写 tokens/css 的单文件 .moritheme.json
    #[serde(default)]
    pub tokens: Option<HashMap<String, String>>,
    #[serde(default)]
    pub css: Option<String>,
}

fn default_version() -> String {
    "1.0.0".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledExtensionRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: ExtensionKind,
    pub author: String,
    pub description: String,
    pub permissions: Vec<String>,
    pub enabled: bool,
    pub installed_at: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_branch: Option<String>,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub theme_payload: Option<ThemeResolvedPayload>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeResolvedPayload {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tokens: HashMap<String, String>,
    pub css: String,
    #[serde(default)]
    pub class_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HubState {
    #[serde(default)]
    pub safe_mode: bool,
    #[serde(default)]
    pub trusted_origins: Vec<String>,
    #[serde(default)]
    pub items: HashMap<String, InstalledExtensionRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HubSnapshot {
    pub safe_mode: bool,
    pub trusted_origins: Vec<String>,
    pub extensions: Vec<InstalledExtensionRecord>,
    pub starters: Vec<StarterMeta>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StarterMeta {
    pub id: String,
    pub name: String,
    pub kind: ExtensionKind,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum UrlInstallOutcome {
    Installed {
        extension: InstalledExtensionRecord,
    },
    NeedsTrust {
        host: String,
        origin: String,
        message: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtensionEntryPayload {
    pub id: String,
    pub name: String,
    pub kind: ExtensionKind,
    pub html: Option<String>,
    pub theme: Option<ThemeResolvedPayload>,
}

fn extensions_root(data_dir: &Path) -> PathBuf {
    data_dir.join("extensions")
}

fn state_path(data_dir: &Path) -> PathBuf {
    extensions_root(data_dir).join(STATE_FILE)
}

pub fn load_state(data_dir: &Path) -> HubState {
    let p = state_path(data_dir);
    let Ok(raw) = fs::read_to_string(&p) else {
        return HubState::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_state(data_dir: &Path, state: &HubState) -> Result<(), String> {
    let root = extensions_root(data_dir);
    fs::create_dir_all(&root).map_err(|e| format!("创建扩展目录失败: {e}"))?;
    let json =
        serde_json::to_string_pretty(state).map_err(|e| format!("序列化扩展状态失败: {e}"))?;
    fs::write(state_path(data_dir), json).map_err(|e| format!("保存扩展状态失败: {e}"))
}

pub fn is_valid_extension_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() < 2 || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// 严格拦截路径穿越与绝对路径
pub fn sanitize_rel_path(raw: &str) -> Option<String> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./");
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains(':') {
        return None;
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// 剥离 GitHub/Gitee archive zip 自带的单层顶目录（如 `repo-main/manifest.json` → `manifest.json`）
pub fn strip_single_top_dir(
    entries: HashMap<String, Vec<u8>>,
) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut clean: HashMap<String, Vec<u8>> = HashMap::new();
    for (k, v) in entries {
        if k.ends_with('/') {
            continue;
        }
        let Some(safe) = sanitize_rel_path(&k) else {
            return Err(format!("扩展包内包含非法文件路径: {k}"));
        };
        clean.insert(safe, v);
    }
    if clean.contains_key("manifest.json") {
        return Ok(clean);
    }
    let first_segments: HashSet<String> = clean
        .keys()
        .filter_map(|k| k.split('/').next().map(str::to_string))
        .collect();
    let mut seg_iter = first_segments.into_iter();
    if let (Some(first), None) = (seg_iter.next(), seg_iter.next()) {
        let prefix = format!("{first}/");
        if clean.keys().all(|k| k.starts_with(&prefix)) {
            let mut stripped = HashMap::new();
            for (k, v) in clean {
                if let Some(rest) = k.strip_prefix(&prefix) {
                    if !rest.is_empty() {
                        stripped.insert(rest.to_string(), v);
                    }
                }
            }
            return Ok(stripped);
        }
    }
    Ok(clean)
}

fn validate_https_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw.trim())
        .map_err(|_| "链接格式无效，请输入完整的 https:// 地址".to_string())?;
    if url.scheme() != "https" {
        return Err("出于安全考虑，仅支持 https:// 来源链接".to_string());
    }
    let Some(host) = url.host_str() else {
        return Err("链接缺少有效域名".to_string());
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower == "0.0.0.0"
    {
        return Err("拒绝访问本机或内网地址".to_string());
    }
    if let Ok(ip) = lower.trim_matches(['[', ']']).parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
            }
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
        };
        if blocked {
            return Err("拒绝访问内网或回环 IP 地址".to_string());
        }
    }
    Ok(url)
}

pub fn is_host_trusted(host: &str, state: &HubState) -> bool {
    let lower = host.to_ascii_lowercase();
    BUILTIN_TRUSTED_HOSTS.iter().any(|h| *h == lower)
        || state
            .trusted_origins
            .iter()
            .any(|h| h.eq_ignore_ascii_case(&lower))
}

/// 免 Git 智能解析器：将 GitHub / Gitee 仓库主页自动转为官方分支 ZIP 归档候选地址。
pub fn resolve_download_candidates(
    raw_url: &str,
    branch: Option<&str>,
) -> Result<Vec<String>, String> {
    let url = validate_https_url(raw_url)?;
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let segs: Vec<&str> = url
        .path_segments()
        .map(|it| it.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let explicit_branch = branch.map(str::trim).filter(|s| !s.is_empty());

    // GitHub 仓库链接：https://github.com/owner/repo[.git][/tree/branch]
    if host == "github.com"
        && segs.len() >= 2
        && !segs.contains(&"releases")
        && !segs.contains(&"raw")
    {
        let owner = segs[0];
        let repo = segs[1].trim_end_matches(".git");
        let detected_branch = if segs.len() >= 4 && segs[2] == "tree" {
            Some(segs[3])
        } else {
            explicit_branch
        };
        if let Some(b) = detected_branch {
            return Ok(vec![format!(
                "https://codeload.github.com/{owner}/{repo}/zip/refs/heads/{b}"
            )]);
        }
        return Ok(vec![
            format!("https://codeload.github.com/{owner}/{repo}/zip/refs/heads/main"),
            format!("https://codeload.github.com/{owner}/{repo}/zip/refs/heads/master"),
        ]);
    }

    // Gitee 仓库链接：https://gitee.com/owner/repo[.git]
    if host == "gitee.com"
        && segs.len() >= 2
        && !segs.contains(&"releases")
        && !segs.contains(&"raw")
    {
        let owner = segs[0];
        let repo = segs[1].trim_end_matches(".git");
        let detected_branch = if segs.len() >= 4 && segs[2] == "tree" {
            Some(segs[3])
        } else {
            explicit_branch
        };
        if let Some(b) = detected_branch {
            return Ok(vec![format!(
                "https://gitee.com/{owner}/{repo}/repository/archive/{b}.zip"
            )]);
        }
        return Ok(vec![
            format!("https://gitee.com/{owner}/{repo}/repository/archive/main.zip"),
            format!("https://gitee.com/{owner}/{repo}/repository/archive/master.zip"),
        ]);
    }

    Ok(vec![url.to_string()])
}

fn validate_theme_tokens(tokens: &HashMap<String, String>) -> HashMap<String, String> {
    let mut safe = HashMap::new();
    for (k, v) in tokens {
        if k.starts_with("--")
            && k.len() <= 64
            && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !v.contains("</style")
            && v.len() <= 256
        {
            safe.insert(k.clone(), v.clone());
        }
    }
    safe
}

fn install_from_files(
    data_dir: &Path,
    files: HashMap<String, Vec<u8>>,
    source_type: &str,
    source_url: Option<String>,
    source_branch: Option<String>,
) -> Result<InstalledExtensionRecord, String> {
    let manifest_bytes = files
        .get("manifest.json")
        .ok_or_else(|| "扩展包根目录缺少 manifest.json".to_string())?;
    if let Ok(raw_val) = serde_json::from_slice::<serde_json::Value>(manifest_bytes) {
        if let Some(obj) = raw_val.as_object() {
            let missing_mori_keys = !obj.contains_key("id") || !obj.contains_key("kind");
            let looks_like_st_ext = obj.contains_key("display_name")
                || obj.contains_key("loading_order")
                || (obj.contains_key("js") && missing_mori_keys);
            if missing_mori_keys && looks_like_st_ext {
                let st_name = obj
                    .get("display_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("该扩展");
                return Err(format!(
                    "「{st_name}」是 SillyTavern（ST）原生网页插件（manifest 含 display_name/js，无森屿 id/kind），因宿主界面架构不同无法直接安装。森屿工坊仅支持 MoriTavern 主题皮肤（theme）与沙箱挂件（widget）扩展。"
                ));
            }
        }
    }
    let manifest: ExtensionManifest = serde_json::from_slice(manifest_bytes)
        .map_err(|e| format!("manifest.json 解析失败: {e}"))?;
    if !is_valid_extension_id(&manifest.id) {
        return Err("manifest.id 须由 2–64 位小写字母/数字/连字符组成，且以字母开头".to_string());
    }
    if manifest.name.trim().is_empty() {
        return Err("manifest.name 不能为空".to_string());
    }

    let dest_dir = extensions_root(data_dir).join(&manifest.id);
    if dest_dir.exists() {
        fs::remove_dir_all(&dest_dir).map_err(|e| format!("清理旧版本目录失败: {e}"))?;
    }
    fs::create_dir_all(&dest_dir).map_err(|e| format!("创建扩展安装目录失败: {e}"))?;

    for (rel, content) in &files {
        let Some(safe_rel) = sanitize_rel_path(rel) else {
            return Err(format!("拒绝写入非法路径: {rel}"));
        };
        let target = dest_dir.join(&safe_rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建子目录失败: {e}"))?;
        }
        fs::write(&target, content).map_err(|e| format!("写入文件 {safe_rel} 失败: {e}"))?;
    }

    let theme_payload = if manifest.kind == ExtensionKind::Theme {
        let spec = manifest.theme.clone().unwrap_or_default();
        let mut tokens = manifest.tokens.clone().unwrap_or_default();
        tokens.extend(spec.tokens);
        let safe_tokens = validate_theme_tokens(&tokens);
        let mut css = spec
            .css
            .or_else(|| manifest.css.clone())
            .unwrap_or_default();
        if let Some(css_file) = spec.css_file {
            if let Some(safe_css) = sanitize_rel_path(&css_file) {
                if let Some(bytes) = files.get(&safe_css) {
                    if let Ok(text) = String::from_utf8(bytes.clone()) {
                        if !css.is_empty() {
                            css.push('\n');
                        }
                        css.push_str(&text);
                    }
                }
            }
        }
        Some(ThemeResolvedPayload {
            id: manifest.id.clone(),
            name: manifest.name.trim().to_string(),
            description: manifest.description.trim().to_string(),
            tokens: safe_tokens,
            css,
            class_name: spec.class_name,
        })
    } else {
        let entry = manifest.entry.as_deref().unwrap_or("index.html");
        let safe_entry =
            sanitize_rel_path(entry).ok_or_else(|| format!("widget 入口路径无效: {entry}"))?;
        if !files.contains_key(&safe_entry) {
            return Err(format!("widget 扩展缺少入口文件: {safe_entry}"));
        }
        None
    };

    let record = InstalledExtensionRecord {
        id: manifest.id.clone(),
        name: manifest.name.trim().to_string(),
        version: manifest.version.trim().to_string(),
        kind: manifest.kind,
        author: manifest.author.trim().to_string(),
        description: manifest.description.trim().to_string(),
        permissions: manifest.permissions,
        enabled: true,
        installed_at: chrono::Utc::now().to_rfc3339(),
        source_url,
        source_branch,
        source_type: source_type.to_string(),
        theme_payload,
    };

    let mut state = load_state(data_dir);
    state.items.insert(record.id.clone(), record.clone());
    save_state(data_dir, &state)?;
    Ok(record)
}

/// 从原始字节安装（自动识别 `.zip` 归档或单文件 `.json` 主题清单）
pub fn install_from_bytes(
    data_dir: &Path,
    bytes: &[u8],
    source_type: &str,
    source_url: Option<String>,
    source_branch: Option<String>,
) -> Result<InstalledExtensionRecord, String> {
    if bytes.is_empty() {
        return Err("上传的文件为空".to_string());
    }
    if bytes.len() > MAX_PACK_BYTES {
        return Err(format!(
            "扩展包超过体积上限（最大 {} MB）",
            MAX_PACK_BYTES / (1024 * 1024)
        ));
    }
    // ZIP 魔数 PK\x03\x04
    if bytes.len() >= 4 && &bytes[..4] == b"PK\x03\x04" {
        let raw_entries =
            read_zip_entries_filtered(bytes, MAX_ENTRY_BYTES, MAX_PACK_BYTES, |_| true)?;
        let normalized = strip_single_top_dir(raw_entries)?;
        return install_from_files(data_dir, normalized, source_type, source_url, source_branch);
    }
    // 单文件 JSON 清单（如 .moritheme.json）
    let parsed: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("无法识别文件格式（请提供 .zip 扩展包或 .json 主题清单）: {e}"))?;
    if !parsed.is_object() {
        return Err("JSON 主题清单必须为对象".to_string());
    }
    let mut files = HashMap::new();
    files.insert("manifest.json".to_string(), bytes.to_vec());
    install_from_files(data_dir, files, source_type, source_url, source_branch)
}

pub async fn install_from_url(
    data_dir: &Path,
    raw_url: &str,
    branch: Option<&str>,
    trust_origin: bool,
) -> Result<UrlInstallOutcome, String> {
    let url = validate_https_url(raw_url)?;
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let origin = format!("https://{host}");
    let mut state = load_state(data_dir);

    if !is_host_trusted(&host, &state) {
        if !trust_origin {
            return Ok(UrlInstallOutcome::NeedsTrust {
                host: host.clone(),
                origin,
                message: format!(
                    "来源域名「{host}」不在默认可信列表中。请确认你信任该作者后再放行下载。"
                ),
            });
        }
        state.trusted_origins.push(host.clone());
        save_state(data_dir, &state)?;
    }

    let candidates = resolve_download_candidates(raw_url, branch)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("MoriTavern/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("构造下载客户端失败: {e}"))?;

    let mut last_err = "未能从链接获取扩展包".to_string();
    for candidate in candidates {
        let resp = match client.get(&candidate).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("网络下载失败: {e}");
                continue;
            }
        };
        if !resp.status().is_success() {
            last_err = format!("远端返回 HTTP {}", resp.status().as_u16());
            continue;
        }
        let bytes = match resp.bytes().await {
            Ok(b) => b,
            Err(e) => {
                last_err = format!("读取下载内容失败: {e}");
                continue;
            }
        };
        let rec = install_from_bytes(
            data_dir,
            &bytes,
            "url",
            Some(raw_url.trim().to_string()),
            branch
                .map(|b| b.trim().to_string())
                .filter(|b| !b.is_empty()),
        )?;
        return Ok(UrlInstallOutcome::Installed { extension: rec });
    }
    Err(last_err)
}

pub fn list_starters() -> Vec<StarterMeta> {
    vec![
        StarterMeta {
            id: "mori-parchment-theme".to_string(),
            name: "森屿典藏 · 焦糖羊皮纸（官方皮肤示例）".to_string(),
            kind: ExtensionKind::Theme,
            description:
                "声明式皮肤包模板：一键给界面换上焦糖琥珀与深焙咖啡高对比配色，可作为自制主题参考。"
                    .to_string(),
        },
        StarterMeta {
            id: "mori-trpg-dice".to_string(),
            name: "跑团骰子小挂件（官方 Widget 示例）".to_string(),
            kind: ExtensionKind::Widget,
            description:
                "沙箱小挂件模板：支持 d4/d6/d20/d100 与自定义表达式，一键将检定结果插入聊天输入框。"
                    .to_string(),
        },
    ]
}

pub fn install_starter(
    data_dir: &Path,
    starter_id: &str,
) -> Result<InstalledExtensionRecord, String> {
    match starter_id {
        "mori-parchment-theme" => {
            let manifest = serde_json::json!({
                "id": "mori-parchment-theme",
                "name": "森屿典藏 · 焦糖羊皮纸",
                "version": "1.0.0",
                "kind": "theme",
                "author": "MoriTavern 官方示例",
                "description": "温暖焦糖与古籍墨迹风声明式主题示例包，展示如何覆盖 --sv-* 令牌与自定义 CSS。",
                "permissions": ["theme:tokens", "theme:css"],
                "theme": {
                    "tokens": {
                        "--sv-accent": "#a85d1a",
                        "--sv-accent-strong": "#86460f",
                        "--sv-surface": "#f7eedc",
                        "--sv-surface-2": "#efe1c6",
                        "--sv-ink": "#291c10",
                        "--sv-muted": "#6c553d",
                        "--sv-line": "#cbb38c"
                    },
                    "css": ":root[data-theme=\"mori-parchment-theme\"] .sv-main { background: linear-gradient(180deg, #faf3e4 0%, #f0e2c7 100%); }"
                }
            });
            let mut files = HashMap::new();
            files.insert(
                "manifest.json".to_string(),
                serde_json::to_vec_pretty(&manifest)
                    .map_err(|e| format!("序列化示例 manifest 失败: {e}"))?,
            );
            install_from_files(data_dir, files, "starter", None, None)
        }
        "mori-trpg-dice" => {
            let manifest = serde_json::json!({
                "id": "mori-trpg-dice",
                "name": "跑团骰子小挂件",
                "version": "1.0.0",
                "kind": "widget",
                "author": "MoriTavern 官方示例",
                "description": "支持 d4 / d6 / d10 / d20 / d100 检定，并可将结果一键填入聊天输入框。",
                "permissions": ["ui:toast", "chat:insert-input"],
                "entry": "index.html"
            });
            let html = r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<style>
  body { margin:0; padding:14px; font-family:system-ui,-apple-system,sans-serif; background:#f7f1e3; color:#2b1e12; }
  h3 { margin:0 0 8px; font-size:15px; }
  .row { display:flex; flex-wrap:wrap; gap:8px; margin-bottom:10px; }
  button { border:1px solid #b59d74; background:#fffaf0; color:#2b1e12; border-radius:8px; padding:7px 12px; font-weight:700; cursor:pointer; }
  button.primary { background:#c69638; color:#231604; border-color:#755110; }
  .out { padding:12px; border-radius:10px; background:#efe2c8; border:1px solid #c7b089; font-size:14px; min-height:46px; }
  .hist { margin-top:10px; font-size:12px; color:#6c553d; max-height:130px; overflow:auto; }
</style>
</head>
<body>
  <h3>🎲 森屿 TRPG 快捷投骰</h3>
  <div class="row">
    <button onclick="roll(4)">1d4</button>
    <button onclick="roll(6)">1d6</button>
    <button onclick="roll(10)">1d10</button>
    <button onclick="roll(20)">1d20</button>
    <button onclick="roll(100)">1d100</button>
  </div>
  <div class="out" id="out">点击上方按钮开始检定…</div>
  <div class="row" style="margin-top:10px;">
    <button class="primary" onclick="sendToInput()">填入聊天输入框</button>
  </div>
  <div class="hist" id="hist"></div>
  <script>
    let lastText = '';
    const logs = [];
    function roll(sides) {
      const val = Math.floor(Math.random() * sides) + 1;
      const tag = sides === 20 && val === 20 ? '（大成功！）' : (sides === 20 && val === 1 ? '（大失败！）' : '');
      lastText = `[投骰 1d${sides}] 结果：${val}${tag}`;
      document.getElementById('out').textContent = lastText;
      logs.unshift(lastText);
      document.getElementById('hist').textContent = logs.slice(0, 6).join(' · ');
    }
    function sendToInput() {
      if (!lastText) return;
      parent.postMessage({ channel: 'mori-widget', type: 'insert-input', text: lastText }, '*');
    }
  </script>
</body>
</html>"#;
            let mut files = HashMap::new();
            files.insert(
                "manifest.json".to_string(),
                serde_json::to_vec_pretty(&manifest)
                    .map_err(|e| format!("序列化示例 manifest 失败: {e}"))?,
            );
            files.insert("index.html".to_string(), html.as_bytes().to_vec());
            install_from_files(data_dir, files, "starter", None, None)
        }
        _ => Err(format!("未知的官方示例包: {starter_id}")),
    }
}

pub fn snapshot(data_dir: &Path) -> HubSnapshot {
    let state = load_state(data_dir);
    let mut extensions: Vec<InstalledExtensionRecord> = state.items.into_values().collect();
    extensions.sort_by(|a, b| a.name.cmp(&b.name));
    HubSnapshot {
        safe_mode: state.safe_mode,
        trusted_origins: state.trusted_origins,
        extensions,
        starters: list_starters(),
    }
}

pub fn set_enabled(
    data_dir: &Path,
    id: &str,
    enabled: bool,
) -> Result<InstalledExtensionRecord, String> {
    let mut state = load_state(data_dir);
    let item = state
        .items
        .get_mut(id)
        .ok_or_else(|| format!("未找到扩展: {id}"))?;
    item.enabled = enabled;
    let out = item.clone();
    save_state(data_dir, &state)?;
    Ok(out)
}

pub fn set_safe_mode(data_dir: &Path, enabled: bool) -> Result<HubSnapshot, String> {
    let mut state = load_state(data_dir);
    state.safe_mode = enabled;
    save_state(data_dir, &state)?;
    Ok(snapshot(data_dir))
}

pub fn uninstall(data_dir: &Path, id: &str) -> Result<(), String> {
    if !is_valid_extension_id(id) {
        return Err("非法扩展 ID".to_string());
    }
    let mut state = load_state(data_dir);
    if state.items.remove(id).is_none() {
        return Err(format!("未找到扩展: {id}"));
    }
    let dir = extensions_root(data_dir).join(id);
    if dir.exists() {
        let _ = fs::remove_dir_all(&dir);
    }
    save_state(data_dir, &state)
}

pub fn load_entry(data_dir: &Path, id: &str) -> Result<ExtensionEntryPayload, String> {
    if !is_valid_extension_id(id) {
        return Err("非法扩展 ID".to_string());
    }
    let state = load_state(data_dir);
    let item = state
        .items
        .get(id)
        .ok_or_else(|| format!("未找到扩展: {id}"))?;
    if item.kind == ExtensionKind::Theme {
        return Ok(ExtensionEntryPayload {
            id: item.id.clone(),
            name: item.name.clone(),
            kind: ExtensionKind::Theme,
            html: None,
            theme: item.theme_payload.clone(),
        });
    }
    let dir = extensions_root(data_dir).join(id);
    let manifest_raw = fs::read_to_string(dir.join("manifest.json"))
        .map_err(|e| format!("读取扩展清单失败: {e}"))?;
    let manifest: ExtensionManifest =
        serde_json::from_str(&manifest_raw).map_err(|e| format!("解析扩展清单失败: {e}"))?;
    let entry = manifest.entry.as_deref().unwrap_or("index.html");
    let safe_entry = sanitize_rel_path(entry).ok_or_else(|| "非法入口路径".to_string())?;
    let html = fs::read_to_string(dir.join(safe_entry))
        .map_err(|e| format!("读取挂件入口 HTML 失败: {e}"))?;
    Ok(ExtensionEntryPayload {
        id: item.id.clone(),
        name: item.name.clone(),
        kind: ExtensionKind::Widget,
        html: Some(html),
        theme: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ids_paths_and_ssrf_guard() {
        assert!(is_valid_extension_id("mori-parchment-theme"));
        assert!(!is_valid_extension_id("../evil"));
        assert!(!is_valid_extension_id("UPPER"));
        assert_eq!(
            sanitize_rel_path("./dir/a.html").as_deref(),
            Some("dir/a.html")
        );
        assert!(sanitize_rel_path("../secret.txt").is_none());
        assert!(sanitize_rel_path("/etc/passwd").is_none());
        assert!(validate_https_url("http://github.com/a/b").is_err());
        assert!(validate_https_url("https://127.0.0.1/x.zip").is_err());
        assert!(validate_https_url("https://192.168.1.5/x.zip").is_err());
        assert!(validate_https_url("https://github.com/hanliu660-gif/MoriTavern").is_ok());
    }

    #[test]
    fn resolves_github_and_gitee_repo_urls_without_git() {
        let gh = resolve_download_candidates("https://github.com/demo/theme-pack", None).unwrap();
        assert_eq!(
            gh,
            vec![
                "https://codeload.github.com/demo/theme-pack/zip/refs/heads/main",
                "https://codeload.github.com/demo/theme-pack/zip/refs/heads/master",
            ]
        );
        let gh_branch =
            resolve_download_candidates("https://github.com/demo/theme-pack", Some("dev")).unwrap();
        assert_eq!(
            gh_branch,
            vec!["https://codeload.github.com/demo/theme-pack/zip/refs/heads/dev"]
        );
        let gitee =
            resolve_download_candidates("https://gitee.com/demo/mori-ext", Some("v2")).unwrap();
        assert_eq!(
            gitee,
            vec!["https://gitee.com/demo/mori-ext/repository/archive/v2.zip"]
        );
    }

    #[test]
    fn installs_starters_toggles_safe_mode_and_uninstalls() {
        let tmp = std::env::temp_dir().join(format!("mori_ext_hub_{}", uuid::Uuid::new_v4()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let t = install_starter(&tmp, "mori-parchment-theme").unwrap();
        assert_eq!(t.kind, ExtensionKind::Theme);
        assert!(t.theme_payload.is_some());

        let w = install_starter(&tmp, "mori-trpg-dice").unwrap();
        assert_eq!(w.kind, ExtensionKind::Widget);
        let entry = load_entry(&tmp, &w.id).unwrap();
        assert!(entry.html.unwrap().contains("1d20"));

        let snap = set_safe_mode(&tmp, true).unwrap();
        assert!(snap.safe_mode);
        assert_eq!(snap.extensions.len(), 2);

        let toggled = set_enabled(&tmp, &t.id, false).unwrap();
        assert!(!toggled.enabled);

        uninstall(&tmp, &w.id).unwrap();
        assert_eq!(snapshot(&tmp).extensions.len(), 1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_sillytavern_native_extension_manifest_with_clear_guidance() {
        let tmp = std::env::temp_dir().join(format!("mori_ext_st_{}", uuid::Uuid::new_v4()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let mut files = HashMap::new();
        files.insert(
            "manifest.json".to_string(),
            br#"{"display_name":"BetterTavern UI","loading_order":1,"js":"index.js","version":"0.5.4"}"#
                .to_vec(),
        );
        let err = install_from_files(&tmp, files, "url", None, None).unwrap_err();
        assert!(err.contains("SillyTavern"), "unexpected error: {err}");
        assert!(err.contains("BetterTavern UI"), "unexpected error: {err}");
        let _ = fs::remove_dir_all(&tmp);
    }
}
