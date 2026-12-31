//! 开发版图形启动器只读取自己启动的桌面程序的状态。
//! TCP 端点确定候选；完整镜像路径确定安装归属；已打开的句柄确定进程身份。

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// 只取能够服务目标地址的 TCP 监听者。监听行的远端端口为 0，不依赖本地化状态文案。
#[cfg(any(not(windows), test))]
pub fn parse_netstat_listeners(text: &str, target: SocketAddr) -> Vec<u32> {
    let mut pids = Vec::new();
    for line in text.lines() {
        let columns: Vec<_> = line.split_whitespace().collect();
        if columns.len() != 5 || !matches!(columns[0], "TCP" | "TCPv6") {
            continue;
        }
        let (Ok(local), Ok(remote)) = (
            columns[1].parse::<SocketAddr>(),
            columns[2].parse::<SocketAddr>(),
        ) else {
            continue;
        };
        let address_matches = local.ip() == target.ip()
            || (local.ip().is_unspecified() && local.is_ipv4() == target.is_ipv4());
        if local.port() != target.port() || !address_matches || remote.port() != 0 {
            continue;
        }
        if let Ok(pid) = columns[4].parse::<u32>() {
            if !pids.contains(&pid) {
                pids.push(pid);
            }
        }
    }
    pids
}

#[cfg(not(windows))]
fn listening_pids(target: SocketAddr) -> io::Result<Vec<u32>> {
    let mut command = std::process::Command::new("netstat");
    let output = command.arg("-ano").output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            "读取 TCP 监听进程失败：netstat 未成功退出",
        ));
    }
    Ok(parse_netstat_listeners(
        &String::from_utf8_lossy(&output.stdout),
        target,
    ))
}

pub fn listener_owned_by(target: SocketAddr, pid: u32) -> io::Result<bool> {
    #[cfg(windows)]
    {
        windows::owns_local_socket(target, pid)
    }
    #[cfg(not(windows))]
    {
        Ok(listening_pids(target)? == [pid])
    }
}

use crate::path_identity::same_path;

pub fn trusted_image(image: &Path, allowed: &[PathBuf]) -> bool {
    allowed
        .iter()
        .any(|path| same_path(image, path).unwrap_or(false))
}

#[cfg(any(test, windows))]
fn launcher_listener(words: &[u32], target: SocketAddr, pid: u32) -> bool {
    let Some((&count, data)) = words.split_first() else {
        return false;
    };
    let mut entries = data.chunks_exact(6);
    if entries.len() < count as usize {
        return false;
    }
    let mut matched = false;
    for row in entries.by_ref().take(count as usize) {
        // MIB_TCPROW_OWNER_PID. Both address and port use network byte order.
        let local = std::net::IpAddr::from(row[1].to_ne_bytes());
        if row[0] != 2
            || row[4] != 0
            || u16::from_be(row[2] as u16) != target.port()
            || !target.is_ipv4()
            || (!local.is_unspecified() && local != target.ip())
        {
            continue;
        }
        if row[5] != pid || pid == 0 {
            return false;
        }
        matched = true;
    }
    matched
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetExtendedTcpTable(
            table: *mut c_void,
            bytes: *mut u32,
            sorted: i32,
            family: u32,
            class: u32,
            reserved: u32,
        ) -> u32;
    }

    // The launcher starts a child on 127.0.0.1. Only confirm that exact endpoint and
    // child. No console subprocess, localized output parsing or process takeover.
    pub(super) fn owns_local_socket(target: SocketAddr, pid: u32) -> io::Result<bool> {
        if !target.ip().is_loopback() || !target.is_ipv4() || pid == 0 {
            return Ok(false);
        }
        const TCP_TABLE_OWNER_PID_LISTENER: u32 = 3;
        const AF_INET: u32 = 2;
        const INSUFFICIENT_BUFFER: u32 = 122;
        let mut words = vec![0u32; 256];
        for _ in 0..4 {
            let mut bytes = (words.len() * 4) as u32;
            // SAFETY: MIB_TCPTABLE_OWNER_PID consists of DWORDs. The writable, aligned
            // buffer has the supplied size, and the API never retains the pointer.
            let code = unsafe {
                GetExtendedTcpTable(
                    words.as_mut_ptr().cast(),
                    &mut bytes,
                    0,
                    AF_INET,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if code == 0 {
                return Ok(launcher_listener(&words, target, pid));
            }
            if code != INSUFFICIENT_BUFFER || bytes > 8 * 1024 * 1024 {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
            words.resize((bytes as usize).div_ceil(4), 0);
        }
        Err(io::Error::other("桌面服务正在切换，请稍后重试。"))
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            handle: *mut c_void,
            flags: u32,
            name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// 只读句柄在核验结束后自动释放。
    pub struct VerifiedProcess {
        handle: *mut c_void,
        pub pid: u32,
    }

    impl Drop for VerifiedProcess {
        fn drop(&mut self) {
            // SAFETY:handle 由成功的 OpenProcess 创建且只在此处关闭一次。
            unsafe { CloseHandle(self.handle) };
        }
    }

    impl VerifiedProcess {
        pub fn open(pid: u32, allowed: &[PathBuf]) -> io::Result<Self> {
            // PROCESS_QUERY_LIMITED_INFORMATION。
            // SAFETY:纯标量参数；返回的非空进程句柄交由本对象持有。
            let handle = unsafe { OpenProcess(0x1000, 0, pid) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let process = Self { handle, pid };
            let mut name = vec![0u16; 32768];
            let mut size = name.len() as u32;
            // SAFETY:name 提供 size 个可写 UTF-16 单元，handle 在调用期间有效。
            if unsafe { QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut size) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let image = PathBuf::from(std::ffi::OsString::from_wide(&name[..size as usize]));
            if !trusted_image(&image, allowed) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("启动的程序与预计安装路径不符：{}", image.display()),
                ));
            }
            Ok(process)
        }
    }
}

#[cfg(windows)]
pub use windows::VerifiedProcess;

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint() -> SocketAddr {
        "127.0.0.1:3001".parse().unwrap()
    }

    #[test]
    fn tcp_ownership_excludes_udp_other_addresses_and_connections() {
        let rows = [
            "UDP 127.0.0.1:3001 *:* 111",
            "TCP 192.168.1.2:3001 0.0.0.0:0 LISTENING 222",
            "TCP 127.0.0.1:3001 127.0.0.1:40000 ESTABLISHED 333",
            "TCP 127.0.0.1:13001 0.0.0.0:0 LISTENING 444",
            "TCP 127.0.0.1:3001 0.0.0.0:0 侦听 555",
        ]
        .join("\n");
        assert_eq!(parse_netstat_listeners(&rows, endpoint()), vec![555]);
    }

    #[test]
    fn tcp_ownership_accepts_wildcard_and_deduplicates_pid() {
        let rows =
            "TCP 0.0.0.0:3001 0.0.0.0:0 LISTENING 555\nTCP 127.0.0.1:3001 0.0.0.0:0 侦听 555";
        assert_eq!(parse_netstat_listeners(rows, endpoint()), vec![555]);
    }

    #[test]
    fn tcp_ownership_keeps_ipv6_separate_from_ipv4() {
        let rows =
            "TCPv6 [::1]:3001 [::]:0 LISTENING 666\nTCP 127.0.0.1:3001 0.0.0.0:0 LISTENING 555";
        assert_eq!(
            parse_netstat_listeners(rows, "[::1]:3001".parse().unwrap()),
            vec![666]
        );
    }

    #[test]
    fn tcp_ownership_ignores_malformed_input() {
        assert!(parse_netstat_listeners("活动连接\nTCP 127.0.0.1:3001", endpoint()).is_empty());
    }

    #[test]
    fn native_ownership_rejects_malformed_conflicting_and_stale_listeners() {
        let ip = u32::from_ne_bytes([127, 0, 0, 1]);
        let port = 3001_u16.to_be() as u32;
        let mut rows = vec![
            3, 2, ip, port, 0, 0, 41, 2, 0, port, 0, 0, 41, 5, ip, port, ip, port, 44,
        ];
        assert!(launcher_listener(&rows, endpoint(), 41));
        assert!(!launcher_listener(&rows, endpoint(), 43));
        assert!(!launcher_listener(&rows, "[::1]:3001".parse().unwrap(), 41));
        assert!(!launcher_listener(&rows[..10], endpoint(), 41));
        assert!(!launcher_listener(&[], endpoint(), 41));
        rows[12] = 43;
        assert!(!launcher_listener(&rows, endpoint(), 41));
        rows[0] = u32::MAX;
        assert!(!launcher_listener(&rows, endpoint(), 41));
    }

    #[test]
    fn trusted_identity_requires_the_full_existing_image_path() {
        let executable = std::env::current_exe().unwrap();
        assert!(trusted_image(
            &executable,
            std::slice::from_ref(&executable)
        ));
        let foreign = executable
            .parent()
            .unwrap()
            .join("other-install")
            .join(executable.file_name().unwrap());
        assert!(!trusted_image(&executable, &[foreign]));
    }

    #[test]
    fn data_directory_identity_is_canonical() {
        let directory = std::env::current_dir().unwrap();
        assert!(same_path(&directory, &directory.join(".")).unwrap());
        assert!(!same_path(&directory, directory.parent().unwrap()).unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn kernel_handle_verifies_current_process_without_terminating_it() {
        let executable = std::env::current_exe().unwrap();
        let verified = VerifiedProcess::open(std::process::id(), &[executable]).unwrap();
        assert_eq!(verified.pid, std::process::id());
        drop(verified);
        assert!(VerifiedProcess::open(std::process::id(), &[]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn verified_handle_checks_full_path_and_keeps_both_children_alive() {
        use std::os::windows::process::CommandExt;
        use std::process::{Child, Command, Stdio};

        struct OwnedChild(Child);
        impl Drop for OwnedChild {
            fn drop(&mut self) {
                // 关闭输入管道也会让 set /p 退出；断言失败时仍回收本测试创建的进程。
                drop(self.0.stdin.take());
                let _ = self.0.wait();
            }
        }

        let image = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("cmd.exe");
        let spawn_owned = || {
            OwnedChild(
                Command::new(&image)
                    // set /p 是 cmd 内置命令，只等待本测试持有的输入管道，不创建孙进程。
                    .args(["/D", "/Q", "/C", "set", "/p", "KEDAI_TEST_HOLD="])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(0x0800_0000)
                    .spawn()
                    .unwrap(),
            )
        };
        let mut target = spawn_owned();
        let mut control = spawn_owned();
        assert!(target.0.try_wait().unwrap().is_none());
        assert!(control.0.try_wait().unwrap().is_none());

        // 文件名仍为 cmd.exe，只有完整安装路径不同；不得仅凭 basename 放行。
        let wrong_image = image
            .parent()
            .unwrap()
            .join("other-install")
            .join("cmd.exe");
        let rejected = VerifiedProcess::open(target.0.id(), &[wrong_image]);
        assert!(matches!(rejected, Err(error) if error.kind() == io::ErrorKind::PermissionDenied));
        assert!(target.0.try_wait().unwrap().is_none());
        assert!(control.0.try_wait().unwrap().is_none());

        let verified = VerifiedProcess::open(target.0.id(), &[image]).unwrap();
        assert_eq!(verified.pid, target.0.id());
        drop(verified);
        assert!(target.0.try_wait().unwrap().is_none());
        assert!(control.0.try_wait().unwrap().is_none());
        // Close the test's own input normally. Neither child can be closed by the read-only check.
        let mut stdin = target.0.stdin.take().unwrap();
        std::io::Write::write_all(&mut stdin, b"ok\r\n").unwrap();
        drop(stdin);
        assert!(target.0.wait().unwrap().success());
        assert!(control.0.try_wait().unwrap().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn live_tcp_ownership_matches_only_its_actual_process() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        assert!(listener_owned_by(endpoint, std::process::id()).unwrap());
        assert!(!listener_owned_by(endpoint, std::process::id() + 1).unwrap());
    }
}
