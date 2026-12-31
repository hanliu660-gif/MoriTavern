//! Android 原生能力桥接(JNI,仅 Android 编译)。
//!
//! 与 [`super::keystore_android`] 同一模式:实际逻辑在 Kotlin `KedaiNative`,
//! Rust 只做 String 进出。能力:
//!   - `open_external(url)`  用系统浏览器打开外链(避免 WebView 把 SPA 导航走);
//!   - save_file_to_downloads 将用户导出的暂存文件写入下载目录；
//!   - `keepalive_start()` / `keepalive_stop()` 启停前台服务,防止后台生成被冻结;
//!   - `show_startup_error(message)` 启动失败时展示原生对话框(Android 不能用
//!     `std::process::exit` 退出,详见经验 E150);
//!   - `restart_app()` 数据位置切换后的原生重启(AlarmManager + launcher Intent)。
//!
//! 说明:入参统一编码为 `name\u{1f}content`(单元分隔符),避免额外 JNI 签名重载。
#![cfg(target_os = "android")]

use super::jni_bridge::{call_string_static, call_string_static_no_arg, NATIVE_CLASS};

/// 字段分隔符(US,单元分隔符):Kotlin 侧按此拆分双字段入参
const SEP: char = '\u{1f}';

/// 用系统浏览器打开外链
pub fn open_external(url: &str) -> Result<(), String> {
    call_string_static(NATIVE_CLASS, "openExternal", url).map(|_| ())
}

/// 把任意二进制/文本暂存文件写入设备公共「下载/MoriTavern」目录（免 JNI 体积上限），
/// 返回实际落盘位置可读描述（如 `下载/MoriTavern/foo.png`）。
pub fn save_file_to_downloads(name: &str, src_path: &str) -> Result<String, String> {
    let payload = format!("{name}{SEP}{src_path}");
    call_string_static(NATIVE_CLASS, "saveFileToDownloads", &payload)
}

/// 把任意二进制/文本暂存文件交给系统分享选单（按扩展名自动识别 MIME）。
pub fn share_file_from_path(name: &str, src_path: &str) -> Result<String, String> {
    let payload = format!("{name}{SEP}{src_path}");
    call_string_static(NATIVE_CLASS, "shareFileFromPath", &payload)
}

/// 仅供启动期后台线程调用。原生界面同步等候选择，后端尚未打开任何资料库。
pub fn await_library(app_data: &str) -> Result<String, String> {
    call_string_static(NATIVE_CLASS, "awaitLibrary", app_data)
}

pub fn activate_library(id: &str) -> Result<(), String> {
    call_string_static(NATIVE_CLASS, "activateLibrary", id).map(|_| ())
}

pub fn request_legacy_library_import() -> Result<(), String> {
    call_string_static_no_arg(NATIVE_CLASS, "requestLegacyLibraryImport").map(|_| ())
}

/// 显示启动失败对话框(Kotlin 侧投递到主线程;用户点「退出」→ Process.killProcess)。
pub fn show_startup_error(message: &str) -> Result<(), String> {
    call_string_static(NATIVE_CLASS, "showStartupError", message).map(|_| ())
}

/// 原生重启:安排 launcher Intent,随后由 Rust 侧立即 `_exit`(不跑静态析构)。
pub fn restart_app() -> Result<(), String> {
    call_string_static_no_arg(NATIVE_CLASS, "restartApp").map(|_| ())
}

/// 启动前台服务保活(Kotlin 侧无入参,走无参入口)
pub fn keepalive_start() -> Result<(), String> {
    call_string_static_no_arg(NATIVE_CLASS, "startKeepAlive").map(|_| ())
}

/// 停止前台服务保活(Kotlin 侧无入参,走无参入口)
pub fn keepalive_stop() -> Result<(), String> {
    call_string_static_no_arg(NATIVE_CLASS, "stopKeepAlive").map(|_| ())
}

/// 后台生成完成推送原生通知(Kotlin 侧拆 title\u{1f}body)
pub fn notify_reply(title: &str, body: &str) -> Result<(), String> {
    let payload = format!("{title}{SEP}{body}");
    call_string_static(NATIVE_CLASS, "notifyReply", &payload).map(|_| ())
}

/// 返回 Android 应用更新专用缓存目录(已由 FileProvider cache-path 覆盖)
pub fn get_update_cache_dir() -> Result<String, String> {
    call_string_static_no_arg(NATIVE_CLASS, "getCacheDirPath")
}

/// 拉起 Android 系统原生 APK 覆盖安装界面（返回 "started" 或 "need_permission"）
pub fn install_apk(apk_path: &str) -> Result<String, String> {
    call_string_static(NATIVE_CLASS, "installApk", apk_path)
}
