//! 应用内手动触发的下载、SHA-256 强制校验与双端覆盖升级服务。
//!
//! 安全边界：
//! - 绝不静默启动：仅当用户在「关于」页主动点击「一键下载并升级」时才发起下载；
//! - 下载来源白名单：仅允许 `https://ota.huyasi.top/dl/Apps/MoriTavern-{Windows,Android}/`
//!   与 `https://github.com/hanliu660-gif/MoriTavern/releases/download/`；
//! - 强制校验 64 位 SHA-256：校验不通过立即删除临时文件并报错中止；
//! - 覆盖范围严格受限：
//!   * Windows：只替换当前运行中的便携版 exe（改名让位为 `*.old.exe` 后放新 exe 并重启），
//!     不触碰用户数据目录；开发环境（`target/debug` 或独立 `mori-server.exe`）自动拒绝覆盖；
//!   * Android：仅写入应用私有 `cacheDir/updates/`，经 `FileProvider` 拉起系统原生安装确认弹窗。

use crate::parsing::card_containers::read_zip_entries_filtered;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_PACKAGE_BYTES: u64 = 160 * 1024 * 1024;
const MAX_WINDOWS_EXE_BYTES: usize = 140 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePlatform {
    Windows,
    Android,
    Macos,
    Linux,
    Ios,
    HarmonyOs,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhase {
    Idle,
    Downloading,
    Verifying,
    Ready,
    NeedPermission,
    Applying,
    Restarting,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppUpdateStatus {
    pub platform: UpdatePlatform,
    pub can_apply_in_app: bool,
    pub capability_note: Option<String>,
    pub phase: UpdatePhase,
    pub version: Option<String>,
    pub file_name: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: f32,
    pub speed_bps: u64,
    pub expected_sha256: Option<String>,
    pub verified_sha256: Option<String>,
    pub message: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StartUpdateRequest {
    pub url: String,
    pub expected_sha256: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplyUpdateResponse {
    pub ok: bool,
    pub action: String,
    pub message: String,
}

struct JobState {
    phase: UpdatePhase,
    version: Option<String>,
    file_name: Option<String>,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    percent: f32,
    speed_bps: u64,
    expected_sha256: Option<String>,
    verified_sha256: Option<String>,
    staged_path: Option<PathBuf>,
    message: Option<String>,
    error: Option<String>,
    generation: u64,
}

impl Default for JobState {
    fn default() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            version: None,
            file_name: None,
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0.0,
            speed_bps: 0,
            expected_sha256: None,
            verified_sha256: None,
            staged_path: None,
            message: None,
            error: None,
            generation: 0,
        }
    }
}

static STATE: OnceLock<Mutex<JobState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<JobState> {
    STATE.get_or_init(|| Mutex::new(JobState::default()))
}

pub fn detect_platform() -> UpdatePlatform {
    #[cfg(target_os = "android")]
    {
        UpdatePlatform::Android
    }
    #[cfg(all(windows, not(target_os = "android")))]
    {
        UpdatePlatform::Windows
    }
    #[cfg(target_os = "macos")]
    {
        UpdatePlatform::Macos
    }
    #[cfg(target_os = "ios")]
    {
        UpdatePlatform::Ios
    }
    #[cfg(target_env = "ohos")]
    {
        UpdatePlatform::HarmonyOs
    }
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        UpdatePlatform::Linux
    }
    #[cfg(not(any(
        windows,
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "linux",
        target_env = "ohos",
    )))]
    {
        UpdatePlatform::Unsupported
    }
}

fn manual_update_guidance(platform: UpdatePlatform) -> &'static str {
    match platform {
        UpdatePlatform::Macos => "macOS 请从官网下载中心获取最新 .dmg 安装包覆盖升级",
        UpdatePlatform::Linux => "Linux 请从官网下载中心获取最新 .AppImage / .deb / .rpm",
        UpdatePlatform::Ios => "iOS 请通过侧载工具安装新版 .ipa",
        UpdatePlatform::HarmonyOs => "鸿蒙请通过签名工具安装新版 .hap",
        UpdatePlatform::Windows | UpdatePlatform::Android | UpdatePlatform::Unsupported => {
            "当前平台暂仅支持浏览器下载更新"
        }
    }
}

/// 判定当前进程是否支持应用内覆盖升级（开发环境/独立 server 进程安全拒绝，避免误覆盖开发构建）。
pub fn check_self_update_capability(
    platform: UpdatePlatform,
    exe_path: Option<&Path>,
) -> (bool, Option<String>) {
    match platform {
        UpdatePlatform::Android => (true, None),
        UpdatePlatform::Windows => {
            let Some(exe) = exe_path else {
                return (
                    false,
                    Some("无法定位当前程序路径，请使用浏览器下载覆盖".into()),
                );
            };
            let lower = exe.to_string_lossy().replace('\\', "/").to_lowercase();
            let file_name = exe
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if file_name.starts_with("mori-server") {
                return (
                    false,
                    Some(
                        "当前为独立后端开发模式，请使用正式便携版 MoriTavern.exe 体验一键覆盖升级"
                            .into(),
                    ),
                );
            }
            if lower.contains("/target/debug/") || lower.contains("/target/release/") {
                return (
                    false,
                    Some("当前运行于源码构建目录，已自动禁用自覆盖保护开发环境".into()),
                );
            }
            let Some(parent) = exe.parent() else {
                return (false, Some("无法确定便携版所在目录".into()));
            };
            // 轻量可写性探测
            let probe = parent.join(".moritavern-update-probe.tmp");
            match std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&probe)
            {
                Ok(_) => {
                    let _ = std::fs::remove_file(&probe);
                    (true, None)
                }
                Err(_) => (
                    false,
                    Some(
                        "当前程序目录无写入权限，请将便携版移到非系统保护目录或用浏览器手动更新"
                            .into(),
                    ),
                ),
            }
        }
        UpdatePlatform::Macos
        | UpdatePlatform::Linux
        | UpdatePlatform::Ios
        | UpdatePlatform::HarmonyOs
        | UpdatePlatform::Unsupported => (false, Some(manual_update_guidance(platform).into())),
    }
}

/// 严格校验下载地址白名单：仅放行官方 Huyasi OTA 与 GitHub Releases HTTPS 链接。
pub fn validate_update_url(raw_url: &str, platform: UpdatePlatform) -> Result<String, String> {
    let url = raw_url.trim();
    if url.is_empty() {
        return Err("下载地址不能为空".into());
    }
    if url.bytes().any(|b| b < 0x20 || b == 0x7f) || url.contains("..") {
        return Err("下载地址包含非法字符".into());
    }
    if !url.starts_with("https://") {
        return Err("仅允许 HTTPS 官方更新链接".into());
    }
    let lower = url.to_lowercase();
    let expected_ext = match platform {
        UpdatePlatform::Windows => ".zip",
        UpdatePlatform::Android => ".apk",
        UpdatePlatform::Macos
        | UpdatePlatform::Linux
        | UpdatePlatform::Ios
        | UpdatePlatform::HarmonyOs => return Err(manual_update_guidance(platform).into()),
        UpdatePlatform::Unsupported => return Err("当前平台不支持应用内覆盖升级".into()),
    };
    let clean_path = lower.split('?').next().unwrap_or(&lower);
    if !clean_path.ends_with(expected_ext) {
        return Err(format!("安装包后缀不匹配（期望 {expected_ext}）"));
    }

    let allowed_prefixes: &[&str] = match platform {
        UpdatePlatform::Windows => &[
            "https://ota.huyasi.top/dl/apps/moritavern-windows/",
            "https://github.com/hanliu660-gif/moritavern/releases/download/",
        ],
        UpdatePlatform::Android => &[
            "https://ota.huyasi.top/dl/apps/moritavern-android/",
            "https://github.com/hanliu660-gif/moritavern/releases/download/",
        ],
        UpdatePlatform::Macos
        | UpdatePlatform::Linux
        | UpdatePlatform::Ios
        | UpdatePlatform::HarmonyOs
        | UpdatePlatform::Unsupported => &[],
    };
    if !allowed_prefixes.iter().any(|p| lower.starts_with(p)) {
        return Err(
            "拒绝非官方白名单更新地址（仅允许 ota.huyasi.top 与官方 GitHub Releases）".into(),
        );
    }
    Ok(url.to_string())
}

/// 强制校验 64 位十六进制 SHA-256 摘要，返回规范化小写串。
pub fn validate_sha256_hex(raw: &str) -> Result<String, String> {
    let s = raw.trim().to_lowercase();
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("缺少合法的 64 位 SHA-256 校验值，已拒绝下载".into());
    }
    Ok(s)
}

pub fn get_status() -> AppUpdateStatus {
    let platform = detect_platform();
    let exe = std::env::current_exe().ok();
    let (can_apply_in_app, capability_note) =
        check_self_update_capability(platform, exe.as_deref());
    let st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    AppUpdateStatus {
        platform,
        can_apply_in_app,
        capability_note,
        phase: st.phase,
        version: st.version.clone(),
        file_name: st.file_name.clone(),
        downloaded_bytes: st.downloaded_bytes,
        total_bytes: st.total_bytes,
        percent: st.percent,
        speed_bps: st.speed_bps,
        expected_sha256: st.expected_sha256.clone(),
        verified_sha256: st.verified_sha256.clone(),
        message: st.message.clone(),
        error: st.error.clone(),
    }
}

pub fn reset_state() -> AppUpdateStatus {
    let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = st.staged_path.take() {
        let _ = std::fs::remove_file(p);
    }
    let next_gen = st.generation.wrapping_add(1);
    *st = JobState {
        generation: next_gen,
        ..Default::default()
    };
    drop(st);
    get_status()
}

/// 启动后台流式下载、SHA-256 校验与暂存。
pub fn start_download(req: StartUpdateRequest) -> Result<AppUpdateStatus, String> {
    let platform = detect_platform();
    let exe = std::env::current_exe().ok();
    let (can_apply, cap_note) = check_self_update_capability(platform, exe.as_deref());
    if !can_apply {
        return Err(cap_note.unwrap_or_else(|| "当前运行环境不支持应用内覆盖升级".into()));
    }

    let url = validate_update_url(&req.url, platform)?;
    let expected_sha = validate_sha256_hex(&req.expected_sha256)?;
    let file_name = req
        .file_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| url.rsplit('/').next().map(str::to_string));

    let generation = {
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        if matches!(st.phase, UpdatePhase::Downloading | UpdatePhase::Verifying) {
            return Err("正在下载更新中，请稍候".into());
        }
        if let Some(prev) = st.staged_path.take() {
            let _ = std::fs::remove_file(prev);
        }
        st.generation = st.generation.wrapping_add(1);
        st.phase = UpdatePhase::Downloading;
        st.version = req.version.clone();
        st.file_name = file_name.clone();
        st.downloaded_bytes = 0;
        st.total_bytes = None;
        st.percent = 0.0;
        st.speed_bps = 0;
        st.expected_sha256 = Some(expected_sha.clone());
        st.verified_sha256 = None;
        st.message = Some("正在连接更新服务器…".into());
        st.error = None;
        st.generation
    };

    tokio::spawn(async move {
        if let Err(err) = run_download_job(generation, platform, url, expected_sha).await {
            let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
            if st.generation == generation {
                st.phase = UpdatePhase::Error;
                st.error = Some(err.clone());
                st.message = Some(err);
                st.speed_bps = 0;
            }
        }
    });

    Ok(get_status())
}

fn resolve_download_dir(platform: UpdatePlatform) -> Result<PathBuf, String> {
    match platform {
        UpdatePlatform::Android => {
            #[cfg(target_os = "android")]
            {
                let dir = crate::services::native_bridge_android::get_update_cache_dir()?;
                let p = PathBuf::from(dir);
                std::fs::create_dir_all(&p).map_err(|e| format!("创建更新缓存目录失败: {e}"))?;
                Ok(p)
            }
            #[cfg(not(target_os = "android"))]
            {
                Err("非 Android 环境".into())
            }
        }
        UpdatePlatform::Windows => {
            let dir = std::env::temp_dir().join("moritavern-updates");
            std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时更新目录失败: {e}"))?;
            Ok(dir)
        }
        UpdatePlatform::Macos
        | UpdatePlatform::Linux
        | UpdatePlatform::Ios
        | UpdatePlatform::HarmonyOs => Err(manual_update_guidance(platform).into()),
        UpdatePlatform::Unsupported => Err("当前平台不支持应用内更新".into()),
    }
}

async fn run_download_job(
    generation: u64,
    platform: UpdatePlatform,
    url: String,
    expected_sha: String,
) -> Result<(), String> {
    let dl_dir = resolve_download_dir(platform)?;
    let part_path = dl_dir.join(format!("update-{generation}.part"));
    let _ = std::fs::remove_file(&part_path);

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .user_agent(format!("MoriTavern-Updater/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化下载客户端失败: {e}"))?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("下载连接失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("更新服务器返回状态 {}", resp.status().as_u16()));
    }

    let total_bytes = resp.content_length();
    if let Some(len) = total_bytes {
        if len > MAX_PACKAGE_BYTES {
            return Err("更新包体积异常超出安全上限，已中止".into());
        }
    }
    {
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        if st.generation != generation {
            return Ok(());
        }
        st.total_bytes = total_bytes;
        st.message = Some("正在下载安装包…".into());
    }

    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|e| format!("创建临时安装包失败: {e}"))?;
    let mut hasher = Sha256::new();
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let started = Instant::now();
    let mut last_tick = Instant::now();

    use tokio::io::AsyncWriteExt;
    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = std::fs::remove_file(&part_path);
                return Err(format!("下载中断: {e}"));
            }
        };
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_PACKAGE_BYTES {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err("下载数据超过安全上限，已自动删除临时文件".into());
        }
        hasher.update(&chunk);
        if let Err(e) = file.write_all(&chunk).await {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err(format!("写入临时安装包失败: {e}"));
        }

        if last_tick.elapsed() >= Duration::from_millis(160) {
            last_tick = Instant::now();
            let elapsed_s = started.elapsed().as_secs_f64().max(0.05);
            let speed = (downloaded as f64 / elapsed_s) as u64;
            let pct = total_bytes
                .filter(|&t| t > 0)
                .map(|t| ((downloaded as f64 / t as f64) * 100.0).min(100.0) as f32)
                .unwrap_or(0.0);
            let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
            if st.generation != generation {
                drop(file);
                let _ = std::fs::remove_file(&part_path);
                return Ok(());
            }
            st.downloaded_bytes = downloaded;
            st.percent = pct;
            st.speed_bps = speed;
        }
    }
    file.flush()
        .await
        .map_err(|e| format!("落盘临时安装包失败: {e}"))?;
    drop(file);

    {
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        if st.generation != generation {
            let _ = std::fs::remove_file(&part_path);
            return Ok(());
        }
        st.downloaded_bytes = downloaded;
        st.percent = 100.0;
        st.speed_bps = 0;
        st.phase = UpdatePhase::Verifying;
        st.message = Some("下载完成，正在核对 SHA-256 完整性并解包…".into());
    }

    let computed_sha = hex_lower(&hasher.finalize());
    if computed_sha != expected_sha {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!(
            "SHA-256 校验失败（已删除异常安装包）：期望 {}…，实际 {}…",
            &expected_sha[..12],
            &computed_sha[..12]
        ));
    }

    let staged_path =
        tokio::task::spawn_blocking(move || stage_verified_package(platform, &part_path))
            .await
            .map_err(|e| format!("解包校验线程异常: {e}"))??;

    let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    if st.generation != generation {
        let _ = std::fs::remove_file(&staged_path);
        return Ok(());
    }
    st.phase = UpdatePhase::Ready;
    st.verified_sha256 = Some(computed_sha);
    st.staged_path = Some(staged_path);
    st.message = Some(match platform {
        UpdatePlatform::Windows => "SHA-256 校验通过，新版程序已就绪，点击即可覆盖并重启".into(),
        UpdatePlatform::Android => {
            "SHA-256 校验通过，新版 APK 已就绪，点击即可拉起系统覆盖安装".into()
        }
        UpdatePlatform::Macos
        | UpdatePlatform::Linux
        | UpdatePlatform::Ios
        | UpdatePlatform::HarmonyOs
        | UpdatePlatform::Unsupported => "就绪".into(),
    });
    Ok(())
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// 从已通过 SHA-256 校验的 ZIP 中提取 Windows `MoriTavern.exe` 字节（纯函数，便于单测）。
pub fn extract_windows_exe_from_zip(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let entries = read_zip_entries_filtered(
        zip_bytes,
        MAX_WINDOWS_EXE_BYTES,
        MAX_WINDOWS_EXE_BYTES,
        |path| {
            let lower = path.to_lowercase();
            lower == "moritavern.exe" || lower.ends_with("/moritavern.exe")
        },
    )
    .map_err(|e| format!("解析 Windows 更新压缩包失败: {e}"))?;

    let (_, exe_bytes) = entries
        .into_iter()
        .next()
        .ok_or_else(|| "更新包中未找到 MoriTavern.exe".to_string())?;

    if exe_bytes.len() < 1024 || &exe_bytes[0..2] != b"MZ" {
        return Err("解压出的 MoriTavern.exe 文件头无效".into());
    }
    Ok(exe_bytes)
}

fn stage_verified_package(platform: UpdatePlatform, part_path: &Path) -> Result<PathBuf, String> {
    match platform {
        UpdatePlatform::Windows => {
            let zip_bytes =
                std::fs::read(part_path).map_err(|e| format!("读取更新压缩包失败: {e}"))?;
            let _ = std::fs::remove_file(part_path);
            let exe_bytes = extract_windows_exe_from_zip(&zip_bytes)?;
            let current_exe =
                std::env::current_exe().map_err(|e| format!("定位当前程序失败: {e}"))?;
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "无法确定程序所在目录".to_string())?;
            let staged = exe_dir.join("MoriTavern.new.exe");
            std::fs::write(&staged, &exe_bytes)
                .map_err(|e| format!("写出新版程序到目录失败: {e}"))?;
            Ok(staged)
        }
        UpdatePlatform::Android => {
            // 确认是合法 ZIP/APK 魔数（PK\x03\x04）
            let head = std::fs::read(part_path).map_err(|e| format!("读取已下载 APK 失败: {e}"))?;
            if head.len() < 4 || &head[0..4] != b"PK\x03\x04" {
                let _ = std::fs::remove_file(part_path);
                return Err("下载文件不是合法的 APK 安装包".into());
            }
            drop(head);
            let final_apk = part_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("MoriTavern-update.apk");
            let _ = std::fs::remove_file(&final_apk);
            std::fs::rename(part_path, &final_apk)
                .map_err(|e| format!("准备 APK 安装文件失败: {e}"))?;
            Ok(final_apk)
        }
        UpdatePlatform::Macos
        | UpdatePlatform::Linux
        | UpdatePlatform::Ios
        | UpdatePlatform::HarmonyOs => {
            let _ = std::fs::remove_file(part_path);
            Err(manual_update_guidance(platform).into())
        }
        UpdatePlatform::Unsupported => {
            let _ = std::fs::remove_file(part_path);
            Err("当前平台不支持应用内覆盖升级".into())
        }
    }
}

/// 应用已校验并暂存的更新包：
/// - Windows：原地改名让位当前 exe → 放入新版 exe → 返回 `action = "restart"` 由前端触发壳重启；
/// - Android：经 JNI 拉起系统原生覆盖安装弹窗（或引导开启「允许安装未知应用」）。
pub fn apply_staged_update() -> Result<ApplyUpdateResponse, String> {
    let platform = detect_platform();
    let staged_path = {
        let st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(
            st.phase,
            UpdatePhase::Ready | UpdatePhase::NeedPermission | UpdatePhase::Applying
        ) {
            return Err("尚未有通过校验的待安装更新包".into());
        }
        st.staged_path
            .clone()
            .ok_or_else(|| "找不到已暂存的更新文件，请重新下载".to_string())?
    };

    if !staged_path.is_file() {
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        st.phase = UpdatePhase::Error;
        st.error = Some("暂存的更新文件已被系统清理，请重新点击下载".into());
        return Err("暂存的更新文件不存在，请重新下载".into());
    }

    match platform {
        UpdatePlatform::Windows => {
            let current_exe =
                std::env::current_exe().map_err(|e| format!("定位当前程序失败: {e}"))?;
            let (can_apply, cap_note) =
                check_self_update_capability(platform, Some(current_exe.as_path()));
            if !can_apply {
                return Err(cap_note.unwrap_or_else(|| "当前环境不支持原地覆盖".into()));
            }
            replace_running_exe(&current_exe, &staged_path)?;
            let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
            st.phase = UpdatePhase::Restarting;
            st.staged_path = None;
            st.message = Some("新版程序已替换完成，正在重启 MoriTavern…".into());
            Ok(ApplyUpdateResponse {
                ok: true,
                action: "restart".into(),
                message: "新版程序已就位，应用即将自动重启".into(),
            })
        }
        UpdatePlatform::Android => {
            #[cfg(target_os = "android")]
            {
                let path_str = staged_path.to_string_lossy().to_string();
                let res = crate::services::native_bridge_android::install_apk(&path_str)?;
                let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
                if res == "need_permission" {
                    st.phase = UpdatePhase::NeedPermission;
                    st.message = Some(
                        "请在刚打开的系统设置里开启「允许安装未知应用」，返回后再点一次「立即安装更新」".into(),
                    );
                    Ok(ApplyUpdateResponse {
                        ok: true,
                        action: "need_permission".into(),
                        message: st.message.clone().unwrap_or_default(),
                    })
                } else {
                    st.phase = UpdatePhase::Applying;
                    st.message = Some("已拉起系统覆盖安装弹窗，请点击「更新」完成升级".into());
                    Ok(ApplyUpdateResponse {
                        ok: true,
                        action: "install_started".into(),
                        message: st.message.clone().unwrap_or_default(),
                    })
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                Err("非 Android 环境".into())
            }
        }
        UpdatePlatform::Macos
        | UpdatePlatform::Linux
        | UpdatePlatform::Ios
        | UpdatePlatform::HarmonyOs => Err(manual_update_guidance(platform).into()),
        UpdatePlatform::Unsupported => Err("当前平台不支持应用内覆盖升级".into()),
    }
}

/// Windows 经典原地热替换：将正在运行的 `current_exe` 改名为 `MoriTavern.old.exe` 让位，
/// 再把 `staged_exe` 移入 `current_exe`。若第二步失败会自动回滚改回原名。
pub fn replace_running_exe(current_exe: &Path, staged_exe: &Path) -> Result<(), String> {
    // 下载完成后文件也可能被清理。确认可用后才允许改动主程序及旧版副本。
    if staged_exe == current_exe
        || !staged_exe
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return Err("新版程序暂存文件不可用，请重新下载。当前程序和旧版副本已保留。".into());
    }
    let dir = current_exe
        .parent()
        .ok_or_else(|| "无法确定程序目录".to_string())?;
    let mut backup = dir.join("MoriTavern.old.exe");
    if backup.exists() && std::fs::remove_file(&backup).is_err() {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        backup = dir.join(format!("MoriTavern.old.{ts}.exe"));
    }
    std::fs::rename(current_exe, &backup)
        .map_err(|e| format!("无法让位当前可执行文件（请关闭其它占用的进程后重试）: {e}"))?;
    if let Err(e) = std::fs::rename(staged_exe, current_exe) {
        if std::fs::rename(&backup, current_exe).is_err() {
            return Err(format!(
                "替换新版程序失败，原程序未能自动复位。请从保留的副本恢复：{}",
                backup.display()
            ));
        }
        return Err(format!("替换新版可执行文件失败（已回滚）: {e}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn url_allowlist_accepts_official_ota_and_github_only() {
        assert!(validate_update_url(
            "https://ota.huyasi.top/dl/Apps/MoriTavern-Windows/MoriTavern-v0.4.6-win64-portable.zip",
            UpdatePlatform::Windows
        )
        .is_ok());
        assert!(validate_update_url(
            "https://ota.huyasi.top/dl/Apps/MoriTavern-Android/MoriTavern-v0.4.6-android-arm64.apk",
            UpdatePlatform::Android
        )
        .is_ok());
        assert!(validate_update_url(
            "https://github.com/hanliu660-gif/MoriTavern/releases/download/v0.4.6/MoriTavern-v0.4.6-win64-portable.zip",
            UpdatePlatform::Windows
        )
        .is_ok());
        // Cross-platform mismatch rejected
        assert!(validate_update_url(
            "https://ota.huyasi.top/dl/Apps/MoriTavern-Android/MoriTavern-v0.4.6-android-arm64.apk",
            UpdatePlatform::Windows
        )
        .is_err());
        // Untrusted domain rejected
        assert!(validate_update_url(
            "https://evil.example.com/MoriTavern-v0.4.6-win64-portable.zip",
            UpdatePlatform::Windows
        )
        .is_err());
        // Plain HTTP rejected
        assert!(validate_update_url(
            "http://ota.huyasi.top/dl/Apps/MoriTavern-Windows/MoriTavern-v0.4.6-win64-portable.zip",
            UpdatePlatform::Windows
        )
        .is_err());
        // Path traversal rejected
        assert!(validate_update_url(
            "https://ota.huyasi.top/dl/Apps/MoriTavern-Windows/../ROM/foo.zip",
            UpdatePlatform::Windows
        )
        .is_err());
    }

    #[test]
    fn sha256_validation_requires_64_hex_chars() {
        let valid = "68DBB56E5DE7A1C827A43665410A7D2E97A01D72F2B5D7B19BBCE5D65FC0ADF8";
        assert_eq!(validate_sha256_hex(valid).unwrap(), valid.to_lowercase());
        assert!(validate_sha256_hex("").is_err());
        assert!(validate_sha256_hex("abc123").is_err());
        assert!(validate_sha256_hex(&"z".repeat(64)).is_err());
    }

    #[test]
    fn windows_capability_blocks_dev_builds_and_allows_portable_dir() {
        let (ok, note) = check_self_update_capability(
            UpdatePlatform::Windows,
            Some(Path::new(r"C:\repo\target\debug\mori-server.exe")),
        );
        assert!(!ok);
        assert!(note.is_some());

        let (ok2, _) = check_self_update_capability(
            UpdatePlatform::Windows,
            Some(Path::new(r"C:\repo\target\release\mori-portable.exe")),
        );
        assert!(!ok2);

        let tmp = std::env::temp_dir().join(format!("mori-upd-cap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let fake_exe = tmp.join("MoriTavern.exe");
        std::fs::write(&fake_exe, b"MZfake").unwrap();
        let (ok3, note3) =
            check_self_update_capability(UpdatePlatform::Windows, Some(fake_exe.as_path()));
        assert!(ok3, "unexpected note: {note3:?}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn data_guard_missing_windows_stage_keeps_last_fallback() {
        let tmp = crate::utils::test_support::TempDataDir::new("windows-stage");
        let live = tmp.join("MoriTavern.exe");
        let saved = tmp.join("MoriTavern.old.exe");
        std::fs::write(&live, b"current").unwrap();
        std::fs::write(&saved, b"previous").unwrap();
        assert!(replace_running_exe(&live, &tmp.join("missing.exe")).is_err());
        assert_eq!(std::fs::read(live).unwrap(), b"current");
        assert_eq!(std::fs::read(saved).unwrap(), b"previous");
    }

    #[test]
    fn replace_running_exe_swaps_and_creates_backup() {
        let tmp = std::env::temp_dir().join(format!("mori-upd-swap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let cur = tmp.join("MoriTavern.exe");
        let staged = tmp.join("MoriTavern.new.exe");
        std::fs::write(&cur, b"OLD_BINARY").unwrap();
        std::fs::write(&staged, b"NEW_BINARY").unwrap();

        replace_running_exe(&cur, &staged).unwrap();
        assert_eq!(std::fs::read(&cur).unwrap(), b"NEW_BINARY");
        assert_eq!(
            std::fs::read(tmp.join("MoriTavern.old.exe")).unwrap(),
            b"OLD_BINARY"
        );
        assert!(!staged.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn build_minimal_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in entries {
            let local_off = buf.len() as u32;
            let name_bytes = name.as_bytes();
            // Local file header
            buf.write_all(b"PK\x03\x04").unwrap();
            buf.write_all(&20u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap(); // stored
            buf.write_all(&0u32.to_le_bytes()).unwrap();
            buf.write_all(&0u32.to_le_bytes()).unwrap();
            buf.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            buf.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            buf.write_all(&(name_bytes.len() as u16).to_le_bytes())
                .unwrap();
            buf.write_all(&0u16.to_le_bytes()).unwrap();
            buf.write_all(name_bytes).unwrap();
            buf.write_all(data).unwrap();

            // Central directory entry
            cd.write_all(b"PK\x01\x02").unwrap();
            cd.write_all(&20u16.to_le_bytes()).unwrap();
            cd.write_all(&20u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u32.to_le_bytes()).unwrap();
            cd.write_all(&0u32.to_le_bytes()).unwrap();
            cd.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            cd.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            cd.write_all(&(name_bytes.len() as u16).to_le_bytes())
                .unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u16.to_le_bytes()).unwrap();
            cd.write_all(&0u32.to_le_bytes()).unwrap();
            cd.write_all(&local_off.to_le_bytes()).unwrap();
            cd.write_all(name_bytes).unwrap();
        }
        let cd_off = buf.len() as u32;
        buf.write_all(&cd).unwrap();
        // EOCD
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

    #[test]
    fn extract_windows_exe_verifies_pe_magic() {
        let mut fake_pe = vec![0u8; 2048];
        fake_pe[0] = b'M';
        fake_pe[1] = b'Z';
        let zip =
            build_minimal_stored_zip(&[("README.txt", b"hello"), ("MoriTavern.exe", &fake_pe)]);
        let extracted = extract_windows_exe_from_zip(&zip).unwrap();
        assert_eq!(extracted.len(), 2048);
        assert_eq!(&extracted[0..2], b"MZ");

        let bad_zip = build_minimal_stored_zip(&[("MoriTavern.exe", b"NOT_A_PE_BINARY")]);
        assert!(extract_windows_exe_from_zip(&bad_zip).is_err());
    }

    #[test]
    fn non_self_updating_platforms_report_clear_manual_guidance() {
        let cases = [
            (UpdatePlatform::Macos, ".dmg", "\"macos\""),
            (UpdatePlatform::Linux, ".AppImage", "\"linux\""),
            (UpdatePlatform::Ios, ".ipa", "\"ios\""),
            (UpdatePlatform::HarmonyOs, ".hap", "\"harmony_os\""),
            (UpdatePlatform::Unsupported, "浏览器", "\"unsupported\""),
        ];
        for (platform, expected_hint, expected_wire) in cases {
            let (can_apply, note) = check_self_update_capability(platform, None);
            assert!(!can_apply, "{platform:?} 不应标记为支持应用内覆盖升级");
            let note = note.expect("应返回明确的手动升级引导文案");
            assert!(
                note.contains(expected_hint),
                "{platform:?} 引导文案应包含 {expected_hint}: {note}"
            );
            assert!(
                validate_update_url(
                    "https://github.com/hanliu660-gif/MoriTavern/releases/download/v0.4.11/pkg.zip",
                    platform
                )
                .is_err(),
                "{platform:?} 应拒绝应用内直连升级 URL"
            );
            assert_eq!(serde_json::to_string(&platform).unwrap(), expected_wire);
        }
    }
}
