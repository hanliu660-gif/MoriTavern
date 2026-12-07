#![cfg(test)]
use super::*;

fn tmpdir(tag: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("kedai-launcher-test-{tag}-{stamp}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn extract_json_string_reads_compact_json() {
    let json =
        r#"{"version":"0.2.0","build_time":"2026-08-28T12:00:00Z","dist_hash":"abc123"}"#;
    assert_eq!(
        extract_json_string(json, "dist_hash"),
        Some("abc123".to_string())
    );
    assert_eq!(
        extract_json_string(json, "version"),
        Some("0.2.0".to_string())
    );
    assert_eq!(extract_json_string(json, "missing"), None);
    // 空值与无引号值都不该误判
    assert_eq!(
        extract_json_string(r#"{"dist_hash":""}"#, "dist_hash"),
        None
    );
    assert_eq!(
        extract_json_string(r#"{"dist_hash":123}"#, "dist_hash"),
        None
    );
}

/// 双击/连点会起两份启动器:第二份必须被互斥体挡掉,否则检测弹窗会叠两份。
#[cfg(windows)]
#[test]
fn single_instance_guard_rejects_second_holder() {
    let name = format!(r"Local\Kedai-Launcher-Test-{}", std::process::id());
    assert!(acquire_named_instance(&name), "首份启动器应能取得互斥体");
    assert!(
        !acquire_named_instance(&name),
        "同名互斥体已存在时第二份必须判定为重复实例"
    );
}

/// 端口被旧实例占用时不再单独弹窗:接管说明并入构建/启动决策弹窗。
#[test]
fn port_prompt_merges_into_build_decision() {
    assert!(
        needs_port_confirmation(true, false),
        "没有构建决策时仍需单独征询端口接管"
    );
    assert!(
        !needs_port_confirmation(true, true),
        "已展示启动决策后不得再弹第二个窗口征询端口"
    );
    assert!(!needs_port_confirmation(false, false));
    assert!(!needs_port_confirmation(false, true));
}

/// 接管说明区分正式版核验接管与增量版要求端口空闲。
#[test]
fn takeover_note_mentions_port_only_when_busy() {
    assert!(port_takeover_note(3001, false).is_empty());
    let note = port_takeover_note(3001, true);
    assert!(note.contains("3001"));
    assert!(note.contains("核对程序路径与数据目录"));
    assert!(note.contains("增量测试版要求先手动关闭"));
}

#[test]
fn incremental_build_fresh_tracks_debug_and_web_dist() {
    let root = tmpdir("incremental");
    std::fs::create_dir_all(root.join("server-rs/src")).unwrap();
    std::fs::create_dir_all(root.join("web/src")).unwrap();
    std::fs::create_dir_all(root.join("server-rs/target/debug")).unwrap();
    std::fs::create_dir_all(root.join("web/dist")).unwrap();
    std::fs::write(root.join("server-rs/src/lib.rs"), b"fn main() {}").unwrap();
    std::fs::write(root.join("web/src/App.vue"), b"<template />").unwrap();

    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(
        root.join("server-rs/target/debug/mori-server.exe"),
        b"debug",
    )
    .unwrap();
    std::fs::write(root.join("web/dist/index.html"), b"<html />").unwrap();
    assert!(
        incremental_build_fresh_within(&root, Duration::ZERO),
        "产物比源码新时增量构建应判定为已覆盖"
    );

    // 再改源码(超过 0 容忍)→ 增量产物不再是当前源码的编译结果
    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(
        root.join("web/src/App.vue"),
        b"<template>changed</template>",
    )
    .unwrap();
    assert!(
        !incremental_build_fresh_within(&root, Duration::ZERO),
        "web 源码更新后 web/dist 必须重编"
    );

    // 缺少任一端产物都视为未覆盖
    std::fs::remove_file(root.join("web/dist/index.html")).unwrap();
    assert!(!incremental_build_fresh_within(
        &root,
        Duration::from_secs(120)
    ));

    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn drift_detects_mismatch_and_tolerates_missing_sidecar() {
    let root = tmpdir("drift");
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    let test_exe = dist.join("mori-server.exe");
    let desktop = dist.join("Kedai.exe");
    std::fs::write(&test_exe, b"a").unwrap();
    std::fs::write(&desktop, b"b").unwrap();

    // sidecar 缺失(旧产物)→ 无法判定,绝不能误报漂移
    assert!(!versions_drifted(&root, &desktop));

    let stamp =
        |h: &str| format!(r#"{{"version":"0.2.0","build_time":"t","dist_hash":"{h}"}}"#);
    std::fs::write(dist.join("mori-server.exe.build.json"), stamp("aaa")).unwrap();
    std::fs::write(dist.join("Kedai.exe.build.json"), stamp("aaa")).unwrap();
    assert!(!versions_drifted(&root, &desktop), "指纹一致不算漂移");

    std::fs::write(dist.join("Kedai.exe.build.json"), stamp("bbb")).unwrap();
    assert!(versions_drifted(&root, &desktop), "指纹不一致必须判漂移");

    // 测试版产物缺失(未构建过)→ 不误报
    std::fs::remove_file(&test_exe).unwrap();
    assert!(!versions_drifted(&root, &desktop));

    std::fs::remove_dir_all(&root).ok();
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
fn pristine_detects_untouched_dir() {
    let d = tmpdir("pristine");
    assert!(looks_pristine(&d), "空目录应判为未使用");

    std::fs::create_dir_all(d.join("characters")).unwrap();
    std::fs::write(d.join("characters/builtin-system.json"), "{}").unwrap();
    assert!(looks_pristine(&d), "只有内置角色仍应判为未使用");

    std::fs::remove_dir_all(&d).ok();
}

/// 关键安全性:目标目录一旦有真实数据就绝不能被迁移覆盖
#[test]
fn pristine_rejects_used_dir() {
    let d = tmpdir("used-settings");
    std::fs::write(d.join("settings.json"), "{}").unwrap();
    assert!(!looks_pristine(&d), "有 settings.json 说明已被使用");
    std::fs::remove_dir_all(&d).ok();

    let d2 = tmpdir("used-chars");
    std::fs::create_dir_all(d2.join("characters")).unwrap();
    std::fs::write(d2.join("characters/my-card.json"), "{}").unwrap();
    assert!(!looks_pristine(&d2), "有自建角色卡说明已被使用");
    std::fs::remove_dir_all(&d2).ok();
}

#[test]
fn copy_tree_copies_recursively_and_skips_noise() {
    let src = tmpdir("copy-src");
    let dst = tmpdir("copy-dst");

    std::fs::write(src.join("kedai.db"), b"DB").unwrap();
    std::fs::write(src.join("settings.json"), b"{}").unwrap();
    std::fs::write(src.join("server.log"), b"noise").unwrap();
    std::fs::write(src.join(".verify-wb.mjs"), b"noise").unwrap();
    std::fs::write(src.join("settings.json.bak-before-x"), b"noise").unwrap();
    std::fs::write(src.join("kedai.db-wal"), b"WAL").unwrap();
    std::fs::write(src.join("kedai.db-shm"), b"SHM").unwrap();
    std::fs::create_dir_all(src.join("characters")).unwrap();
    std::fs::write(src.join("characters/card.json"), b"card").unwrap();

    let n = copy_tree(&src, &dst, 42).unwrap();

    assert!(dst.join("kedai.db").is_file());
    assert!(dst.join("settings.json").is_file());
    assert!(dst.join("characters/card.json").is_file());
    assert!(!dst.join("server.log").exists(), "日志不该迁移");
    assert!(!dst.join(".verify-wb.mjs").exists(), "开发残留不该迁移");
    assert!(
        !dst.join("settings.json.bak-before-x").exists(),
        "旧备份不该迁移"
    );
    // WAL/SHM 与特定主库强绑定,搬过去会导致 SQLite 回放不匹配的 WAL 而损坏数据
    assert!(!dst.join("kedai.db-wal").exists(), "WAL 绝不能迁移");
    assert!(!dst.join("kedai.db-shm").exists(), "SHM 绝不能迁移");
    assert_eq!(n, 3, "应只迁移 3 个有效文件");

    std::fs::remove_dir_all(&src).ok();
    std::fs::remove_dir_all(&dst).ok();
}

/// 覆盖前必须留下可回滚的备份
#[test]
fn copy_tree_backs_up_before_overwrite() {
    let src = tmpdir("bak-src");
    let dst = tmpdir("bak-dst");
    std::fs::write(src.join("settings.json"), b"NEW").unwrap();
    std::fs::write(dst.join("settings.json"), b"OLD").unwrap();

    copy_tree(&src, &dst, 42).unwrap();

    assert_eq!(std::fs::read(dst.join("settings.json")).unwrap(), b"NEW");
    assert_eq!(
        std::fs::read(dst.join("settings.json.bak-42")).unwrap(),
        b"OLD",
        "原文件必须完整保留以便回滚"
    );

    std::fs::remove_dir_all(&src).ok();
    std::fs::remove_dir_all(&dst).ok();
}

/// 端口空闲时不得误报为被占用(否则启动器会拒绝启动)。
///
/// **不能写成「bind(:0) 拿到端口 → drop → 断言 Free」**:drop 之后端口立即回到
/// 系统临时端口池,本文件另两个 probe 用例并发的 `bind(:0)` 可能马上拿回同一个
/// 端口,probe 便连上那个监听者判成 Occupied。实测(本机 4 个测试线程,对齐 CI
/// 4 vCPU runner):200 轮红 2 次,失败点恒为本用例;32 线程下 20 轮红 1 次。
/// CI run 41309317403 的 launcher 段(2.6s 内判红)即此,不是产品缺陷。
///
/// 改为**换端口重试**:每次取一个新的临时端口,只有连续多次采样都被占用才判失败
/// ——真回归(probe 的 Free 分支失效)会全红,不会因重试而蒙混过关。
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
    panic!("连续 8 个已释放的临时端口都被判为被占用,probe_port 的 Free 分支可能已失效:{occupied:?}");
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
    assert!(!child_service_ready(addr, std::process::id() + 1).unwrap());
    release.send(()).unwrap();
    worker.join().unwrap();
}
