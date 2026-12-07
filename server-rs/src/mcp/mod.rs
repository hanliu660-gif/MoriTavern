// MCP stdio 客户端管理(批次 6.2;L3 隔离;docs/契约-架构与数据.md §2.5)。
//
// 边界:v1 只做 stdio transport + tools(不做 SSE/HTTP,不做 resources/prompts);
// 仅在启动时装配(mcp_enabled=false 时完全跳过:零进程、零注册),运行期改设置
// 不回溯重连,重启后生效。
//
// 权限:MCP 工具名带 mcp_ 前缀,不命中任何内建分类——permissions.rs default_risk
// 的「未知工具按 Dangerous 处理」自动覆盖全部 MCP 工具,无需额外分类工作。
//
// ## 代际纪律(L3 青层·活;2026-09-14 依赖倒置)
//
// 本模块**只依赖 L1**:配置词汇(`models::tool_policy::McpServerConfig`)、
// 工具定义与注册窄接口(`models::types::{ToolDefinition, ToolExecutor, ToolRegistrar}`)。
// 它**不再** `use crate::services::` 或 `use crate::tools::`——L3 不得依赖 L2。
//
// 配置的获取方式随之改变:宿主(组合根)读设置后,把 `Vec<McpServerConfig>` **传参**进来,
// 而不是让本模块自己去读 `RuntimeSettings`（后者是 L2 类型）。注册工具则经
// `&dyn ToolRegistrar` 由宿主注入,而非直接持有 L2 的 `ToolRegistry`。
// 这与 `task_core::TaskBackend` 断开 `task_engine→task_service` 是同一手法。
pub mod client;
pub mod process;

use crate::models::tool_policy::McpServerConfig;
use crate::models::types::{ToolDefinition, ToolExecutor, ToolRegistrar};
use futures::future::BoxFuture;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use client::McpClient;
use process::McpProcess;

/// MCP 工具执行超时(注册表单工具档):外部服务器冷调用/大数据可能慢于内建工具,
/// 放宽到 120s;客户端内部 tools/call 超时 110s 略小于本档,保证先拿到可读错误。
pub const MCP_TOOL_TIMEOUT: Duration = Duration::from_secs(120);

/// 单个已装配服务器(运行句柄):client 供执行器转发,process 句柄 Drop 即杀(防孤儿)。
struct ServerHandle {
    /// 句柄表持有一份 client Arc(执行器闭包另持 Arc 转发调用);
    /// shutdown/stop 经此 Arc 主动 close——执行器持有的 Arc 会让 client 存活,
    /// 没有主动 close 的话,关停后的残留注册项调用会悬挂而非快速失败。
    client: Arc<McpClient>,
    /// None 仅出现于内存管测试(无真实进程)
    _process: Option<McpProcess>,
}

/// 单台服务器运行态(管理器内部三态;`disabled` 由 API 层按设置快照派生,不属内部状态)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpServerState {
    Running,
    Failed,
    Stopped,
}

impl McpServerState {
    /// 线格式(running/failed/stopped;GET /api/mcp/servers 直接透出)
    pub fn as_str(&self) -> &'static str {
        match self {
            McpServerState::Running => "running",
            McpServerState::Failed => "failed",
            McpServerState::Stopped => "stopped",
        }
    }
}

/// 单台服务器台账:配置 + 状态 + 工具名 + 最近错误(注销/重启/重列 diff 的单一事实源)。
struct ServerRuntime {
    raw_name: String,
    sanitized: String,
    state: McpServerState,
    /// 本台已注册工具的完整名(死亡注销/停止注销/重列 diff 都以此为准)
    tool_names: Vec<String>,
    last_error: Option<String>,
    protocol_version: Option<String>,
    handle: Option<ServerHandle>,
    /// `list_changed` 重列单飞标记(裁定 9:单飞 + 尾随)
    relist_running: bool,
    relist_pending: bool,
}

/// GET 面快照(不泄漏内部结构与锁)
#[derive(Debug, Clone)]
pub struct ServerSnapshot {
    pub name: String,
    pub state: &'static str,
    pub tool_names: Vec<String>,
    pub last_error: Option<String>,
    pub protocol_version: Option<String>,
}

/// 管理器内部态(整个管理器以 Arc 共享:异步回调需 Weak 引用,防 Arc 环)。
struct Inner {
    /// key = 原始服务器名(展示与 API 寻址用);工具前缀用 sanitized。
    servers: Mutex<HashMap<String, ServerRuntime>>,
    /// 注册表窄接口(首次 start 注入;死亡注销/重列回调复用)
    registry: Mutex<Option<Arc<dyn ToolRegistrar>>>,
}

/// MCP 管理器:服务器句柄与台账。内部可变,锁内不跨 .await(仅同步取放);
/// 任何位置**不同时持两把锁**(registry 与 servers 一律顺序取放,防锁序死锁)。
pub struct McpManager {
    inner: Arc<Inner>,
}

impl McpManager {
    /// 空管理器(mcp_enabled=false 或缺省路径:零进程、零注册)
    pub fn empty() -> Self {
        McpManager {
            inner: Arc::new(Inner {
                servers: Mutex::new(HashMap::new()),
                registry: Mutex::new(None),
            }),
        }
    }

    fn lock_servers(&self) -> std::sync::MutexGuard<'_, HashMap<String, ServerRuntime>> {
        self.inner.servers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn registry(&self) -> Option<Arc<dyn ToolRegistrar>> {
        self.inner
            .registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 注入注册表窄接口(幂等覆盖)。**与总开关无关**:组合根在启动路径**无条件**注入——
    /// 运行期「改配置 → 重连」(PLGM 3)完全可能发生在启动时 `mcp_enabled=false` 的实例上,
    /// 那时若未注入,restart/start 会以「尚未注入注册表」失败(2026-10-07 真实模型实测抓出)。
    pub fn install_registry(&self, registry: Arc<dyn ToolRegistrar>) {
        *self
            .inner
            .registry
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(registry);
    }

    /// 运行中(running)的服务器数(启动日志/测试断言用)
    pub fn server_count(&self) -> usize {
        self.lock_servers()
            .values()
            .filter(|r| matches!(r.state, McpServerState::Running))
            .count()
    }

    /// 全量快照(API 层 GET /api/mcp/servers 用;按名字排序确定)
    pub fn snapshot(&self) -> Vec<ServerSnapshot> {
        let mut out: Vec<ServerSnapshot> = self
            .lock_servers()
            .values()
            .map(|r| ServerSnapshot {
                name: r.raw_name.clone(),
                state: r.state.as_str(),
                tool_names: r.tool_names.clone(),
                last_error: r.last_error.clone(),
                protocol_version: r.protocol_version.clone(),
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// 启动装配:遍历给定服务器,逐个 spawn → 握手 → 分页 tools/list → 注册工具。
    ///
    /// **入参而非自读设置**:`servers` 由宿主(组合根)从 `RuntimeSettings` 过滤 `enabled`
    /// 后传入;`registry` 是 L1 的窄接口 `Arc<dyn ToolRegistrar>`(Arc 供死亡/重列异步回调复用)。
    ///
    /// 单台失败(spawn 失败/握手失败/协议错误)记 `state=failed` + `last_error`,不影响其余
    /// 服务器;服务器名 sanitize 冲突**先到者生效、后到者跳过并记错**(不覆盖,裁定 7)。
    pub async fn start(&self, servers: Vec<McpServerConfig>, registry: Arc<dyn ToolRegistrar>) {
        self.install_registry(registry);
        // 冲突预检(不起进程):sanitize 名唯一,后到者跳过并记 last_error
        let mut seen: HashMap<String, String> = HashMap::new();
        for rt in self.lock_servers().values() {
            seen.insert(rt.sanitized.clone(), rt.raw_name.clone());
        }
        let mut accepted: Vec<(McpServerConfig, String)> = Vec::new();
        for cfg in servers {
            let sanitized = sanitize_server_name(&cfg.name);
            if let Some(first) = seen.get(&sanitized) {
                let msg =
                    format!("服务器名与「{first}」sanitize 后冲突(同为 {sanitized}),已跳过装配");
                tracing::warn!(server = cfg.name, error = %msg, "MCP 服务器装配跳过");
                self.record_skipped(&cfg, &sanitized, msg);
                continue;
            }
            seen.insert(sanitized.clone(), cfg.name.clone());
            accepted.push((cfg, sanitized));
        }
        for (cfg, sanitized) in accepted {
            self.start_one(cfg, sanitized).await;
        }
    }

    /// 跳过条目记台账(failed + last_error),供 GET 面如实展示
    fn record_skipped(&self, cfg: &McpServerConfig, sanitized: &str, error: String) {
        self.lock_servers().insert(
            cfg.name.clone(),
            ServerRuntime {
                raw_name: cfg.name.clone(),
                sanitized: sanitized.to_string(),
                state: McpServerState::Failed,
                tool_names: Vec::new(),
                last_error: Some(error),
                protocol_version: None,
                handle: None,
                relist_running: false,
                relist_pending: false,
            },
        );
    }

    /// 失败记台账(spawn/装配失败路径;幂等覆盖)
    fn set_failed(&self, raw_name: &str, sanitized: &str, error: String) {
        let mut g = self.lock_servers();
        let entry = g
            .entry(raw_name.to_string())
            .or_insert_with(|| ServerRuntime {
                raw_name: raw_name.to_string(),
                sanitized: sanitized.to_string(),
                state: McpServerState::Failed,
                tool_names: Vec::new(),
                last_error: None,
                protocol_version: None,
                handle: None,
                relist_running: false,
                relist_pending: false,
            });
        entry.state = McpServerState::Failed;
        entry.last_error = Some(error);
        entry.handle = None;
        entry.tool_names.clear();
    }

    /// 启动单台:spawn → attach;失败隔离(不影响其余服务器)。
    /// 启动装配、手动 start、restart 共用本入口。
    async fn start_one(&self, cfg: McpServerConfig, sanitized: String) {
        let tag = cfg.name.clone();
        match McpProcess::spawn(&cfg) {
            Ok((process, client)) => {
                match self
                    .attach(cfg, sanitized.clone(), client, Some(process))
                    .await
                {
                    Ok(n) => tracing::info!(server = tag, tools = n, "MCP 服务器已装配"),
                    Err(e) => {
                        tracing::warn!(server = tag, error = %e, "MCP 服务器装配失败,已禁用该服务器");
                        self.set_failed(&tag, &sanitized, e);
                    }
                }
            }
            Err(e) => {
                tracing::warn!(server = tag, error = %e, "MCP 服务器启动失败,已禁用该服务器");
                self.set_failed(&tag, &sanitized, e);
            }
        }
    }

    /// 停止单台:主动 close + kill + 注销其工具,state=stopped(保留配置供重启)。
    /// 幂等;未知服务器返回 false(API 层转 404)。
    pub async fn stop(&self, raw_name: &str) -> bool {
        let (handle, tool_names) = {
            let mut g = self.lock_servers();
            let Some(rt) = g.get_mut(raw_name) else {
                return false;
            };
            rt.state = McpServerState::Stopped;
            rt.last_error = None;
            (rt.handle.take(), std::mem::take(&mut rt.tool_names))
        };
        if let Some(h) = &handle {
            h.client.close();
        }
        if let Some(registry) = self.registry() {
            for name in &tool_names {
                registry.unregister(name);
            }
        }
        drop(handle); // kill_on_drop 收进程
        tracing::info!(server = raw_name, "MCP 服务器已停止,工具已注销");
        true
    }

    /// 重启单台(裁定 8):stop(注销旧工具)→ 以**传入的新配置** start。
    /// 未知服务器等价于首次启动;restart 读「当前扁平设置快照」由 API 层负责传入。
    pub async fn restart(&self, cfg: McpServerConfig) {
        let _ = self.stop(&cfg.name).await;
        let sanitized = sanitize_server_name(&cfg.name);
        self.start_one(cfg, sanitized).await;
    }

    /// 手动启动(裁定 8):已在运行则幂等无操作;否则以传入配置启动。
    /// 是否受该条 `enabled` 字段阻断由调用方(API 层)决定——显式动作不受设置字段阻断。
    pub async fn start_manual(&self, cfg: McpServerConfig) {
        let running = self
            .lock_servers()
            .get(&cfg.name)
            .map(|r| matches!(r.state, McpServerState::Running))
            .unwrap_or(false);
        if running {
            return;
        }
        let sanitized = sanitize_server_name(&cfg.name);
        self.start_one(cfg, sanitized).await;
    }

    /// 装配单台(含内存管测试路径):退出/通知回调 → 握手 → 分页 tools/list →
    /// 工具名冲突预检 → 注册 → 台账入库。任何一步失败即 kill 进程并 Err。
    async fn attach(
        &self,
        cfg: McpServerConfig,
        sanitized: String,
        client: McpClient,
        process: Option<McpProcess>,
    ) -> Result<usize, String> {
        let Some(registry) = self.registry() else {
            return Err("MCP 管理器尚未注入注册表(应由 start 首参注入)".into());
        };
        let client = Arc::new(client);
        // 死亡回调(PLGM 2.4):注销本台全部工具 + state=failed(Weak 防 Arc 环)
        let weak = Arc::downgrade(&self.inner);
        let sanitized_exit = sanitized.clone();
        client.set_exit_hook(Arc::new(move || {
            if let Some(inner) = weak.upgrade() {
                handle_server_exit(&inner, &sanitized_exit);
            }
        }));
        // 握手;失败即回收进程
        if let Err(e) = client.initialize().await {
            if let Some(mut p) = process {
                p.kill().await;
            }
            return Err(e);
        }
        let outcome = client.initialize_outcome();
        // 通知通道(PLGM 2.3):能力门控——仅在服务器声明 tools.listChanged 时安装;
        // 装在 tools/list 之前,避免「首轮列完后立刻来的通知」落空
        if outcome
            .as_ref()
            .map(|o| o.supports_tools_list_changed())
            .unwrap_or(false)
        {
            let weak = Arc::downgrade(&self.inner);
            let sanitized_note = sanitized.clone();
            client.set_notification_hook(Arc::new(move |method, _params| {
                if method == "notifications/tools/list_changed" {
                    if let Some(inner) = weak.upgrade() {
                        spawn_relist(inner, sanitized_note.clone());
                    }
                }
            }));
        }
        let tools = match client.list_tools().await {
            Ok(t) => t,
            Err(e) => {
                // 装配失败:显式 kill(Drop 的 kill_on_drop 是兜底,这里立即回收)
                if let Some(mut p) = process {
                    p.kill().await;
                }
                return Err(e);
            }
        };
        let protocol_version = outcome.as_ref().map(|o| o.protocol_version.clone());
        // 工具名冲突预检(裁定 7):同服务器内 sanitize/截断后重名 → 只跳过该工具并记错
        let mut tool_errors: Vec<String> = Vec::new();
        let mut registered_names: Vec<String> = Vec::new();
        for tool in &tools {
            let full_name = prefixed_tool_name(&sanitized, &tool.name);
            if registered_names.contains(&full_name) {
                tool_errors.push(format!(
                    "工具 {} 的注册名 {full_name} 与同服务器另一工具冲突,已跳过",
                    tool.name
                ));
                continue;
            }
            register_mcp_tool(&registry, &sanitized, &client, tool);
            registered_names.push(full_name);
        }
        if !tool_errors.is_empty() {
            tracing::warn!(
                server = %cfg.name,
                errors = %tool_errors.join("; "),
                "MCP 工具存在命名冲突,已部分注册"
            );
        }
        let registered = registered_names.len();
        self.lock_servers().insert(
            cfg.name.clone(),
            ServerRuntime {
                raw_name: cfg.name.clone(),
                sanitized,
                state: McpServerState::Running,
                tool_names: registered_names,
                last_error: if tool_errors.is_empty() {
                    None
                } else {
                    Some(tool_errors.join("; "))
                },
                protocol_version,
                handle: Some(ServerHandle {
                    client,
                    _process: process,
                }),
                relist_running: false,
                relist_pending: false,
            },
        );
        Ok(registered)
    }

    /// 关闭全部服务器(进程退出路径):先主动 close 协议层(在飞/后续请求快速失败,不悬挂),
    /// 再清空台账——各 ServerHandle Drop 时 kill_on_drop 杀进程。
    /// 与 stop 的区别:不注销已注册工具(进程即将整体退出,残留注册项的调用会以
    /// 「连接已关闭」快速失败,不会悬挂)。
    pub async fn shutdown(&self) {
        let handles: Vec<ServerHandle> = {
            let mut g = self.lock_servers();
            g.drain().filter_map(|(_, rt)| rt.handle).collect()
        };
        for h in &handles {
            h.client.close();
        }
        drop(handles); // 显式落 Drop 语义(kill 进程、abort stderr 任务)
    }
}

/// 构造并注册单个 MCP 工具(attach 与 relist 共用);调用方负责名字去重。
/// MCP 工具标记为外部来源:参数对引擎不透明,三档授权模式按系统路径扫描处理。
fn register_mcp_tool(
    registry: &Arc<dyn ToolRegistrar>,
    sanitized: &str,
    client: &Arc<McpClient>,
    tool: &client::McpToolInfo,
) {
    let definition = ToolDefinition {
        name: prefixed_tool_name(sanitized, &tool.name),
        description: if tool.description.is_empty() {
            format!("[MCP·{sanitized}] {}", tool.name)
        } else {
            format!("[MCP·{sanitized}] {}", tool.description)
        },
        parameters: tool.input_schema.clone(),
    };
    let call_client = client.clone();
    let remote_name = tool.name.clone();
    let execute: ToolExecutor = Arc::new(
        move |args: Value, _ctx| -> BoxFuture<'static, Result<String, String>> {
            let call_client = call_client.clone();
            let remote_name = remote_name.clone();
            Box::pin(async move { call_client.call_tool(&remote_name, args).await })
        },
    );
    registry.register_external(
        definition,
        execute,
        Some(MCP_TOOL_TIMEOUT),
        crate::models::tool_policy::ToolOrigin::Mcp,
    );
}

/// 服务器死亡(读循环 EOF/错误/超限):注销其全部工具、state=failed、留 last_error。
/// 由 client 的退出回调触发(Weak 升级成功才执行;管理器已销毁则忽略)。幂等。
fn handle_server_exit(inner: &Inner, sanitized: &str) {
    let registry = inner
        .registry
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let mut g = inner.servers.lock().unwrap_or_else(|e| e.into_inner());
    let Some(rt) = g
        .values_mut()
        .find(|r| r.sanitized == sanitized && matches!(r.state, McpServerState::Running))
    else {
        return;
    };
    if let Some(registry) = &registry {
        for name in rt.tool_names.drain(..) {
            registry.unregister(&name);
        }
    }
    rt.state = McpServerState::Failed;
    rt.last_error = Some(
        "服务器进程已退出(stdout EOF 或读错误)。下一步:可在设置 → MCP 服务 中重启该服务器".into(),
    );
    rt.handle = None; // 句柄 Drop:进程已死,kill 幂等
    tracing::warn!(server = %rt.raw_name, "MCP 服务器进程退出,其工具已从注册表注销");
}

/// `list_changed` 重列(裁定 9):单飞 + 尾随——重列进行中再来通知 → 记 pending,收尾重跑一次。
///
/// 通知可能**紧跟首轮 tools/list 响应**到达(此时装配尚未把台账入库):先短轮询等待台账
/// (最多约 2s)再动作;装配失败/管理器销毁则静默放弃(该窗口内首轮列表已含最新状态,
/// 丢弃无害)。
fn spawn_relist(inner: Arc<Inner>, sanitized: String) {
    tokio::spawn(async move {
        let mut armed = false;
        for _ in 0..200 {
            {
                let mut g = inner.servers.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(rt) = g.values_mut().find(|r| r.sanitized == sanitized) {
                    if !matches!(rt.state, McpServerState::Running) {
                        return;
                    }
                    if rt.relist_running {
                        rt.relist_pending = true;
                        return;
                    }
                    rt.relist_running = true;
                    armed = true;
                }
            }
            if armed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        if !armed {
            return;
        }
        loop {
            relist_tools(&inner, &sanitized).await;
            let mut g = inner.servers.lock().unwrap_or_else(|e| e.into_inner());
            let Some(rt) = g.values_mut().find(|r| r.sanitized == sanitized) else {
                return;
            };
            if rt.relist_pending {
                rt.relist_pending = false;
                drop(g);
                continue;
            }
            rt.relist_running = false;
            return;
        }
    });
}

/// 重列单台工具并做 diff(新增注册 / 消失注销 / 同名刷新定义);重列失败保留现状(裁定 9)。
async fn relist_tools(inner: &Arc<Inner>, sanitized: &str) {
    // 1) 取 client 与注册表(顺序短锁,不同时持两把)
    let client = {
        let g = inner.servers.lock().unwrap_or_else(|e| e.into_inner());
        let Some(rt) = g.values().find(|r| r.sanitized == sanitized) else {
            return;
        };
        if !matches!(rt.state, McpServerState::Running) {
            return;
        }
        rt.handle.as_ref().map(|h| h.client.clone())
    };
    let Some(client) = client else { return };
    let Some(registry) = inner
        .registry
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    else {
        return;
    };
    // 2) 重列(网络往返,不持锁)
    let tools = match client.list_tools().await {
        Ok(t) => t,
        Err(e) => {
            let mut g = inner.servers.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(rt) = g.values_mut().find(|r| r.sanitized == sanitized) {
                rt.last_error = Some(format!("工具列表重列失败:{e}(保留现状)"));
            }
            tracing::warn!(server = sanitized, error = %e, "MCP tools/list_changed 重列失败,保留现状");
            return;
        }
    };
    // 3) 先注册(新增与同名刷新;同批重名先到者生效),再注销消失,最后更新台账
    let mut new_names: Vec<String> = Vec::new();
    let mut diff_errors: Vec<String> = Vec::new();
    for tool in &tools {
        let full_name = prefixed_tool_name(sanitized, &tool.name);
        if new_names.contains(&full_name) {
            diff_errors.push(format!(
                "工具 {} 的注册名 {full_name} 与其他工具冲突,已跳过",
                tool.name
            ));
            continue;
        }
        register_mcp_tool(&registry, sanitized, &client, tool);
        new_names.push(full_name);
    }
    let (added, removed) = {
        let mut g = inner.servers.lock().unwrap_or_else(|e| e.into_inner());
        let Some(rt) = g.values_mut().find(|r| r.sanitized == sanitized) else {
            return;
        };
        let old = std::mem::replace(&mut rt.tool_names, new_names.clone());
        let added = new_names.iter().filter(|n| !old.contains(n)).count();
        let gone: Vec<String> = old.into_iter().filter(|n| !new_names.contains(n)).collect();
        for name in &gone {
            registry.unregister(name);
        }
        if !diff_errors.is_empty() {
            rt.last_error = Some(diff_errors.join("; "));
        }
        (added, gone.len())
    };
    tracing::info!(
        server = sanitized,
        added,
        removed,
        "MCP 工具列表已按 list_changed 重列"
    );
}

/// 服务器名 sanitize 为 [a-z0-9_](小写;非法字符归并为单个 _):
/// 作为工具名前缀段,需满足 function calling 工具名约束且不与内建/插件冲突。
pub fn sanitize_server_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_underscore = false;
    for ch in name.trim().chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            last_underscore = false;
        } else if !last_underscore && !out.is_empty() {
            out.push('_');
            last_underscore = true;
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "server".to_string() // 全非法字符的兜底名(如纯中文名)
    } else {
        out
    }
}

/// MCP 侧工具名净化:function calling 允许 [a-zA-Z0-9_-],其余字符替换为 _。
fn sanitize_tool_part(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "tool".to_string()
    } else {
        out
    }
}

/// 完整注册名:mcp_{server}_{tool},总长钳 64(OpenAI function 名上限)。
fn prefixed_tool_name(sanitized_server: &str, tool: &str) -> String {
    let mut name = format!("mcp_{}_{}", sanitized_server, sanitize_tool_part(tool));
    if name.len() > 64 {
        name.truncate(64);
    }
    name
}


#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
