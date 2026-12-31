// Kedai 桌面壳(Tauri 2)
// 职责:统一桌面数据目录 → 首次幂等迁移旧数据 → 启动内嵌后端
// → 健康检查通过后再导航并展示窗口。

use std::path::{Path, PathBuf};
use std::time::Duration;
// SystemTime/UNIX_EPOCH 仅用于便携版数据迁移的时间戳标记(桌面专属)
#[cfg(desktop)]
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::Manager;
// Rust→前端下发「用户点了窗口关闭」需要 Emitter trait 在作用域内(emit);
// 该事件仅桌面存在(Android 无 WindowEvent::CloseRequested,见 run() 的 RunEvent 分支)
#[cfg(desktop)]
use tauri::Emitter;

#[cfg(desktop)]
mod close_guard;
#[cfg(desktop)]
mod desktop_instance;
#[cfg(not(target_os = "android"))]
mod desktop_location;
#[cfg(desktop)]
use close_guard::{CloseAction, ExitGuard};
#[cfg(desktop)]
use desktop_instance::DesktopInstance;
mod native_bridge;
#[cfg(desktop)]
mod path_identity;
#[cfg(all(desktop, test))]
pub mod process_owner;

const READY_TIMEOUT: Duration = Duration::from_secs(60);
const READY_INTERVAL: Duration = Duration::from_millis(25);
#[cfg(desktop)]
const FIRST_FRAME_READY_EVENT: &str = "kedai://first-frame-ready";
#[cfg(desktop)]
const FIRST_FRAME_WAIT_TIMEOUT: Duration = Duration::from_millis(1200);

/// 桌面端首帧就绪闸门：窗口在隐藏态 navigate 到本地服务后，等待前端绘出首帧
/// （`kedai://first-frame-ready`，带 1.2s 兜底超时）再 `window.show()`，根除白屏闪一下。
#[cfg(desktop)]
#[derive(Clone, Default)]
struct FirstFrameGate {
    ready: std::sync::Arc<std::sync::atomic::AtomicBool>,
    notify: std::sync::Arc<tokio::sync::Notify>,
}

#[cfg(desktop)]
impl FirstFrameGate {
    fn mark_ready(&self) {
        self.ready.store(true, std::sync::atomic::Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    async fn wait_or_timeout(&self, timeout: Duration) {
        if self.ready.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let notified = self.notify.notified();
        if self.ready.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let _ = tokio::time::timeout(timeout, notified).await;
    }
}

/// 通常由页面确认退出。页面未能收到事件，或用户等待后再点关闭时，改由系统询问。
#[cfg(desktop)]
fn request_desktop_close(app: &tauri::AppHandle) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

    let guard = app.state::<ExitGuard>();
    let mut action = guard.request(std::time::Instant::now());
    if let CloseAction::AskWeb(id) = action {
        match app.emit(CLOSE_REQUESTED_EVENT, ()) {
            Ok(()) => return,
            Err(error) => {
                tracing::warn!(%error, "关闭确认未能送达，改用系统对话框");
                action = guard.delivery_failed(id);
            }
        }
    }
    if let CloseAction::AskNative(id) = action {
        let mut prompt = app
            .dialog()
            .message("酒馆还没有完成退出确认。强制退出可能丢失未保存的修改，并中断正在进行的操作。")
            .title("要强制退出酒馆吗？")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "强制退出".into(),
                "继续等待".into(),
            ));
        if let Some(window) = app.get_webview_window("main") {
            prompt = prompt.parent(&window);
        }
        let handle = app.clone();
        // 不能在事件循环里阻塞等用户操作，也不能依赖已无响应的网页完成确认。
        prompt.show(move |confirmed| {
            if handle.state::<ExitGuard>().answer(id, confirmed) {
                exit_now(&handle);
            }
        });
    }
}

/// 桌面端独立数据目录(Windows `%APPDATA%` / macOS `Application Support` / Linux `XDG_DATA_HOME`),与上游隔离共存。
#[cfg(desktop)]
fn fallback_app_data_dir() -> Result<PathBuf, String> {
    let env_dir = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    #[cfg(windows)]
    {
        env_dir("APPDATA")
            .map(|p| p.join("io.moritavern.client"))
            .ok_or_else(|| "APPDATA 未设置".into())
    }
    #[cfg(target_os = "macos")]
    {
        env_dir("HOME")
            .map(|p| p.join("Library/Application Support/io.moritavern.client"))
            .ok_or_else(|| "HOME 未设置".into())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_dir("XDG_DATA_HOME")
            .or_else(|| env_dir("HOME").map(|h| h.join(".local/share")))
            .map(|p| p.join("io.moritavern.client"))
            .ok_or_else(|| "XDG_DATA_HOME 与 HOME 均未设置".into())
    }
}

#[cfg(mobile)]
fn fallback_app_data_dir() -> Result<PathBuf, String> {
    Err("无法解析移动端应用数据目录(app_data_dir 调用失败)".into())
}

/// JNI 入口:Android 在 `System.loadLibrary("mori_desktop_lib")` 时调用本函数,
/// 把 JavaVM 指针交给原生库。后端 API Key 加密与原生能力桥(外链/分享/保活)
/// 都依赖它(见 server-rs/src/services/jni_bridge.rs)。
///
/// 定义在此(cdylib 根)是为了保证符号被导出 —— 依赖库内部定义的 `JNI_OnLoad`
/// 可能被链接器丢弃。整个依赖栈中没有其它 `JNI_OnLoad`(已核查 tao/wry/tauri)。
///
/// # Safety
/// 由 JVM 调用,`vm` 为其传入的合法 `JavaVM*`;返回期望的 JNI 版本。
#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn JNI_OnLoad(
    vm: *mut std::ffi::c_void,
    _reserved: *mut std::ffi::c_void,
) -> i32 {
    mori_server::services::jni_bridge::on_load(vm)
}

/// 前端请求退出应用的事件名(Android 返回键在无处可退时触发)。
///
/// 为什么用事件而不是自定义命令:
/// Tauri 2 的 IPC 对 **remote origin**(本应用页面来自 http://127.0.0.1:<port>/,
/// 而非 tauri:// 协议)会做 ACL 校验,而框架**不会**为 `#[tauri::command]` 生成权限条目
/// (已确认 gen/schemas 中无对应条目),实测调用自定义命令报
/// `exit_app not allowed. Plugin not found`;
/// `plugin:app|exit` 同样被拒(无 Rust 侧权限声明),
/// `WebviewWindow::close()` 在 Android 上又不结束 Activity(进程仍在且 Promise 悬挂)。
/// 而事件系统(`core:event:allow-emit`)已包含在 core:default 内,无需新增权限。
///
/// 语义与桌面版一致:后端与壳同进程,退出即整体结束,无残留服务。
const EXIT_APP_EVENT: &str = "kedai://exit-app";

/// 前端→壳:数据位置切换后重启应用。数据根在服务启动期绑定,运行期无法热切换;
/// 重启让新的 `KEDAI_DATA_ROOT` 生效(浏览器/独立 server 无壳,前端提示手动重启)。
const RESTART_APP_EVENT: &str = "kedai://restart-app";

/// 壳→前端下发「用户点了窗口关闭,请弹退出确认」(仅桌面)。
///
/// 为什么走事件而不是原生对话框:关闭确认要出前端至上主义样式,而 Tauri 的
/// `window.dialog()` 是 Windows MessageBox,外观不受前端 CSS 控制。
/// 方向与 EXIT_APP_EVENT 相反(Rust→前端),但同样复用事件系统权限
/// (core:default 内含 core:event:default = allow-listen/allow-emit),无需改 capabilities。
#[cfg(desktop)]
const CLOSE_REQUESTED_EVENT: &str = "kedai://close-requested";

/// 页面取消退出或正在询问草稿时，清除本轮请求并使旧系统对话框失效。
#[cfg(desktop)]
const CLOSE_CANCELLED_EVENT: &str = "kedai://close-cancelled";

/// 内嵌后端与壳同属一个进程，退出只结束本实例。
#[cfg(desktop)]
fn exit_now(app: &tauri::AppHandle) {
    app.exit(0);
}

/// Android 进程退出必须绕过 `std::process::exit`。
///
/// Tauri/tao 在事件循环结束时调用 `std::process::exit`,该调用会执行 C++ 静态析构;
/// 退出时 hwui 的 `WebViewFunctorManager`(真机 Trichrome WebView)或 EGL display
/// (模拟器)析构会去锁一个已经被 WebView 销毁的互斥量,Android 14/15 的 FORTIFY
/// 直接 SIGABRT(`pthread_mutex_lock called on a destroyed mutex`)。
///
/// `_exit` 是内核级立即退出:不跑 atexit、不跑静态析构,也就不存在「WebView 已销毁
/// 但静态析构还没走完」的窗口。代价是不做 Rust/日志缓冲的收尾,因此调用前必须把
/// 需要留痕的错误同步写入文件(见 `write_start_error`)。
#[cfg(target_os = "android")]
fn hard_exit(code: i32) -> ! {
    // SAFETY:`_exit` 只接受退出码,不访问 Rust 内存;调用即终止本进程。
    unsafe { libc::_exit(code) }
}

/// Android:由原生退出桥收尾,系统 launcher 保证单实例,
/// 后端与壳同进程,退出即整体结束。
///
/// 不能走 `AppHandle::exit`:它会触发 tao 的 `std::process::exit`,退出时静态析构
/// 撞上仍存活的 WebView(FORTIFY abort)。`hard_exit` 直接调用内核 `_exit`。
#[cfg(target_os = "android")]
fn exit_now(_app: &tauri::AppHandle) {
    hard_exit(0);
}

/// 其它移动端(iOS):保持 Tauri 原生退出语义。
#[cfg(all(mobile, not(target_os = "android")))]
fn exit_now(app: &tauri::AppHandle) {
    app.exit(0);
}

/// 应用入口。
///
/// `mobile_entry_point` 在 Android/iOS 上生成 JNI/FFI 入口符号(`Java_<pkg>_<cls>_...`),
/// 供 TauriActivity 在应用启动时回调;桌面端该属性被 cfg 排除,行为不变。
/// 缺此属性时 Android 能编译通过但启动即闪退(找不到原生入口)。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // 导出保存对话框 + 文件写入(用户自由选择导出位置)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            // 前端请求退出(Android 返回键在无处可退时发出)。
            // 用事件而非自定义命令的原因见 EXIT_APP_EVENT 的注释。
            {
                use tauri::Listener;
                let handle = app.handle().clone();
                app.listen(EXIT_APP_EVENT, move |_| {
                    tracing::info!("收到前端退出请求,结束进程");
                    // 统一退出本实例；内嵌后端随进程结束，不扫描或终止其它端口占用者。
                    exit_now(&handle);
                });

                // 数据位置切换后重启:让新的 KEDAI_DATA_ROOT/DATA_DIR 在启动期生效。
                {
                    let handle = app.handle().clone();
                    app.listen(RESTART_APP_EVENT, move |_| {
                        tracing::info!("收到重启请求,应用即将重启以切换数据位置");
                        #[cfg(target_os = "android")]
                        {
                            let _ = &handle;
                            // 原生 PendingIntent 重启:先安排 launcher Intent,再立即结束进程。
                            // 不能走 AppHandle::restart/Tauri process::restart —— 后者最终
                            // std::process::exit,在 WebView 存活时触发同一 FORTIFY abort。
                            match native_bridge::restart_app() {
                                Ok(()) => hard_exit(0),
                                Err(e) => {
                                    tracing::error!(error = e, "原生重启失败,改为直接退出");
                                    hard_exit(0);
                                }
                            }
                        }
                        #[cfg(not(target_os = "android"))]
                        handle.restart();
                    });
                }

                #[cfg(target_os = "android")]
                app.listen("kedai://import-legacy-library", |_| {
                    use mori_server::services::native_bridge_android as bridge;
                    if let Err(e) = bridge::request_legacy_library_import() {
                        tracing::warn!(error = e, "打开资料导入确认失败");
                    }
                });

                // 取消本轮关闭后，下一次关闭仍须确认。
                #[cfg(desktop)]
                {
                    let handle = app.handle().clone();
                    app.listen(CLOSE_CANCELLED_EVENT, move |_| {
                        if let Some(guard) = handle.try_state::<ExitGuard>() {
                            guard.cancel();
                        }
                    });
                }

                // 原生能力事件(外链/定位导出/保活):同样是「前端 emit → 原生执行」,
                // 绕开 remote origin 下的自定义命令 ACL 限制。
                // 载荷是 JSON 字符串(&str),解析失败仅记 warn 不 panic。
                app.listen(
                    native_bridge::OPEN_EXTERNAL_EVENT,
                    |event| match serde_json::from_str::<native_bridge::OpenExternalPayload>(
                        event.payload(),
                    ) {
                        Ok(p) => {
                            if let Err(e) = native_bridge::open_external(&p.url) {
                                tracing::warn!(url = p.url, error = e, "打开外链失败");
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = e.to_string(), "open-external 载荷解析失败")
                        }
                    },
                );
                use tauri_plugin_fs::FsExt;
                let exports = app.fs_scope();
                app.listen(
                    native_bridge::REVEAL_FILE_EVENT,
                    move |event| match serde_json::from_str::<native_bridge::RevealFilePayload>(
                        event.payload(),
                    ) {
                        Ok(p) => {
                            // 仅限系统保存对话框授予过权限的文件。不能在此请求任意路径。
                            if !exports.is_allowed(Path::new(&p.path)) {
                                tracing::warn!("只能定位本次运行中由用户选择的导出文件");
                                return;
                            }
                            if let Err(e) = native_bridge::reveal_file(&p.path) {
                                tracing::warn!(error = e, "打开所在目录失败");
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = e.to_string(), "reveal-file 载荷解析失败")
                        }
                    },
                );
                app.listen(native_bridge::KEEPALIVE_START_EVENT, |_| {
                    if let Err(e) = native_bridge::keepalive_start() {
                        tracing::warn!(error = e, "启动前台服务保活失败");
                    }
                });
                app.listen(native_bridge::KEEPALIVE_STOP_EVENT, |_| {
                    if let Err(e) = native_bridge::keepalive_stop() {
                        tracing::warn!(error = e, "停止前台服务保活失败");
                    }
                });
                {
                    #[cfg(not(target_os = "android"))]
                    let notify_handle = app.handle().clone();
                    app.listen(native_bridge::NOTIFY_REPLY_EVENT, move |event| {
                        let Ok(p) = serde_json::from_str::<native_bridge::NotifyReplyPayload>(
                            event.payload(),
                        ) else {
                            return;
                        };
                        #[cfg(target_os = "android")]
                        if let Err(e) = native_bridge::notify_reply(&p.title, &p.body) {
                            tracing::warn!(error = e, "推送后台回复通知失败");
                        }
                        #[cfg(not(target_os = "android"))]
                        {
                            let _ = (&p.title, &p.body);
                            if let Some(win) = notify_handle.get_webview_window("main") {
                                let _ = win.request_user_attention(Some(
                                    tauri::UserAttentionType::Informational,
                                ));
                            }
                        }
                    });
                }
            }

            // 数据目录隔离:桌面走独立 io.moritavern.client;iOS 优先 Documents(Files App 可见);Android 走 app_data_dir()。
            #[cfg(desktop)]
            let app_data = fallback_app_data_dir().unwrap_or_else(|_| {
                app.path()
                    .app_data_dir()
                    .unwrap_or_else(|_| PathBuf::from(".").join("io.moritavern.client"))
            });
            #[cfg(target_os = "ios")]
            let app_data = app
                .path()
                .document_dir()
                .map(|d| d.join("io.moritavern.client"))
                .or_else(|_| app.path().app_data_dir())
                .or_else(|_| fallback_app_data_dir())?;
            #[cfg(all(mobile, not(target_os = "ios")))]
            let app_data = app
                .path()
                .app_data_dir()
                .or_else(|_| fallback_app_data_dir())?;
            let log_dir = app_data.join("logs");

            std::fs::create_dir_all(&log_dir)?;
            // 移动端(Android/iOS)无 %APPDATA% 且系统默认 temp_dir 不可写:指针与 TMPDIR 均落应用私有目录。
            #[cfg(mobile)]
            {
                std::env::set_var(
                    "KEDAI_DATA_LOCATION_POINTER",
                    app_data.join("data-location.json"),
                );
                let tmp_root = app
                    .path()
                    .app_cache_dir()
                    .unwrap_or_else(|_| app_data.join("tmp"))
                    .join("tmp");
                let _ = std::fs::create_dir_all(&tmp_root);
                std::env::set_var("TMPDIR", &tmp_root);
            }

            std::env::set_var("LOG_DIR", &log_dir);

            // Android UI 迭代加速(仅 debug 构建):前端 dist 默认编译期内嵌进二进制
            // (由 mori-assets 逐个打包)，更新内嵌样式需要重新链接。
            // 若应用私有目录下存在外置 dist,则经 KEDAI_WEB_DIST 覆盖为磁盘读取,
            // 迭代流程变成「npm build → adb push(tar 经 run-as 解包)→ 重启应用」,
            // 无需重编 Rust。
            //
            // 为什么用应用私有目录而非 /sdcard/Android/data/<pkg>/files:
            // 那个目录由 adb shell 创建时 owner 是 shell,Android 11+ 的 scoped storage
            // 会拒绝应用读取(即使 chmod 777 也不行,权限检查在 FUSE 层)。
            // 私有目录 owner 恒为应用自身,读写无限制;adb 侧用 `run-as` 以应用身份写入。
            #[cfg(all(mobile, debug_assertions))]
            {
                let dev_dist = app_data.join("kedai-dist");
                if dev_dist.join("index.html").is_file() {
                    std::env::set_var("KEDAI_WEB_DIST", &dev_dist);
                    eprintln!("[信息] 使用设备外置前端目录: {}", dev_dist.display());
                }
            }

            // 桌面关闭确认和首帧展示。
            #[cfg(desktop)]
            {
                app.manage(ExitGuard::default());
                let gate = FirstFrameGate::default();
                let gate_for_event = gate.clone();
                app.manage(gate);
                use tauri::Listener;
                app.listen(FIRST_FRAME_READY_EVENT, move |_| {
                    gate_for_event.mark_ready();
                });
            }
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                // SAF 可能长时间等待用户操作；另用阻塞线程，在选库前不启动后端。
                let started = async {
                    let chooser = app_handle.clone();
                    let Some(library) = tauri::async_runtime::spawn_blocking(move || {
                        // Lock before a second process can select or copy a library.
                        #[cfg(desktop)]
                        chooser.manage(DesktopInstance::acquire(&app_data)?);
                        configure_library(&app_data, &chooser)
                    })
                    .await
                    .map_err(|e| format!("读取资料库失败：{e}"))??
                    else {
                        // 桌面用户关闭选择框，保留两边原状，不启动后端或建空库。
                        #[cfg(desktop)]
                        app_handle.exit(0);
                        return Ok(());
                    };
                    start_and_wait_ready(library.config, app_handle.clone(), log_dir.clone())
                        .await?;
                    // 导入副本即使通过静态检查，仍可能在打开库、建索引或显示窗口时失败。
                    // 在此之前保留旧的活动库和导入预约，下次启动仍能选择原库。
                    #[cfg(target_os = "android")]
                    mori_server::services::native_bridge_android::activate_library(&library.id)?;
                    Ok::<(), String>(())
                }
                .await;
                if let Err(error) = started {
                    // Only the process holding the profile lock may replace the startup log.
                    #[cfg(desktop)]
                    if app_handle.try_state::<DesktopInstance>().is_some() {
                        write_start_error(&log_dir, &error);
                    }
                    #[cfg(not(desktop))]
                    write_start_error(&log_dir, &error);
                    eprintln!("[错误] {error}");
                    // Android 绝不能走 AppHandle::exit:它最终调用 std::process::exit,
                    // 在 WebView 仍存活时触发 hwui 的 destroyed mutex(FORTIFY abort)。
                    // 改为原生对话框展示失败原因;用户点「退出」时由 Kotlin 直接
                    // Process.killProcess(同样不跑静态析构)。
                    #[cfg(target_os = "android")]
                    {
                        let _ = &app_handle;
                        if let Err(e) = native_bridge::show_startup_error(&error) {
                            tracing::error!(error = e, "显示启动失败对话框失败,直接退出");
                            hard_exit(1);
                        }
                    }
                    #[cfg(desktop)]
                    {
                        use tauri_plugin_dialog::DialogExt;
                        app_handle
                            .dialog()
                            .message(&error)
                            .title("MoriTavern 启动失败")
                            .blocking_show();
                    }
                    #[cfg(not(target_os = "android"))]
                    app_handle.exit(1);
                }
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("构建森屿应用失败")
        .run(|app_handle, event| {
            // Android 使用原生退出桥，无需 app_handle。
            #[cfg(mobile)]
            let _ = &app_handle;
            // Android 的退出由系统返回键处理，只有桌面壳需要拦截窗口关闭。
            #[cfg(desktop)]
            if let tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } = event
            {
                api.prevent_close();
                request_desktop_close(app_handle);
            }

            // Android:任何 Tauri 退出请求都在这里收口,直接走 `_exit`,不给
            // `std::process::exit` 执行 WebView/EGL 静态析构的机会。
            // 这是最后一道安全网:即使某个第三方插件调用 AppHandle::exit,也不会崩。
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
                tracing::info!(code = ?code, "森屿 Android 进程退出请求");
                api.prevent_exit();
                if code == Some(tauri::RESTART_EXIT_CODE) {
                    if let Err(e) = native_bridge::restart_app() {
                        tracing::error!(error = e, "原生重启失败,改为直接退出");
                    }
                }
                hard_exit(code.unwrap_or(0));
            }

            // 其它移动端(iOS):保留观测点。
            #[cfg(all(mobile, not(target_os = "android")))]
            if let tauri::RunEvent::ExitRequested { .. } = event {
                tracing::info!("森屿进程退出请求");
            }
        });
}

/// 端口当前是否可绑定(用于确认端口是否被占用)。
/// 直接试绑一次:成功即空闲;失败说明仍被占用。
async fn port_bindable(config: &mori_server::config::AppConfig) -> bool {
    match tokio::net::TcpListener::bind((config.host.as_str(), config.port)).await {
        Ok(listener) => {
            drop(listener);
            true
        }
        Err(_) => false,
    }
}

async fn start_and_wait_ready(
    config: mori_server::config::AppConfig,
    app: tauri::AppHandle,
    log_dir: PathBuf,
) -> Result<(), String> {
    // 移动端(Android/iOS):Android 默认端口 3002 避开上游 3001;端口冲突时统一回退系统分配空闲端口。
    let mut config = config;
    #[cfg(mobile)]
    {
        #[cfg(target_os = "android")]
        if std::env::var_os("PORT").is_none() && config.port == 3001 {
            config.port = 3002;
        }
        if !port_bindable(&config).await {
            // Keep the dynamically assigned listener open from allocation to serving.
            tracing::warn!(from = config.port, "端口已被占用，自动分配本地端口");
            config.port = 0;
        }
    }

    // A running reader may be writing a backup or holding an unsaved draft.
    #[cfg(desktop)]
    if !port_bindable(&config).await {
        return Err(format!(
            "端口 {} 已被占用，请先关闭旧实例后启动",
            config.port
        ));
    }

    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let (server_error_tx, mut server_error_rx) = tokio::sync::oneshot::channel();
    let server_config = config.clone();
    mori_server::register_assets(mori_server::EmbeddedAssets {
        get_file: mori_assets::get_file,
        first_asset_path: mori_assets::first_asset_path,
        dist_hash: mori_assets::dist_hash,
        build_time: mori_assets::build_time,
    });
    tauri::async_runtime::spawn(async move {
        if let Err(error) = mori_server::run_server_with_ready(server_config, Some(ready_tx)).await
        {
            let _ = server_error_tx.send(error);
        }
    });

    let health_client = reqwest::Client::builder()
        .timeout(Duration::from_millis(800))
        .no_proxy()
        .build()
        .ok();
    let deadline = tokio::time::Instant::now() + READY_TIMEOUT;
    let (bound_port, actual_dir) = match tokio::time::timeout_at(deadline, ready_rx).await {
        Ok(Ok(opened)) => opened,
        Ok(Err(_)) => {
            let error = server_error_rx
                .await
                .unwrap_or_else(|_| "服务提前退出".into());
            return Err(format!("森屿服务启动失败：{error}"));
        }
        Err(_) => return Err("启动超时。请检查资料库位置和磁盘空间后重试。".into()),
    };
    if actual_dir != config.data_dir {
        #[cfg(not(desktop))]
        return Err("资料库位置与选定位置不符，已停止启动。".into());
        #[cfg(desktop)]
        {
            // On a successful restore, the initialized server can move to a newly
            // committed root. Trust only that exact location in this profile.
            if !confirmed_location(&config, &actual_dir) {
                return Err("恢复后的资料库与已保存的位置不符，请核对资料目录。".into());
            }
            config.data_dir = actual_dir;
        }
    }
    config.port = bound_port;
    let service_url = service_url(&config);
    while tokio::time::Instant::now() < deadline {
        match server_error_rx.try_recv() {
            Ok(error) => return Err(format!("森屿服务启动失败：{error}")),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                return Err("森屿服务在窗口打开前退出。".into());
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
        }
        if health_ok_with_client(health_client.as_ref(), &config).await {
            show_main_window(&app, &service_url).await?;
            // 只在本进程已提供健康服务、窗口成功显示且真实首帧已到达时清理。
            #[cfg(all(desktop, windows))]
            if app
                .try_state::<FirstFrameGate>()
                .is_some_and(|gate| gate.ready.load(std::sync::atomic::Ordering::Acquire))
            {
                cleanup_confirmed_update();
            }
            // 启动成功:清掉历史失败留下的陈旧错误日志,避免误导排查
            clear_start_error(&log_dir);
            return Ok(());
        }
        tokio::time::sleep(READY_INTERVAL).await;
    }

    Err(format!(
        "森屿服务在 {} 秒内未就绪: {service_url}",
        READY_TIMEOUT.as_secs()
    ))
}

/// 导航到服务地址并展示/聚焦主窗口(启动成功与复用已有实例两条路径共用)。
/// 桌面端先在隐藏态完成导航，等前端绘出匹配主题的首帧（或 1.2s 兜底）后再 show()，
/// 彻底消除旧版窗口刚弹出时闪一帧纯白 about:blank 的顿挫感。
async fn show_main_window(app: &tauri::AppHandle, service_url: &str) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主窗口".to_string())?;
    window
        .navigate(url::Url::parse(service_url).map_err(|e| format!("服务地址非法: {e}"))?)
        .map_err(|e| format!("主窗口导航失败: {e}"))?;
    #[cfg(desktop)]
    if let Some(gate) = app.try_state::<FirstFrameGate>() {
        gate.wait_or_timeout(FIRST_FRAME_WAIT_TIMEOUT).await;
    }
    window.show().map_err(|e| format!("主窗口显示失败: {e}"))?;
    window
        .set_focus()
        .map_err(|e| format!("主窗口聚焦失败: {e}"))?;
    Ok(())
}

/// 删除陈旧的启动错误日志(仅在启动成功后调用;失败路径由 write_start_error 重写)。
fn clear_start_error(log_dir: &Path) {
    let _ = std::fs::remove_file(log_dir.join("tauri-start-error.log"));
}

fn service_url(config: &mori_server::config::AppConfig) -> String {
    let host = match config.host.as_str() {
        "0.0.0.0" => "127.0.0.1",
        "::" | "::1" => "[::1]",
        host => host,
    };
    format!("http://{host}:{}/", config.port)
}

async fn health_ok_with_client(
    cached_client: Option<&reqwest::Client>,
    config: &mori_server::config::AppConfig,
) -> bool {
    let url = format!("{}api/health", service_url(config));
    let owned_client;
    let client = match cached_client {
        Some(c) => c,
        None => {
            owned_client = match reqwest::Client::builder()
                .timeout(Duration::from_millis(800))
                .no_proxy()
                .build()
            {
                Ok(c) => c,
                Err(_) => return false,
            };
            &owned_client
        }
    };
    match client.get(url).send().await {
        Ok(response) if response.status().is_success() => {
            let Ok(body) = response.json::<serde_json::Value>().await else {
                return false;
            };
            #[cfg(target_os = "android")]
            {
                android_library_ready(&body, &config.data_dir)
            }
            #[cfg(desktop)]
            {
                verify_instance_data_dir(&body, &config.data_dir).is_ok()
            }
            #[cfg(all(mobile, not(target_os = "android")))]
            {
                body.get("ok").and_then(serde_json::Value::as_bool) == Some(true)
            }
        }
        _ => false,
    }
}

#[cfg(any(target_os = "android", test))]
fn android_library_ready(body: &serde_json::Value, expected: &Path) -> bool {
    body["ok"].as_bool() == Some(true)
        && body["dependencies"]["db"].as_str() == Some("ok")
        && body["data_dir"].as_str().map(Path::new) == Some(expected)
}

#[cfg(desktop)]
fn confirmed_location(config: &mori_server::config::AppConfig, actual: &Path) -> bool {
    use mori_server::data_location;
    if !config.data_location_managed || !actual.is_absolute() {
        return false;
    }
    let Some(file) = config.data_location_pointer.as_deref() else {
        return false;
    };
    if !file.is_absolute()
        || file.is_symlink()
        || file.file_name().is_none_or(|p| p != "data-location.json")
    {
        return false;
    }
    let Some(saved) = data_location::read_pointer_from(file) else {
        return false;
    };
    saved.root.is_absolute()
        && data_location::derived_paths(&saved.root).data_dir == actual
        && actual.join("kedai.db").is_file()
}

/// 健康字段必须完整，且指向当前准备启动的同一数据目录。
#[cfg(desktop)]
fn verify_instance_data_dir(body: &serde_json::Value, expected: &Path) -> Result<(), String> {
    let directory = body
        .get("data_dir")
        .and_then(serde_json::Value::as_str)
        .filter(|_| body.get("ok").and_then(serde_json::Value::as_bool) == Some(true))
        .filter(|_| body["dependencies"]["db"].as_str() == Some("ok"))
        .ok_or_else(|| "资料库尚未就绪，或服务没有返回有效的资料目录。".to_string())?;
    if !path_identity::same_path(Path::new(directory), expected)
        .map_err(|error| format!("核对资料目录失败：{error}"))?
    {
        return Err("服务正在使用另一数据目录，请先关闭该实例或更换端口。".into());
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn is_update_backup(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "moritavern.old.exe"
        || name
            .strip_prefix("moritavern.old.")
            .and_then(|suffix| suffix.strip_suffix(".exe"))
            .is_some_and(|stamp| !stamp.is_empty() && stamp.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(all(desktop, windows))]
fn cleanup_confirmed_update() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if is_update_backup(&entry.file_name().to_string_lossy())
            && entry.path() != exe
            && entry.file_type().is_ok_and(|ty| ty.is_file())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(target_os = "android")]
mod android_storage;

#[cfg(target_os = "android")]
fn android_data_dir(app_data: &Path) -> Result<(String, PathBuf), String> {
    use mori_server::services::{
        data_location_service as location, native_bridge_android as bridge,
    };
    let base = app_data.to_str().ok_or("无法读取应用内资料目录。")?;
    loop {
        let choice = bridge::await_library(base)?;
        // Java 仅能返回预定义的来源，不接收网页或 Intent 传来的任意路径。
        if matches!(choice.as_str(), "shared-default" | "shared-saved") {
            let pointer = app_data.join("data-location.json");
            let root = if choice == "shared-saved" {
                mori_server::data_location::read_pointer_from(&pointer)
                    .ok_or("原资料库的位置记录不可用，未切换资料库。")?
                    .root
            } else {
                PathBuf::from("/storage/emulated/0/Download/MoriTavern-Data")
            };
            android_storage::check_existing_root(&root)?;
            return Ok((choice, root));
        }
        let (id, path) = if let Some(id) = choice.strip_prefix("verify:") {
            match location::prepare_android_copy(app_data, id) {
                Ok(path) => (id, path),
                // Kotlin 再次显示资料选择器并清理本次未启用的临时副本。
                Err(_) => continue,
            }
        } else {
            (
                choice.as_str(),
                location::android_library_path(app_data, &choice)?,
            )
        };
        return Ok((id.to_owned(), path));
    }
}

struct PreparedLibrary {
    config: mori_server::config::AppConfig,
    #[cfg(target_os = "android")]
    id: String,
}

fn configure_library(
    app_data: &Path,
    app: &tauri::AppHandle,
) -> Result<Option<PreparedLibrary>, String> {
    #[cfg(not(desktop))]
    let _ = app;
    #[cfg(target_os = "android")]
    let (id, expected_data, expected_root) = {
        let (id, path) = android_data_dir(app_data)?;
        if matches!(id.as_str(), "shared-default" | "shared-saved") {
            std::env::remove_var("DATA_DIR");
            std::env::set_var("KEDAI_DATA_ROOT", &path);
            let data = mori_server::data_location::derived_paths(&path).data_dir;
            (id, data, Some(path))
        } else {
            std::env::remove_var("KEDAI_DATA_ROOT");
            std::env::set_var("DATA_DIR", &path);
            (id, path, None)
        }
    };

    #[cfg(not(target_os = "android"))]
    let managed_by_shell = {
        use desktop_location::{clear_inherited_location, publish_location};
        use mori_server::data_location;
        clear_inherited_location(app_data);
        let selected = data_location::pointer_path().filter(|p| p.try_exists().unwrap_or(true));
        if let Some(file) = selected {
            let pointer = data_location::read_pointer_from(&file)
                .ok_or("无法读取已保存的资料库位置。请先恢复位置文件后重启。")?;
            if !pointer.root.is_absolute()
                || !data_location::pointer_usable(&pointer.root)
                || !pointer.root.join("data/kedai.db").is_file()
            {
                return Err(
                    "原资料库不可用。请检查原磁盘或目录后重启，应用没有新建空资料库。".into(),
                );
            }
            publish_location("KEDAI_DATA_ROOT", &pointer.root, app_data);
            true
        } else if !["KEDAI_DATA_ROOT", "DATA_DIR"]
            .iter()
            .any(|key| std::env::var(key).is_ok_and(|v| !v.trim().is_empty()))
        {
            let data_dir = app_data.join("data");
            #[cfg(desktop)]
            if let Some(project_data) = find_project_data_dir() {
                if !choose_portable_library(&project_data, &data_dir, || {
                    ask_portable_import(app, &project_data)
                })? {
                    return Ok(None);
                }
            }
            publish_location("DATA_DIR", &data_dir, app_data);
            true
        } else {
            false
        }
    };
    let config = mori_server::config::AppConfig::from_env();
    // 壳设置的路径会在下次启动时重新解析位置记录。独立服务的外部固定路径不具备这一性质。
    #[cfg(not(target_os = "android"))]
    let config = mori_server::config::AppConfig {
        data_location_managed: managed_by_shell,
        ..config
    };
    #[cfg(target_os = "android")]
    if config.data_dir != expected_data || config.data_root != expected_root {
        return Err("资料库位置不匹配，已停止启动以保护原资料。".into());
    }
    Ok(Some(PreparedLibrary {
        config,
        #[cfg(target_os = "android")]
        id,
    }))
}

/// 以下便携版数据迁移一组函数仅桌面存在:
/// 依赖 exe 同级向上查找 data/ 与 web/ 的发行目录布局,APK 内无此结构。
/// Android 只从系统选择器读取用户明确指定的旧资料目录。
#[cfg(desktop)]
fn find_project_data_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let mut current = exe.parent()?.to_path_buf();
    for _ in 0..6 {
        let data = current.join("data");
        if data.is_dir()
            && has_migratable_data(&data)
            && (current.join("web").is_dir()
                || current.join("MoriTavern.exe").is_file()
                || current.join("Kedai.exe").is_file())
        {
            return Some(data);
        }
        if !current.pop() {
            break;
        }
    }
    None
}

#[cfg(desktop)]
fn ask_portable_import(app: &tauri::AppHandle, source: &Path) -> PortableChoice {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
    const COPY: &str = "复制现有资料";
    const EMPTY: &str = "使用独立空库";
    let result = app.dialog().message(format!(
        "在便携版目录发现了旧资料。\n{}\n\n复制会保留原件，角色脚本需要重新授权。选择独立空库会从头开始。取消将退出应用。",
        source.display()
    )).title("选择 MoriTavern 资料库")
      .buttons(MessageDialogButtons::YesNoCancelCustom(COPY.into(), EMPTY.into(), "取消".into()))
      .blocking_show_with_result();
    match result {
        MessageDialogResult::Yes => PortableChoice::Copy,
        MessageDialogResult::No => PortableChoice::Empty,
        MessageDialogResult::Custom(s) if s == COPY => PortableChoice::Copy,
        MessageDialogResult::Custom(s) if s == EMPTY => PortableChoice::Empty,
        _ => PortableChoice::Cancel,
    }
}

#[cfg(desktop)]
enum PortableChoice {
    Copy,
    Empty,
    Cancel,
}

#[cfg(desktop)]
fn choose_portable_library(
    source: &Path,
    target: &Path,
    ask: impl FnOnce() -> PortableChoice,
) -> Result<bool, String> {
    if source == target || !target_is_pristine(target) || !has_migratable_data(source) {
        return Ok(true);
    }
    match ask() {
        PortableChoice::Cancel => Ok(false),
        PortableChoice::Empty if target_is_pristine(target) => Ok(true),
        PortableChoice::Empty => Err("资料目录已发生变化，请重新启动。".into()),
        PortableChoice::Copy => {
            migrate_data_if_needed(source, target)
                .map_err(|error| format!("旧资料迁移失败：{error}"))?;
            if !target.join(".migration-v1").is_file() {
                return Err("未能复制旧资料，请确认来源和目标后重启。".into());
            }
            Ok(true)
        }
    }
}

/// 仅当目标没有任何用户数据时执行复制。源目录始终保留,迁移可重复调用且不会覆盖目标。
#[cfg(desktop)]
fn migrate_data_if_needed(source: &Path, target: &Path) -> Result<usize, String> {
    if source == target || !has_migratable_data(source) || !target_is_pristine(target) {
        return Ok(0);
    }

    let parent = target.parent().ok_or("无法确定资料目录")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("创建资料目录失败：{e}"))?;
    let source_path = source.canonicalize().map_err(|_| "无法读取原资料目录")?;
    if parent
        .canonicalize()
        .map_err(|_| "无法确认目标目录")?
        .starts_with(&source_path)
    {
        return Err("目标位置不能在原资料目录内。".into());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let staging = parent.join(format!(
        ".mori-portable-{}-{}",
        std::process::id(),
        stamp.as_nanos()
    ));
    std::fs::create_dir(&staging).map_err(|e| format!("无法建立资料暂存目录：{e}"))?;
    let result = (|| {
        let copied = copy_tree(source, &staging, true).map_err(|e| format!("复制资料失败：{e}"))?;
        let source_db = source.join("kedai.db");
        if source_db.try_exists().map_err(|_| "无法检查原数据库")? {
            if !source_db.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return Err("原资料数据库无效。".into());
            }
            mori_server::migration::snapshot_database(&source_db, &staging.join("kedai.db"))?;
            mori_server::services::data_location_service::prepare_imported_library_copy(
                &staging, target,
            )?;
        }
        let marker = format!("migrated_at={}\nfiles={}\n", stamp.as_secs(), copied);
        std::fs::write(staging.join(".migration-v1"), marker)
            .map_err(|e| format!("写入迁移标记失败：{e}"))?;
        if !target_is_pristine(target) {
            return Err("目标位置已发生变化，停止迁移。".into());
        }
        // 首启时目标可能有空目录或系统默认文件。仅在新库就绪后让出位置。
        let placeholder = staging.with_extension("previous");
        let existed = target.try_exists().map_err(|_| "无法确认目标位置")?;
        if existed {
            std::fs::rename(target, &placeholder).map_err(|e| format!("准备切换资料失败：{e}"))?;
        }
        if let Err(e) = std::fs::rename(&staging, target) {
            if existed && std::fs::rename(&placeholder, target).is_err() {
                return Err("未能恢复原有空目录，旧版资料仍保留在原位置。".into());
            }
            return Err(format!("切换资料失败：{e}"));
        }
        if existed {
            let _ = std::fs::remove_dir(&placeholder);
        }
        Ok(copied)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

#[cfg(desktop)]
fn has_migratable_data(path: &Path) -> bool {
    path.join("kedai.db").is_file()
        || path.join("settings.json").is_file()
        || ["characters", "avatars"].iter().any(|name| {
            std::fs::read_dir(path.join(name)).is_ok_and(|mut entries| entries.next().is_some())
        })
}

#[cfg(desktop)]
fn target_is_pristine(path: &Path) -> bool {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Ok(m) if m.is_dir() => std::fs::read_dir(path).is_ok_and(|mut entries| {
            entries.all(|e| {
                e.is_ok_and(|e| {
                    e.file_name() == "builtin-system.json"
                        && e.file_type().is_ok_and(|ty| ty.is_file())
                })
            })
        }),
        _ => false,
    }
}

#[cfg(desktop)]
fn copy_tree(source: &Path, target: &Path, data_root: bool) -> std::io::Result<usize> {
    std::fs::create_dir_all(target)?;
    let mut copied = 0;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        let ty = entry.file_type()?;
        if ty.is_symlink() || (!ty.is_dir() && !ty.is_file()) {
            continue;
        }
        if (data_root
            && [
                "web-patches",
                ".mori-restore",
                ".mori-restore-new",
                mori_server::config::LIBRARY_SCOPE_FILE,
                "mori-extensions-v1",
                "plugins",
                "agent_flows.json",
                "task_executors.json",
                "tool_permissions.json",
            ]
            .iter()
            .any(|item| name_text.eq_ignore_ascii_case(item)))
            || name_text == ".migrated-to.json"
            || name_text == "kedai.db"
            || name_text.ends_with("-wal")
            || name_text.ends_with("-shm")
            || name_text.ends_with(".log")
            || name_text.contains(".bak-")
            || name_text.starts_with(".verify")
        {
            continue;
        }
        let destination = target.join(name);
        if ty.is_dir() {
            copied += copy_tree(&entry.path(), &destination, false)?;
        } else {
            std::fs::copy(entry.path(), destination)?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn write_start_error(log_dir: &Path, message: &str) {
    let _ = std::fs::create_dir_all(log_dir);
    let _ = std::fs::write(
        log_dir.join("tauri-start-error.log"),
        format!("{message}\n"),
    );
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
