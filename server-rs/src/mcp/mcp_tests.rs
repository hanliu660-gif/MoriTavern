#![cfg(test)]
use super::*;
use crate::models::tool_policy::ToolRisk;
use crate::models::types::ToolContext;
// 测试自建真实注册表(McpManager::start 的装配行为需断言真实注册表状态);
// 生产代码不依赖 tools —— 见本文件头部「代际纪律」。
use crate::services::settings_service::RuntimeSettings;
use crate::tools::permissions::PermissionDecision;
use crate::tools::registry::ToolRegistry;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::{duplex, AsyncWriteExt, BufReader, DuplexStream};

#[test]
fn sanitize_server_name_normalizes_to_prefix_charset() {
    assert_eq!(sanitize_server_name("File System"), "file_system");
    assert_eq!(sanitize_server_name("fs-2.0"), "fs_2_0");
    assert_eq!(sanitize_server_name("  EDGE--case  "), "edge_case");
    assert_eq!(sanitize_server_name("文件系统"), "server", "全非法字符兜底");
    assert_eq!(sanitize_server_name(""), "server");
}

#[test]
fn prefixed_tool_name_has_mcp_prefix_and_length_cap() {
    assert_eq!(prefixed_tool_name("fs", "read_file"), "mcp_fs_read_file");
    let long = prefixed_tool_name("s", &"x".repeat(100));
    assert!(long.len() <= 64, "工具名应钳到 64 字符: {}", long.len());
    assert!(long.starts_with("mcp_s_"));
}

fn ctx() -> ToolContext {
    ToolContext {
        session_id: "s".into(),
        character_id: "c".into(),
        agent_depth: 0,
        scope: None,
        budget: None,
    }
}

fn allow() -> PermissionDecision {
    PermissionDecision {
        allowed: true,
        risk: ToolRisk::Dangerous,
        reason: "测试放行".into(),
        code: None,
    }
}

/// 内存管测试用的配置(不 spawn:直接走 attach)
fn cfg_mem(name: &str) -> McpServerConfig {
    McpServerConfig {
        name: name.into(),
        command: "kedai-mem-test-no-spawn".into(),
        args: vec![],
        enabled: true,
    }
}

/// 内存管假服务器:initialize/tools/list/tools/call 固定响应(与 client.rs 测试同范式)
fn mock_server(mut io: DuplexStream) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut reader = BufReader::new(&mut io);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let Ok(req) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            let Some(id) = req.get("id").cloned() else {
                continue;
            };
            let result = match req["method"].as_str().unwrap_or("") {
                "initialize" => {
                    json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "serverInfo": { "name": "mock", "version": "1" } })
                }
                "tools/list" => json!({ "tools": [
                    { "name": "read_file", "description": "读文件", "inputSchema": { "type": "object" } },
                ]}),
                "tools/call" => {
                    json!({ "content": [{ "type": "text", "text": "文件内容-甲乙丙" }] })
                }
                _ => json!({}),
            };
            let resp = json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string();
            if reader
                .get_mut()
                .write_all(format!("{resp}\n").as_bytes())
                .await
                .is_err()
            {
                break;
            }
            let _ = reader.get_mut().flush().await;
        }
    })
}

fn client_pair() -> (McpClient, DuplexStream) {
    let (a, b) = duplex(64 * 1024);
    let (ar, aw) = tokio::io::split(a);
    (McpClient::new(Box::new(ar), Box::new(aw)), b)
}

/// 可编程假服务器(list_changed 测试用):声明 `tools.listChanged`,
/// 按调用序号返回不同工具页,并在前两页响应后各推一条 list_changed 通知。
fn mock_server_list_changed(
    mut io: DuplexStream,
    pages: Vec<Vec<&'static str>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut reader = BufReader::new(&mut io);
        let mut line = String::new();
        let mut list_calls = 0usize;
        loop {
            line.clear();
            match reader.read_line(&mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let Ok(req) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            let Some(id) = req.get("id").cloned() else {
                continue;
            };
            let method = req["method"].as_str().unwrap_or("").to_string();
            let result = match method.as_str() {
                "initialize" => json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": { "tools": { "listChanged": true } },
                    "serverInfo": { "name": "mock", "version": "1" }
                }),
                "tools/list" => {
                    let idx = list_calls.min(pages.len().saturating_sub(1));
                    list_calls += 1;
                    let tools: Vec<Value> = pages[idx]
                        .iter()
                        .map(|n| json!({ "name": n, "description": "d" }))
                        .collect();
                    json!({ "tools": tools })
                }
                _ => json!({}),
            };
            let resp = json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string();
            if reader
                .get_mut()
                .write_all(format!("{resp}\n").as_bytes())
                .await
                .is_err()
            {
                return;
            }
            // 前两页响应后各推一条 list_changed(驱动重列与 diff)
            if method == "tools/list" && list_calls <= 2 {
                let note =
                    json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })
                        .to_string();
                if reader
                    .get_mut()
                    .write_all(format!("{note}\n").as_bytes())
                    .await
                    .is_err()
                {
                    return;
                }
            }
            let _ = reader.get_mut().flush().await;
        }
    })
}

/// 轮询等待条件(后台重列任务/异步回调不保证同步完成)
async fn wait_until(what: &str, cond: impl Fn() -> bool) {
    for _ in 0..300 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("等待超时: {what}");
}

/// 空配置/全禁用:start 零注册、零服务器(默认关路径的零副作用保证)
///
/// 代际倒置后 `start` 收「已过滤的服务器列表」,故本测试分两段断言:
/// ① 空列表(等价于 `mcp_enabled=false` 或设置里无服务器)→ 零副作用;
/// ② **宿主过滤语义**:`enabled=false` 的条目必须被宿主滤掉,不得进入 `start`。
///    过滤动作在组合根(`api/app_state.rs`),此处以同一规则复现并锁定契约。
#[tokio::test]
async fn start_with_empty_or_disabled_config_is_noop() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    let mut settings = RuntimeSettings::from_config(&crate::config::AppConfig::from_env());
    settings.mcp_servers = vec![McpServerConfig {
        name: "off".into(),
        command: "cmd".into(),
        args: vec![],
        enabled: false, // 显式禁用:不应起进程
    }];
    // 宿主过滤规则(与 api/app_state.rs 的启动装配一致)
    let servers: Vec<McpServerConfig> = settings
        .mcp_servers
        .iter()
        .filter(|s| s.enabled)
        .cloned()
        .collect();
    assert!(servers.is_empty(), "enabled=false 的服务器应被宿主滤除");
    mgr.start(servers, reg.clone()).await;
    assert_eq!(mgr.server_count(), 0);
    assert!(reg.list_definitions().is_empty(), "不应注册任何工具");
    assert!(mgr.snapshot().is_empty(), "无服务器时不产生台账条目");
}

/// 装配链路:握手 + tools/list → 工具以 mcp_{server}_{tool} 注册,
/// 执行器经注册表(120s 档)转发 tools/call 并拼接 text 结果;台账记工具名与协商版本。
#[tokio::test]
async fn attach_registers_prefixed_tools_that_forward_calls() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    mgr.start(vec![], reg.clone()).await; // 注入注册表(内存管路径)
    let (client, server_io) = client_pair();
    let server_task = mock_server(server_io);

    let n = mgr
        .attach(cfg_mem("File System"), "file_system".into(), client, None)
        .await
        .expect("装配应成功");
    assert_eq!(n, 1);
    assert_eq!(mgr.server_count(), 1);
    let snap = mgr.snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].state, "running");
    assert_eq!(
        snap[0].tool_names,
        vec!["mcp_file_system_read_file".to_string()],
        "台账应记录工具名"
    );
    assert_eq!(
        snap[0].protocol_version.as_deref(),
        Some("2025-06-18"),
        "协商版本应记录"
    );

    let defs = reg.list_definitions();
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].name, "mcp_file_system_read_file", "工具名应带前缀");
    assert!(defs[0].description.contains("[MCP·file_system]"));
    // MCP 档超时 120s(register_with_timeout 单工具档)
    let tool = reg.get("mcp_file_system_read_file").unwrap();
    assert_eq!(tool.timeout, Some(MCP_TOOL_TIMEOUT));

    let out = reg
        .execute_with_decision(
            "mcp_file_system_read_file",
            r#"{"path":"a.txt"}"#,
            ctx(),
            &allow(),
        )
        .await
        .expect("转发调用应成功");
    assert_eq!(out, "文件内容-甲乙丙");

    // shutdown(进程退出路径):句柄清空,残留注册项调用报「连接已关闭」而不是悬挂
    mgr.shutdown().await;
    assert_eq!(mgr.server_count(), 0);
    let err = reg
        .execute_with_decision(
            "mcp_file_system_read_file",
            r#"{"path":"a.txt"}"#,
            ctx(),
            &allow(),
        )
        .await
        .unwrap_err();
    assert!(err.contains("连接已关闭"), "关闭后调用应明确失败: {err}");

    // 注册表执行器仍持有 client Arc(写端未关),假服务器等不到 EOF——直接 abort
    server_task.abort();
}

/// 握手失败的台:attach 返回 Err 且不残留台账/注册项(调用方据此记 failed)
#[tokio::test]
async fn attach_failure_leaves_no_trace() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    mgr.start(vec![], reg.clone()).await;
    let (client, server_io) = client_pair();
    drop(server_io); // 对端直接断开 → initialize 必失败
    let err = mgr
        .attach(cfg_mem("broken"), "broken".into(), client, None)
        .await
        .unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(mgr.server_count(), 0);
    assert!(
        mgr.snapshot().is_empty(),
        "失败不留台账(由调用方 set_failed 记录)"
    );
    assert!(reg.list_definitions().is_empty());
}

/// 回归(2026-10-07 真实模型实测抓出):注册表注入与总开关**解耦**——启动时
/// `mcp_enabled=false`(start 未跑)的实例,经 `install_registry` 注入后,
/// 运行期手动 start/restart 必须可用(否则「改配置 → 重连」整条路直接失败)。
#[tokio::test]
async fn registry_installed_at_boot_enables_runtime_start() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    mgr.install_registry(reg.clone());
    let (client, server_io) = client_pair();
    let server_task = mock_server(server_io);
    let n = mgr
        .attach(cfg_mem("fs"), "fs".into(), client, None)
        .await
        .expect("注入注册表后运行期装配应成功");
    assert_eq!(n, 1);
    assert!(reg.get("mcp_fs_read_file").is_some());
    server_task.abort();
}

/// 停止(PLGM 2.5):注销工具、state=stopped、未知服务器返回 false;
/// 停止后的服务器侧关闭**不得翻回 failed**(主动 stop 的 reader abort 不触发死亡回调)。
#[tokio::test]
async fn stop_unregisters_tools_and_reports_state() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    mgr.start(vec![], reg.clone()).await;
    let (client, server_io) = client_pair();
    let server_task = mock_server(server_io);
    mgr.attach(cfg_mem("fs"), "fs".into(), client, None)
        .await
        .expect("装配应成功");
    assert_eq!(mgr.server_count(), 1);

    assert!(mgr.stop("fs").await, "命中服务器应返回 true");
    assert_eq!(mgr.server_count(), 0);
    assert_eq!(mgr.snapshot()[0].state, "stopped");
    assert!(reg.get("mcp_fs_read_file").is_none(), "停止应注销工具");
    assert!(!mgr.stop("nope").await, "未知服务器应返回 false");

    server_task.abort();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        mgr.snapshot()[0].state,
        "stopped",
        "停止态不得被死亡回调翻改"
    );
}

/// 死亡注销(L16①,PLGM 2.4):读循环 EOF → 工具注销 + state=failed + last_error 留痕
#[tokio::test]
async fn server_death_unregisters_tools_and_marks_failed() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    mgr.start(vec![], reg.clone()).await;
    let (client, server_io) = client_pair();
    let server_task = mock_server(server_io);
    mgr.attach(cfg_mem("fs"), "fs".into(), client, None)
        .await
        .expect("装配应成功");
    assert!(reg.get("mcp_fs_read_file").is_some());

    // 服务器死亡(stdout EOF):abort 假服务器任务 → 其持有的对端被 drop
    server_task.abort();
    wait_until("死亡注销生效", || {
        mgr.snapshot().first().map(|s| s.state) == Some("failed")
            && reg.get("mcp_fs_read_file").is_none()
    })
    .await;
    let snap = &mgr.snapshot()[0];
    assert!(
        snap.last_error.as_deref().unwrap_or("").contains("重启"),
        "last_error 应含重启指引: {snap:?}"
    );
    assert!(snap.tool_names.is_empty(), "工具台账应清空");
    assert_eq!(mgr.server_count(), 0);
    // 注销后调用报「未注册」(不再悬挂)
    let err = reg
        .execute_with_decision("mcp_fs_read_file", "{}", ctx(), &allow())
        .await
        .unwrap_err();
    assert!(err.contains("未注册"), "{err}");
}

/// list_changed 重列(PLGM 2.3):声明能力位 → 通知驱动 diff——先增后减,单飞 + 尾随收尾
#[tokio::test]
async fn list_changed_drives_tool_diff() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    mgr.start(vec![], reg.clone()).await;
    let (client, server_io) = client_pair();
    let server_task =
        mock_server_list_changed(server_io, vec![vec!["t1"], vec!["t1", "t2"], vec!["t2"]]);
    let n = mgr
        .attach(cfg_mem("mock"), "mock".into(), client, None)
        .await
        .expect("装配应成功");
    assert_eq!(n, 1, "首次列出 1 个工具");
    assert!(reg.get("mcp_mock_t1").is_some());

    // 第一轮重列:新增 t2
    wait_until("重列新增 t2", || reg.get("mcp_mock_t2").is_some()).await;
    // 第二轮重列:移除 t1(单飞 + 尾随收尾)
    wait_until("重列移除 t1", || reg.get("mcp_mock_t1").is_none()).await;
    assert!(reg.get("mcp_mock_t2").is_some(), "t2 应保留");
    assert_eq!(
        mgr.snapshot()[0].tool_names,
        vec!["mcp_mock_t2".to_string()],
        "台账应反映最终工具集"
    );
    mgr.shutdown().await;
    server_task.abort();
}

/// 冲突预检(裁定 7):服务器 sanitize 名碰撞 → 后到者跳过并记 last_error,不起进程
#[tokio::test]
async fn start_conflict_precheck_skips_later_server() {
    let reg = Arc::new(ToolRegistry::new());
    let mgr = McpManager::empty();
    let mk = |name: &str| McpServerConfig {
        name: name.into(),
        // 不存在的命令:首台 spawn 快速失败(不遗留长驻进程)
        command: "kedai-no-such-command-9z8y7x".into(),
        args: vec![],
        enabled: true,
    };
    mgr.start(vec![mk("File System"), mk("file-system")], reg.clone())
        .await;
    let snap = mgr.snapshot();
    assert_eq!(snap.len(), 2, "两台都应留台账");
    let first = snap.iter().find(|s| s.name == "File System").unwrap();
    let second = snap.iter().find(|s| s.name == "file-system").unwrap();
    assert_eq!(first.state, "failed");
    assert!(
        first
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("启动失败"),
        "首台应记 spawn 失败: {first:?}"
    );
    assert_eq!(second.state, "failed");
    assert!(
        second.last_error.as_deref().unwrap_or("").contains("冲突"),
        "后到者应记冲突跳过: {second:?}"
    );
}
