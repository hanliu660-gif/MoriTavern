#![cfg_attr(not(test), warn(clippy::unwrap_used))]

//! HarmonyOS NEXT native NAPI bridge for MoriTavern.
//!
//! Embeds `mori-server` and the compiled `mori-assets` web bundle into a single
//! `libmori_ohos.so` library loaded by the ArkTS Stage Model `EntryAbility`.

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Default loopback port on mobile targets (matches Android to avoid colliding with 3001).
pub const DEFAULT_PORT: u16 = 3002;

/// Maximum wait window for the embedded HTTP server to begin accepting connections.
pub const SERVER_READY_TIMEOUT: Duration = Duration::from_secs(8);

const APP_DATA_NAMESPACE: &str = "io.moritavern.client";
const READY_PROBE_STEP: Duration = Duration::from_millis(100);
const READY_CONNECT_TIMEOUT: Duration = Duration::from_millis(150);
const READY_POLL_INTERVAL: Duration = Duration::from_millis(25);

static RUNNING_PORT: OnceLock<u16> = OnceLock::new();
static START_LOCK: Mutex<()> = Mutex::new(());

/// Sandbox directory layout prepared for `mori-server` on HarmonyOS NEXT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDirs {
    pub app_root: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub tmp_dir: PathBuf,
    pub pointer_file: PathBuf,
}

/// Creates `<files_dir>/io.moritavern.client/{data,logs}` and `<cache_dir>/tmp`,
/// and populates the runtime environment variables consumed by `mori-server`.
pub fn prepare_runtime_dirs(files_dir: &Path, cache_dir: &Path) -> Result<RuntimeDirs, String> {
    if files_dir.as_os_str().is_empty() {
        return Err("HarmonyOS files_dir 为空，无法初始化应用数据目录".to_string());
    }
    if cache_dir.as_os_str().is_empty() {
        return Err("HarmonyOS cache_dir 为空，无法初始化应用缓存目录".to_string());
    }

    let app_root = files_dir.join(APP_DATA_NAMESPACE);
    let data_dir = app_root.join("data");
    let log_dir = app_root.join("logs");
    let tmp_dir = cache_dir.join("tmp");
    let pointer_file = app_root.join("data-location.json");

    for (label, dir) in [
        ("数据目录", &data_dir),
        ("日志目录", &log_dir),
        ("临时目录", &tmp_dir),
    ] {
        std::fs::create_dir_all(dir)
            .map_err(|err| format!("创建{label} {} 失败: {err}", dir.display()))?;
    }

    std::env::set_var("DATA_DIR", &data_dir);
    std::env::set_var("LOG_DIR", &log_dir);
    std::env::set_var("TMPDIR", &tmp_dir);
    std::env::set_var("KEDAI_DATA_LOCATION_POINTER", &pointer_file);

    Ok(RuntimeDirs {
        app_root,
        data_dir,
        log_dir,
        tmp_dir,
        pointer_file,
    })
}

/// Picks an available loopback TCP port on `127.0.0.1`.
///
/// Tries `preferred` first (when non-zero); if occupied or unavailable,
/// falls back to `127.0.0.1:0` so the kernel allocates an ephemeral free port.
pub fn pick_loopback_port(preferred: u16) -> Result<u16, String> {
    if preferred != 0 {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", preferred)) {
            drop(listener);
            return Ok(preferred);
        }
    }

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|err| format!("无法在 127.0.0.1 分配空闲端口: {err}"))?;
    let port = listener
        .local_addr()
        .map_err(|err| format!("读取已分配的本地端口失败: {err}"))?
        .port();
    drop(listener);
    Ok(port)
}

/// Polls `127.0.0.1:<port>` until a TCP connection succeeds or `timeout` elapses.
pub fn wait_tcp_ready(port: u16, timeout: Duration) -> bool {
    if port == 0 {
        return false;
    }

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let deadline = Instant::now() + timeout;

    loop {
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let remaining = deadline.saturating_duration_since(now);
        let connect_timeout = remaining.min(READY_CONNECT_TIMEOUT).max(Duration::from_millis(1));
        if TcpStream::connect_timeout(&addr, connect_timeout).is_ok() {
            return true;
        }

        let after_attempt = Instant::now();
        if after_attempt >= deadline {
            return false;
        }
        let sleep_for = deadline
            .saturating_duration_since(after_attempt)
            .min(READY_POLL_INTERVAL);
        std::thread::sleep(sleep_for);
    }
}

/// Idempotently starts the embedded `mori-server` once per process and waits until it
/// accepts TCP connections on `127.0.0.1:<port>`.
///
/// Repeated calls (e.g. across Ability window recreations) immediately return the
/// already-running port.
pub fn start_server_once(files_dir: &str, cache_dir: &str) -> Result<u16, String> {
    if let Some(&port) = RUNNING_PORT.get() {
        return Ok(port);
    }

    let _guard = START_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(&port) = RUNNING_PORT.get() {
        return Ok(port);
    }

    let dirs = prepare_runtime_dirs(Path::new(files_dir), Path::new(cache_dir))?;
    let port = pick_loopback_port(DEFAULT_PORT)?;

    let mut config = mori_server::config::AppConfig::from_env();
    config.host = "127.0.0.1".to_string();
    config.port = port;
    config.data_dir = dirs.data_dir;
    config.log_dir = dirs.log_dir;
    config.data_location_pointer = Some(dirs.pointer_file);
    config.data_location_pending = false;
    config.data_location_managed = false;
    config.bootstrap_enabled = true;

    mori_server::register_assets(mori_server::EmbeddedAssets {
        get_file: mori_assets::get_file,
        first_asset_path: mori_assets::first_asset_path,
        dist_hash: mori_assets::dist_hash,
        build_time: mori_assets::build_time,
    });

    let (err_tx, err_rx) = mpsc::sync_channel::<String>(1);
    std::thread::Builder::new()
        .name("mori-ohos-server".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("mori-ohos-rt")
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    let _ = err_tx.try_send(format!("初始化 Tokio 运行时失败: {err}"));
                    return;
                }
            };
            if let Err(err) = runtime.block_on(mori_server::run_server(config)) {
                let _ = err_tx.try_send(err);
            }
        })
        .map_err(|err| format!("创建后端服务线程失败: {err}"))?;

    let deadline = Instant::now() + SERVER_READY_TIMEOUT;
    loop {
        if let Ok(err) = err_rx.try_recv() {
            return Err(format!("MoriTavern 本地服务启动失败: {err}"));
        }

        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let slice = deadline
            .saturating_duration_since(now)
            .min(READY_PROBE_STEP);
        if wait_tcp_ready(port, slice) {
            let _ = RUNNING_PORT.set(port);
            return Ok(port);
        }
    }

    if let Ok(err) = err_rx.try_recv() {
        return Err(format!("MoriTavern 本地服务启动失败: {err}"));
    }

    Err(format!(
        "MoriTavern 本地服务在 {} 秒内未就绪 (127.0.0.1:{port})",
        SERVER_READY_TIMEOUT.as_secs()
    ))
}

/// HarmonyOS NEXT ArkTS NAPI entry point.
///
/// Exposed to ArkTS as `startMoriServer(filesDir: string, cacheDir: string): number`.
#[cfg(target_env = "ohos")]
#[napi_derive_ohos::napi]
pub fn start_mori_server(files_dir: String, cache_dir: String) -> napi_ohos::Result<u32> {
    start_server_once(&files_dir, &cache_dir)
        .map(u32::from)
        .map_err(napi_ohos::Error::from_reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_root(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after UNIX_EPOCH")
            .as_nanos();
        std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn prepare_runtime_dirs_creates_expected_subdirs_and_env() {
        let root = unique_temp_root("mori-ohos-dirs");
        let files_dir = root.join("files");
        let cache_dir = root.join("cache");

        let dirs = prepare_runtime_dirs(&files_dir, &cache_dir).expect("prepare_runtime_dirs");

        assert_eq!(dirs.app_root, files_dir.join(APP_DATA_NAMESPACE));
        assert_eq!(dirs.data_dir, files_dir.join(APP_DATA_NAMESPACE).join("data"));
        assert_eq!(dirs.log_dir, files_dir.join(APP_DATA_NAMESPACE).join("logs"));
        assert_eq!(dirs.tmp_dir, cache_dir.join("tmp"));
        assert_eq!(
            dirs.pointer_file,
            files_dir.join(APP_DATA_NAMESPACE).join("data-location.json")
        );

        assert!(dirs.data_dir.is_dir(), "data_dir should exist");
        assert!(dirs.log_dir.is_dir(), "log_dir should exist");
        assert!(dirs.tmp_dir.is_dir(), "tmp_dir should exist");

        assert_eq!(std::env::var_os("DATA_DIR"), Some(dirs.data_dir.as_os_str().to_os_string()));
        assert_eq!(std::env::var_os("LOG_DIR"), Some(dirs.log_dir.as_os_str().to_os_string()));
        assert_eq!(std::env::var_os("TMPDIR"), Some(dirs.tmp_dir.as_os_str().to_os_string()));
        assert_eq!(
            std::env::var_os("KEDAI_DATA_LOCATION_POINTER"),
            Some(dirs.pointer_file.as_os_str().to_os_string())
        );

        assert!(prepare_runtime_dirs(Path::new(""), &cache_dir).is_err());
        assert!(prepare_runtime_dirs(&files_dir, Path::new("")).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pick_loopback_port_avoids_occupied_port_and_returns_usable_port() {
        let occupied_listener =
            TcpListener::bind(("127.0.0.1", 0)).expect("bind occupied loopback listener");
        let occupied_port = occupied_listener
            .local_addr()
            .expect("read occupied local_addr")
            .port();

        let picked = pick_loopback_port(occupied_port).expect("fallback to free port");
        assert_ne!(picked, 0, "picked port must be non-zero");
        assert_ne!(
            picked, occupied_port,
            "picked port must avoid already-bound port"
        );

        // Verify the returned port can actually be bound immediately.
        let verify_listener =
            TcpListener::bind(("127.0.0.1", picked)).expect("picked port should be bindable");
        drop(verify_listener);
        drop(occupied_listener);
    }

    #[test]
    fn wait_tcp_ready_detects_bound_listener_and_times_out_on_closed_port() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test listener");
        let port = listener.local_addr().expect("local_addr").port();

        assert!(
            wait_tcp_ready(port, Duration::from_secs(1)),
            "should detect bound TcpListener immediately"
        );

        drop(listener);

        assert!(
            !wait_tcp_ready(port, Duration::from_millis(120)),
            "should return false once port is closed"
        );
        assert!(
            !wait_tcp_ready(0, Duration::from_millis(50)),
            "port 0 must return false"
        );
    }
}
