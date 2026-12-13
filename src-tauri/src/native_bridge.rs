//! 原生能力桥的前端事件入口。
//!
//! 前端通过 Tauri 事件(而非自定义命令,原因见 lib.rs 中 EXIT_APP_EVENT 的注释)
//! 请求原生能力,这里把事件分发到平台实现:
//!   - Android:经 JNI 调 Kotlin(server-rs/services/native_bridge_android.rs);
//!   - 桌面:外链用系统 opener 打开,分享/保活不适用(导出走保存对话框)。
//!
//! 事件名与前端 web/src/composables/useExternalLinks.ts、web/src/exportFile.ts 对齐。

use serde::Deserialize;

/// 用系统浏览器打开外链
pub const OPEN_EXTERNAL_EVENT: &str = "kedai://open-external";
/// 在系统文件管理器中打开并高亮已导出的本地文件（仅桌面端）
pub const REVEAL_FILE_EVENT: &str = "kedai://reveal-file";
/// 分享文本为文件(Android:写缓存 + 分享选单)
pub const SHARE_FILE_EVENT: &str = "kedai://share-file";
/// 启动长任务前台服务保活(仅 Android 有效)
pub const KEEPALIVE_START_EVENT: &str = "kedai://keepalive-start";
/// 停止长任务前台服务保活(仅 Android 有效)
pub const KEEPALIVE_STOP_EVENT: &str = "kedai://keepalive-stop";
/// 后台生成完成系统通知(Android 弹原生通知 / 桌面端任务栏温和闪烁提醒)
pub const NOTIFY_REPLY_EVENT: &str = "kedai://notify-reply";
/// 请求 Shizuku 权限(阶段 E;仅 Android 有效)。首次触发系统授权弹窗。
pub const SHIZUKU_REQUEST_EVENT: &str = "kedai://shizuku-request";
/// 请求「所有文件访问」权限(仅 Android 有效):默认数据根在公共 Download 目录。
pub const ALL_FILES_ACCESS_EVENT: &str = "kedai://all-files-access";

#[derive(Debug, Deserialize)]
pub struct OpenExternalPayload {
    pub url: String,
}

#[derive(Debug, Deserialize)]
pub struct RevealFilePayload {
    pub path: String,
}

#[derive(Debug, Deserialize)]
pub struct ShareFilePayload {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct NotifyReplyPayload {
    pub title: String,
    #[serde(default)]
    pub body: String,
}

/// 校验外链是否允许交给系统浏览器打开:仅放行 http/https,且拒绝含控制字符/空字节的载荷。
#[cfg(not(target_os = "android"))]
fn validate_external_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(format!("拒绝打开非 http(s) 链接: {url}"));
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("外链包含非法控制字符".into());
    }
    Ok(trimmed)
}

/// 用系统浏览器打开外链。
///
/// 桌面侧顺带修好同一问题:此前后端正文明文链接在 WebView2 里也会「在应用内开窗」,
/// 行为与浏览器不一致;现在统一交给系统默认浏览器。
#[cfg(not(target_os = "android"))]
pub fn open_external(url: &str) -> Result<(), String> {
    let valid = validate_external_url(url)?;
    open_url_with_os(valid).map_err(|e| format!("调用系统浏览器失败: {e}"))
}

/// Windows 桌面:直接经 Win32 ShellExecuteW("open", url) 打开默认浏览器。
///
/// 严禁使用 `cmd /C start "" <url>`:Rust 在参数不含空格/引号时不会包裹双引号,
/// 带查询串的 URL(如 `https://a.com/?x=1&y=2`)中的 `&`/`|` 会被 cmd.exe 解析为
/// 命令分隔符,既截断正常外链又导致任意命令注入(CWE-78)。ShellExecuteW 不经过任何
/// shell 解析器,零黑窗且完整保留全部 URL 字符。
#[cfg(all(not(target_os = "android"), windows))]
fn open_url_with_os(url: &str) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }
    const SW_SHOWNORMAL: i32 = 1;
    let op: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target: Vec<u16> = std::ffi::OsStr::new(url)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: op 与 target 均为 NUL 结尾 UTF-16 缓冲区,在调用期间存活;句柄与可选指针传空。
    let code = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if code > 32 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "ShellExecuteW 返回错误码 {code}"
        )))
    }
}

#[cfg(all(not(target_os = "android"), target_os = "macos"))]
fn open_url_with_os(url: &str) -> std::io::Result<()> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
}

#[cfg(all(not(target_os = "android"), not(windows), not(target_os = "macos")))]
fn open_url_with_os(url: &str) -> std::io::Result<()> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "android")]
pub fn open_external(url: &str) -> Result<(), String> {
    mori_server::services::native_bridge_android::open_external(url)
}

/// 校验本地文件路径是否允许交给系统文件管理器高亮展示：
/// 拒绝空串、控制字符、双引号与不存在路径（防止把任意命令行参数喂给 explorer/open）。
#[cfg(not(target_os = "android"))]
fn validate_reveal_path(raw: &str) -> Result<std::path::PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("文件路径为空".into());
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) || trimmed.contains('"') {
        return Err("文件路径包含非法字符".into());
    }
    let path = std::path::Path::new(trimmed);
    if !path.exists() {
        return Err(format!("文件或目录不存在: {trimmed}"));
    }
    Ok(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()))
}

/// 在系统文件管理器中打开并选中指定本地文件（仅桌面端）。
#[cfg(not(target_os = "android"))]
pub fn reveal_file(raw_path: &str) -> Result<(), String> {
    let path = validate_reveal_path(raw_path)?;
    reveal_path_with_os(&path).map_err(|e| format!("打开所在目录失败: {e}"))
}

#[cfg(all(not(target_os = "android"), windows))]
fn reveal_path_with_os(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let raw = path.to_string_lossy();
    // canonicalize 在 Windows 上会带 `\\?\` 扩展前缀，explorer.exe 不认该前缀
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    if clean.contains('"') || clean.contains('\0') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "路径含非法字符",
        ));
    }
    let mut cmd = std::process::Command::new("explorer.exe");
    if path.is_dir() {
        cmd.arg(clean);
    } else {
        // Windows explorer.exe 要求 `/select,"<path>"`（无 cmd.exe 解析，兼容空格/中文/逗号）
        cmd.raw_arg(format!("/select,\"{clean}\""));
    }
    cmd.spawn().map(|_| ())
}

#[cfg(all(not(target_os = "android"), target_os = "macos"))]
fn reveal_path_with_os(path: &std::path::Path) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new("open");
    if !path.is_dir() {
        cmd.arg("-R");
    }
    cmd.arg(path).spawn().map(|_| ())
}

#[cfg(all(not(target_os = "android"), not(windows), not(target_os = "macos")))]
fn reveal_path_with_os(path: &std::path::Path) -> std::io::Result<()> {
    let target = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    std::process::Command::new("xdg-open")
        .arg(target)
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "android")]
pub fn reveal_file(_raw_path: &str) -> Result<(), String> {
    Err("打开所在目录仅在桌面端可用".into())
}

/// 分享文本为文件。桌面端不使用(导出走保存对话框),仅记录提示。
#[cfg(not(target_os = "android"))]
pub fn share_file(_name: &str, _content: &str) -> Result<(), String> {
    Err("分享导出仅在 Android 上可用(桌面端请使用保存对话框)".into())
}

#[cfg(target_os = "android")]
pub fn share_file(name: &str, content: &str) -> Result<(), String> {
    mori_server::services::native_bridge_android::share_file(name, content)
}

/// 启动长任务保活前台服务(仅 Android 有意义;桌面端 no-op)
#[cfg(not(target_os = "android"))]
pub fn keepalive_start() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "android")]
pub fn keepalive_start() -> Result<(), String> {
    mori_server::services::native_bridge_android::keepalive_start()
}

/// 停止长任务保活前台服务(仅 Android 有意义;桌面端 no-op)
#[cfg(not(target_os = "android"))]
pub fn keepalive_stop() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "android")]
pub fn keepalive_stop() -> Result<(), String> {
    mori_server::services::native_bridge_android::keepalive_stop()
}

/// 后台生成完成原生通知(仅 Android 发系统通知;桌面端由 lib.rs 触发任务栏温和提示)
#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
pub fn notify_reply(_title: &str, _body: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "android")]
pub fn notify_reply(title: &str, body: &str) -> Result<(), String> {
    mori_server::services::native_bridge_android::notify_reply(title, body)
}

/// 请求 Shizuku 授权(仅 Android 有意义;桌面端明确报错,便于前端提示)。
#[cfg(not(target_os = "android"))]
pub fn request_shizuku_permission() -> Result<(), String> {
    Err("Shizuku 仅在 Android 上可用".into())
}

#[cfg(target_os = "android")]
pub fn request_shizuku_permission() -> Result<(), String> {
    mori_server::services::exec::android::request_shizuku_permission()
}

/// 请求「所有文件访问」权限(仅 Android 有意义;桌面端明确报错,便于前端提示)。
#[cfg(not(target_os = "android"))]
pub fn request_all_files_access() -> Result<(), String> {
    Err("「所有文件访问」授权仅在 Android 上可用".into())
}

#[cfg(target_os = "android")]
pub fn request_all_files_access() -> Result<(), String> {
    mori_server::services::native_bridge_android::request_all_files_access()
}

/// 显示启动失败对话框(仅 Android;桌面端由调用方直接退出)。
///
/// 用户点「退出」由 Kotlin 侧 `Process.killProcess` 结束进程——不能走
/// `System.exit`/`std::process::exit`,否则退出时 WebView 静态析构会触发
/// destroyed mutex 的 FORTIFY abort。
#[cfg(target_os = "android")]
pub fn show_startup_error(message: &str) -> Result<(), String> {
    mori_server::services::native_bridge_android::show_startup_error(message)
}

/// 原生重启(仅 Android):安排 launcher Intent 后结束进程。
///
/// 不能走 `AppHandle::restart`/Tauri `process::restart`:它们最终调用
/// `std::process::exit`,在 WebView 存活时触发与退出相同的 FORTIFY abort。
#[cfg(target_os = "android")]
pub fn restart_app() -> Result<(), String> {
    mori_server::services::native_bridge_android::restart_app()
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::{validate_external_url, validate_reveal_path};

    #[test]
    fn external_url_validation_keeps_query_ampersand_and_blocks_bad_schemes() {
        let u = validate_external_url("https://example.com/p?a=1&b=2#frag").unwrap();
        assert_eq!(u, "https://example.com/p?a=1&b=2#frag");
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(validate_external_url("https://example.com/\r\ncalc").is_err());
        assert!(validate_external_url("https://example.com/\0").is_err());
    }

    #[test]
    fn reveal_path_validation_rejects_bad_chars_and_missing_paths() {
        assert!(validate_reveal_path("").is_err());
        assert!(validate_reveal_path("   ").is_err());
        assert!(validate_reveal_path("C:\\a\"b\\c.json").is_err());
        assert!(validate_reveal_path("C:\\a\0b\\c.json").is_err());
        assert!(validate_reveal_path("/nonexistent/path/for/moritavern/test").is_err());
        let tmp = std::env::temp_dir();
        assert!(validate_reveal_path(&tmp.to_string_lossy()).is_ok());
    }
}
