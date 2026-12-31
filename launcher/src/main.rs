// MoriTavern 图形启动器。项目元数据与构建指纹由共用脚本核验。
// 不迁移或修改用户资料，也不从调试目录选择替代程序。
#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[path = "../../src-tauri/src/path_identity.rs"]
mod path_identity;
#[path = "../../src-tauri/src/process_owner.rs"]
pub mod process_owner;

/// Windows 子进程创建标志:有控制台但**无可见控制台窗口**。
/// 零依赖约束:就地定义,不复用 server-rs 的同名常量(见 server-rs/src/utils/win.rs)。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attrs: *mut std::ffi::c_void, initial_owner: i32, name: *const u16) -> isize;
}

#[cfg(windows)]
const ERROR_ALREADY_EXISTS: i32 = 183;

const MB_OK: u32 = 0x0000;
const MB_YESNO: u32 = 0x0004;
const MB_ICONERROR: u32 = 0x0010;
const MB_ICONINFO: u32 = 0x0040;
const IDYES: i32 = 6;

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn msgbox(text: &str, caption: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(0, wide(text).as_ptr(), wide(caption).as_ptr(), flags) }
}

#[cfg(not(windows))]
fn msgbox(text: &str, caption: &str, _: u32) -> i32 {
    eprintln!("{caption}：{text}");
    0
}

fn fail(text: &str) -> ! {
    msgbox(text, "MoriTavern 启动失败", MB_OK | MB_ICONERROR);
    std::process::exit(1);
}

fn confirm(text: &str) -> bool {
    msgbox(text, "MoriTavern", MB_YESNO | MB_ICONINFO) == IDYES
}

// ---------------------------------------------------------------- 单实例守卫

/// 以命名互斥体判定「是否已有另一个启动器在跑」。
///
/// 双击图标时若第一份还没画出窗口,用户常会再点一次;没有守卫就会叠出两份启动检测
/// 弹窗(2026-10-19 实跑反馈的「双重弹窗」)。互斥体由内核持有,进程退出自动释放,
/// 无需 CloseHandle。创建失败(极端环境)时返回 true,退化为旧行为而不是拒绝启动。
#[cfg(windows)]
fn acquire_named_instance(name: &str) -> bool {
    let name = wide(name);
    unsafe {
        let handle = CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr());
        handle == 0 || std::io::Error::last_os_error().raw_os_error() != Some(ERROR_ALREADY_EXISTS)
    }
}

#[cfg(not(windows))]
fn acquire_named_instance(_name: &str) -> bool {
    true
}

fn acquire_single_instance() -> bool {
    acquire_named_instance(r"Local\MoriTavern-Launcher-Singleton")
}

// ---------------------------------------------------------------- 项目根定位

/// 从 exe 向上查找含前端、服务端及版本清单的源码目录。
///
/// 双击启动时 cwd 是桌面或 System32,绝不能用 current_dir() 推断。
fn locate_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let mut dir = exe.parent()?.to_path_buf();
    for _ in 0..6 {
        let looks_like_root = dir.join("web").is_dir()
            && dir.join("server-rs").is_dir()
            && dir.join("package.json").is_file();
        if looks_like_root {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

// ---------------------------------------------------------------- 服务健康探测

#[derive(PartialEq, Eq, Debug)]
enum PortState {
    /// 端口空闲,可以启动
    Free,
    /// 端口返回健康响应；此状态不证明进程属于 MoriTavern
    HealthyResponse,
    /// 端口被别的程序占了(连得上但不是 MoriTavern)
    Occupied,
}

/// 直接走裸 TCP 发一个 HTTP 请求,避免为了一次健康检查引入 http 客户端依赖。
/// 服务端契约:GET /api/health 返回 200 且响应体含 "ok":true。
fn probe_port(addr: SocketAddr) -> PortState {
    let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_millis(800)) {
        Ok(s) => s,
        Err(_) => return PortState::Free,
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

    let req = format!(
        "GET /api/health HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        addr
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return PortState::Occupied;
    }
    let _ = stream.flush();

    let mut buf = Vec::new();
    // 健康响应很小;限个上限,免得对面是个会狂吐数据的程序
    let mut chunk = [0u8; 2048];
    while buf.len() < 16 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let _ = stream.shutdown(Shutdown::Both);

    let text = String::from_utf8_lossy(&buf);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("");
    let compact: String = body
        .chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect();
    let ok = text.starts_with("HTTP/1.1 200 ") && compact.contains("\"ok\":true");
    if ok {
        PortState::HealthyResponse
    } else {
        PortState::Occupied
    }
}

/// 健康响应必须来自本次创建的子进程；相同端口上的其他响应不能替它报就绪。
fn child_service_ready(addr: SocketAddr, pid: u32, expected: &Path) -> std::io::Result<bool> {
    if probe_port(addr) != PortState::HealthyResponse
        || !process_owner::listener_owned_by(addr, pid)?
    {
        return Ok(false);
    }
    #[cfg(windows)]
    {
        let child = process_owner::VerifiedProcess::open(pid, &[expected.to_path_buf()])?;
        Ok(child.pid == pid)
    }
    #[cfg(not(windows))]
    {
        let _ = expected;
        Ok(true)
    }
}

/// 读 .env 里的 PORT(若存在)。启动器必须和服务端看同一个端口,
/// 否则用户改了端口后启动器会一直探测 3001 而误报。
fn resolve_port(root: &Path) -> u16 {
    // 环境变量优先级最高,与 AppConfig::from_env 一致
    if let Ok(v) = std::env::var("PORT") {
        if let Ok(p) = v.trim().parse::<u16>() {
            return p;
        }
    }
    match std::fs::read_to_string(root.join(".env")) {
        Ok(content) => parse_port(&content).unwrap_or(3001),
        Err(_) => 3001,
    }
}

/// 从 .env 文本中取 PORT。独立成函数以便测试。
/// 注意必须精确匹配键名:WEB_DEV_PORT 也以 PORT 结尾,不能误命中。
fn parse_port(content: &str) -> Option<u16> {
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let (key, val) = match line.split_once('=') {
            Some(kv) => kv,
            None => continue,
        };
        if key.trim() != "PORT" {
            continue;
        }
        // 去掉行尾注释与引号
        let val = val.split('#').next().unwrap_or("").trim().trim_matches('"');
        if let Ok(p) = val.parse::<u16>() {
            return Some(p);
        }
    }
    None
}

// 只允许由 Portable.ps1 核过版本、源码、前端及程序指纹的当前便携版。
// 路径始终从原生 PathBuf 拼接，不解析 PowerShell 打印的本地化路径。
fn desktop_from_version(root: &Path, output: &[u8]) -> Option<PathBuf> {
    let version = std::str::from_utf8(output)
        .ok()?
        .trim_end_matches(['\r', '\n']);
    if version.is_empty()
        || version.contains("..")
        || version.ends_with('.')
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
    {
        return None;
    }
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    for _ in 0..3 {
        let component = parts.next()?;
        if component.is_empty() || !component.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    if parts.next().is_some() {
        return None;
    }
    let exe = root
        .join("dist")
        .join(format!("MoriTavern-portable-{version}"))
        .join("MoriTavern.exe");
    exe.is_file().then_some(exe)
}

fn powershell_script(root: &Path, relative: &str) -> Command {
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(root.join(relative))
        .current_dir(root);
    command
}

fn verified_desktop(root: &Path) -> Option<PathBuf> {
    let mut command = powershell_script(root, "launcher/src/Portable.ps1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.arg("-ResolveDesktop").output().ok()?;
    if !output.status.success() {
        return None;
    }
    desktop_from_version(root, &output.stdout)
}

fn rebuild(root: &Path) -> bool {
    let mut command = powershell_script(root, "build.ps1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    }
    command.status().is_ok_and(|s| s.success())
}

fn desktop_command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    // 即使项目的 .env 或开发终端设置了外部前端，也只使用正式内置界面或兼容补丁。
    command
        .current_dir(exe.parent().expect("便携程序目录"))
        .env("KEDAI_WEB_DIST", "");
    command
}

#[derive(Debug, PartialEq, Eq)]
enum DesktopStartup {
    Waiting,
    Ready,
    Closed,
    StillStarting,
}

const STILL_STARTING: &str = "60 秒内还未检测到本机服务。\n\n\
    如果正在选择或复制旧资料，请完成后等待酒馆加载。关闭这条提示不会中断操作。\n\n\
    如果没有待处理的窗口，且长时间没有进入酒馆，请查看启动日志（如有）。\n\
    %APPDATA%\\io.moritavern.client\\logs\\tauri-start-error.log";

fn check_desktop_startup(
    child: std::io::Result<Option<std::process::ExitStatus>>,
    deadline_elapsed: bool,
    service_ready: impl FnOnce() -> std::io::Result<bool>,
) -> Result<DesktopStartup, String> {
    // 旧资料选库在服务启动之前。用户取消时桌面程序会以 0 退出。
    if let Some(status) = child.map_err(|e| format!("无法检查桌面程序的运行状态。{e}"))?
    {
        if status.success() {
            return Ok(DesktopStartup::Closed);
        }
        let code = status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "未知".into());
        return Err(format!(
            "桌面程序启动后意外退出（退出码 {code}）。\n\n\
             请检查 Microsoft Edge WebView2 Runtime 是否已安装，原资料目录是否可访问。\n\
             如有服务启动日志，可查看以下文件。\n\
             %APPDATA%\\io.moritavern.client\\logs\\tauri-start-error.log"
        ));
    }
    if service_ready().map_err(|e| format!("核对已启动实例的 TCP 归属失败。{e}"))? {
        return Ok(DesktopStartup::Ready);
    }
    Ok(if deadline_elapsed {
        DesktopStartup::StillStarting
    } else {
        DesktopStartup::Waiting
    })
}

fn main() {
    // 单实例守卫:第二份启动器直接退出,避免双击/连点叠出两个检测弹窗。
    if !acquire_single_instance() {
        return;
    }

    let root = match locate_root() {
        Some(r) => r,
        None => fail(
            "找不到 MoriTavern 项目根目录。\n\n\
             启动器需要放在项目根目录下(与 web\\、server-rs\\ 同级),\n\
             或其 target\\release\\ 子目录中。\n\n\
             请把启动器移回项目根目录后重试。",
        ),
    };

    let desktop = match verified_desktop(&root) {
        Some(path) => path,
        None => {
            if !confirm(
                "未找到有效的当前版本，或源码比程序更新。\n\n是否运行 build.ps1 重新构建森屿便携版？\n取消后不会启动其他版本。"
            ) {
                return;
            }
            if !rebuild(&root) {
                fail("重新构建失败，未启动旧版。请在项目目录运行 .\\build.ps1 检查原因。");
            }
            verified_desktop(&root).unwrap_or_else(|| fail(
                "重建后程序或构建指纹仍未通过校验。\n请核对 package.json 版本及 dist 下对应版本的 MoriTavern.exe。"
            ))
        }
    };

    let port = resolve_port(&root);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    match probe_port(addr) {
        PortState::Free => {}
        PortState::Occupied => fail(&format!(
            "本机端口 {port} 已被其他程序占用。请先关闭占用程序，或在项目配置中选择其他端口。"
        )),
        PortState::HealthyResponse => {
            msgbox(
                &format!("本机端口 {port} 已有服务运行。请返回已打开的窗口。如需升级，请先保存草稿并退出原窗口。"),
                "森屿酒馆 · 已有服务运行",
                MB_OK | MB_ICONINFO,
            );
            return;
        }
    }

    let mut child = match desktop_command(&desktop).spawn() {
        Ok(c) => c,
        Err(e) => fail(&format!(
            "无法启动桌面应用:{e}\n\n路径:{}\n\n\
             请检查程序是否完整，并确认具有启动权限。",
            desktop.display()
        )),
    };

    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match check_desktop_startup(child.try_wait(), Instant::now() >= deadline, || {
            child_service_ready(addr, child.id(), &desktop)
        }) {
            Ok(DesktopStartup::Ready | DesktopStartup::Closed) => return,
            Ok(DesktopStartup::Waiting) => std::thread::sleep(Duration::from_millis(400)),
            Ok(DesktopStartup::StillStarting) => {
                msgbox(STILL_STARTING, "森屿酒馆 · 等待启动", MB_OK | MB_ICONINFO);
                return;
            }
            Err(error) => fail(&error),
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
mod portable_contract;
