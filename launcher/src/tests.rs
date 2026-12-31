#![cfg(test)]
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmpdir(tag: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("mori-launcher-test-{tag}-{stamp}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[cfg(windows)]
#[test]
fn single_instance_guard_rejects_second_holder() {
    let name = format!(r"Local\MoriTavern-Launcher-Test-{}", std::process::id());
    assert!(acquire_named_instance(&name), "首份启动器应能取得互斥体");
    assert!(
        !acquire_named_instance(&name),
        "同名互斥体已存在时第二份必须判定为重复实例"
    );
}

#[test]
fn desktop_requires_a_verified_version_even_when_other_builds_exist() {
    let root = tmpdir("旧版 与 新版");
    for path in [
        "dist/Kedai-portable/Kedai.exe",
        "dist/MoriTavern-portable/MoriTavern.exe",
        "dist/MoriTavern-portable-0.5.4/MoriTavern.exe",
        "src-tauri/target/release/mori-desktop.exe",
        "src-tauri/target/release/kedai.exe",
    ] {
        let exe = root.join(path);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(exe, b"test-only").unwrap();
    }
    assert!(desktop_from_version(&root, b"0.5.5").is_none());
    for v in ["0.5.5", "0.5.5-beta.1+4"] {
        let exe = root.join(format!("dist/MoriTavern-portable-{v}/MoriTavern.exe"));
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"test-only").unwrap();
        let version = format!("{v}\r\n");
        assert_eq!(
            desktop_from_version(&root, version.as_bytes()).as_ref(),
            Some(&exe)
        );
        let command = desktop_command(&exe);
        assert_eq!(command.get_program(), exe.as_os_str());
        assert_eq!(command.get_current_dir(), exe.parent());
        assert!(command
            .get_envs()
            .any(|(k, v)| k == "KEDAI_WEB_DIST" && v == Some(std::ffi::OsStr::new(""))));
    }
    for bad in [
        "",
        "../0.5.5",
        "bad\n0.5.5",
        "0.5.5\n0.5.4",
        "0.5.5\\..\\old",
        "0.5.5/../old",
    ] {
        assert!(desktop_from_version(&root, bad.as_bytes()).is_none());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn script_paths_with_spaces_and_chinese_use_one_native_argument() {
    let root = tmpdir("项目 空格");
    for path in ["launcher/src/Portable.ps1", "build.ps1"] {
        let command = powershell_script(&root, path);
        assert_eq!(command.get_current_dir(), Some(root.as_path()));
        assert_eq!(command.get_args().last(), Some(root.join(path).as_os_str()));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn installation_keeps_existing_data_and_requires_a_new_check_after_rebuild() {
    let main = include_str!("main.rs");
    let body = main.split_once("fn main()").unwrap().1;
    assert_eq!(body.matches("verified_desktop(&root)").count(), 2);
    assert!(
        body.find("if !rebuild(&root)").unwrap() < body.rfind("verified_desktop(&root)").unwrap()
    );
    assert!(body.contains("PortState::HealthyResponse"));
    let occupied = body
        .split_once("PortState::HealthyResponse =>")
        .unwrap()
        .1
        .split_once("let mut child")
        .unwrap()
        .0;
    assert!(occupied.contains("已打开的窗口"));
    assert!(occupied.contains("return;"));
    assert!(!occupied.contains(".spawn()"));
    assert!(!occupied.contains("confirm("));
    assert!(!occupied.contains("是否继续？"));
    assert!(!main.contains("std::fs::copy"));
    assert!(!main.contains("std::fs::write"));
    assert!(!main.contains("current_dir(&root).spawn()"));
}

#[test]
fn cancelling_the_library_selection_is_a_clean_exit_even_at_the_deadline() {
    for expired in [false, true] {
        let result = check_desktop_startup(
            Ok(Some(std::process::ExitStatus::default())),
            expired,
            || panic!("程序已退出时不能继续检查服务"),
        );
        assert_eq!(result, Ok(DesktopStartup::Closed));
    }
}

#[test]
fn abnormal_exit_keeps_the_error_code_and_diagnostics() {
    #[cfg(unix)]
    let failed = {
        use std::os::unix::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(17 << 8)
    };
    #[cfg(windows)]
    let failed = {
        use std::os::windows::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(17)
    };
    let result = check_desktop_startup(Ok(Some(failed)), false, || {
        panic!("不应把其他程序的就绪结果当成本次启动成功")
    });
    let error = result.unwrap_err();
    assert!(error.contains("退出码 17"));
    assert!(error.contains("tauri-start-error.log"));
}

#[test]
fn slow_library_selection_does_not_imply_a_broken_window() {
    assert_eq!(
        check_desktop_startup(Ok(None), false, || Ok(false)),
        Ok(DesktopStartup::Waiting)
    );
    assert_eq!(
        check_desktop_startup(Ok(None), true, || Ok(false)),
        Ok(DesktopStartup::StillStarting)
    );
    assert!(STILL_STARTING.contains("选择或复制旧资料"));
    assert!(STILL_STARTING.contains("不会中断"));
    assert!(!STILL_STARTING.contains("空白"));
    assert_eq!(
        check_desktop_startup(Ok(None), true, || Ok(true)),
        Ok(DesktopStartup::Ready)
    );
    assert!(
        check_desktop_startup(Ok(None), true, || Err(std::io::Error::other("归属未知"))).is_err()
    );
    assert!(check_desktop_startup(
        Err(std::io::Error::other("读取进程状态失败")),
        false,
        || Ok(true)
    )
    .is_err());
}

#[test]
fn parse_port_reads_plain_value() {
    assert_eq!(parse_port("PORT=3002"), Some(3002));
    assert_eq!(parse_port("HOST=127.0.0.1\nPORT=8080\n"), Some(8080));
}

#[test]
fn parse_port_ignores_comments_and_quotes() {
    assert_eq!(parse_port("#PORT=9999\nPORT=3005"), Some(3005));
    assert_eq!(parse_port("PORT=\"3006\""), Some(3006));
    assert_eq!(parse_port("PORT=3007  # 端口"), Some(3007));
}

/// 回归:.env.example 里有 WEB_DEV_PORT=5173,决不能被当成 PORT
#[test]
fn parse_port_does_not_match_web_dev_port() {
    assert_eq!(parse_port("WEB_DEV_PORT=5173"), None);
    assert_eq!(parse_port("WEB_DEV_PORT=5173\nPORT=3001"), Some(3001));
}

#[test]
fn parse_port_absent_yields_none() {
    assert_eq!(parse_port("HOST=127.0.0.1\nCONNECTOR=mock"), None);
}

#[test]
fn probe_reports_free_for_closed_port() {
    let mut occupied = Vec::new();
    for _ in 0..8 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        if matches!(probe_port(addr), PortState::Free) {
            return;
        }
        occupied.push(addr);
    }
    panic!(
        "连续 8 个已释放的临时端口都被判为被占用,probe_port 的 Free 分支可能已失效:{occupied:?}"
    );
}

/// 端口上是非 Kedai 程序时必须判为 Occupied,而不是 Free
#[test]
fn probe_reports_occupied_for_foreign_server() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        }
    });
    std::thread::sleep(Duration::from_millis(100));
    assert!(matches!(probe_port(addr), PortState::Occupied));
}

/// 健康的 Kedai 响应必须被识别,否则会误判端口被占用而拒绝启动
#[test]
fn probe_recognizes_healthy_kedai() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf);
            let body = br#"{"ok":true,"ts":1786206964852}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(body);
        }
    });
    std::thread::sleep(Duration::from_millis(100));
    assert!(matches!(probe_port(addr), PortState::HealthyResponse));
}

#[test]
fn startup_paths_do_not_kill_unowned_processes() {
    let launcher = include_str!("main.rs");
    let desktop = include_str!("../../src-tauri/src/lib.rs");
    let startup = include_str!("../../start.ps1");
    assert!(!launcher[..launcher.find("#[cfg(test)]").unwrap()].contains("taskkill"));
    let exit = desktop
        .split("fn exit_now(app: &tauri::AppHandle)")
        .nth(1)
        .unwrap()
        .split("/// Android")
        .next()
        .unwrap();
    assert!(!exit.contains("process_owner"));
    assert!(!exit.contains("terminate"));
    let owner = include_str!("../../src-tauri/src/process_owner.rs");
    assert!(!owner.contains("TerminateProcess"));
    assert!(!owner.contains("PROCESS_TERMINATE"));
    assert!(!desktop.contains(".terminate()"));
    assert!(!desktop.contains("verified_other_instance"));
    assert!(!launcher.contains("接管已有实例"));
    assert!(!startup.contains("Get-Process -Name"));
    assert!(startup.contains("$proc.Kill()"));
}

#[cfg(windows)]
#[test]
fn healthy_response_from_another_pid_does_not_confirm_child_startup() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (release, wait) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 512];
        assert!(stream.read(&mut request).unwrap() > 0);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}")
            .unwrap();
        drop(stream);
        // 保持监听到归属查询结束；只持有本测试自己创建的端口。
        wait.recv().unwrap();
    });
    assert!(!child_service_ready(
        addr,
        std::process::id() + 1,
        &std::env::current_exe().unwrap()
    )
    .unwrap());
    release.send(()).unwrap();
    worker.join().unwrap();
}
