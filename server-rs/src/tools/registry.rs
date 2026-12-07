// 工具注册表(与 Node 版 tools/registry.ts 对齐)
// 执行器为 async(sleep/agentgo/search 等工具需要异步能力),签名:
//   Fn(Value, ToolContext) -> BoxFuture<Result<String, String>>
use crate::models::types::{ToolContext, ToolDefinition};
use crate::tools::action_class::ToolOrigin;
use crate::tools::permissions::{PermissionDecision, ToolPermissionManager};
pub use crate::tools::tool_meta::render_kind_for;
use crate::tools::tool_meta::tool_when;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 工具执行超时(防止 sleep/插件/网络工具无限阻塞;超时按失败回填模型)
const DEFAULT_TOOL_TIMEOUT: Duration = Duration::from_secs(30);
/// 工具结果最大字节数(超出截断,避免超长输出撑爆上下文与前端渲染)
const MAX_TOOL_OUTPUT_BYTES: usize = 64 * 1024;

/// 工具执行器类型别名**已下沉到 L1**（`crate::models::types::ToolExecutor`，2026-09-14）。
///
/// 理由：`plugins/`（L3）与 `mcp/`（L3）都需要**构造**执行器，若类型留在本模块（L2），
/// 两者都会构成 `L3→L2` 越代依赖。此处仅重导出，服务 `tools/` 内部既有 `use`。
pub use crate::models::types::ToolExecutor;

#[derive(Clone)]
pub struct RegisteredTool {
    pub definition: ToolDefinition,
    pub execute: ToolExecutor,
    /// 该工具的执行超时;None = 跟随注册表 tool_timeout(默认 30s,测试可缩短)。
    /// MCP 等慢外部工具经 register_with_timeout 显式放宽(批次 6.2)。
    pub timeout: Option<Duration>,
    /// 工具来源(内置/插件/MCP):三档授权模式据此判定路径区域可信度
    /// (内置文件工具受角色文件区沙箱约束,外部工具的参数对引擎不透明)。
    pub origin: ToolOrigin,
}

/// 工具执行的完整结果(批 D-1):`output` 为工具业务输出(逐字节原形状,不变);
/// `snapshot_id` 为本次执行**成功落库的回退快照 id**(仅写工具且快照开关开时 Some)
/// ——引擎把它并进工具结果事件与 `tool_calls` 绑定列,前端据此精确匹配「回退到此处」,
/// 不再凭工具名与锚点启发式猜测。
#[derive(Debug, Clone)]
pub struct ToolExecOutcome {
    pub output: String,
    pub snapshot_id: Option<String>,
}

/// 工具注册表(与 Node 版 tools/registry.ts 对齐)
pub struct ToolRegistry {
    tools: Mutex<HashMap<String, RegisteredTool>>,
    permissions: ToolPermissionManager,
    /// 工具执行超时(测试可缩短,生产默认 30s)
    tool_timeout: Duration,
    /// 回退快照服务(批次 6.1「undo」):由 app_state 在工具注册后经 set_undo 注入
    /// (OnceLock:UndoService 依赖的 Db/SessionService 早于注册表存在,但装配顺序
    /// 上注册表先构造,故后注;与 ToolDeps.engine/tasks 的 OnceLock 后注同范式)。
    /// 未注入(单元测试 ToolRegistry::new())时写工具不产快照,行为与旧版一致。
    undo: std::sync::OnceLock<Arc<crate::services::undo_service::UndoService>>,
    /// 工具定义快照缓存(2026-09-14 性能):`list_definitions` 此前每次调用都在锁内
    /// 全量 clone 每个工具定义再排序。该函数在请求热路径上(agent 模式每请求一次、
    /// custom 模式每 step 一次、任务策略每次 compile 一次),工具多时是无谓的重复开销。
    /// 改为「按需构建 + 写路径失效」:注册/注销时置 None,下次读取重建一次。
    /// 失效点只有 register_external 与 unregister 两处,覆盖插件加载与 MCP 动态注册。
    definitions_cache: Mutex<Option<Arc<Vec<ToolDefinition>>>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::with_permissions(ToolPermissionManager::in_memory())
    }

    pub fn with_permissions(permissions: ToolPermissionManager) -> Self {
        ToolRegistry {
            tools: Mutex::new(HashMap::new()),
            permissions,
            tool_timeout: DEFAULT_TOOL_TIMEOUT,
            undo: std::sync::OnceLock::new(),
            definitions_cache: Mutex::new(None),
        }
    }

    /// 自定义工具执行超时(测试用;生产保持默认)
    #[cfg(test)]
    fn with_tool_timeout(mut self, timeout: Duration) -> Self {
        self.tool_timeout = timeout;
        self
    }

    pub fn permissions(&self) -> &ToolPermissionManager {
        &self.permissions
    }

    /// 注入回退快照服务(批次 6.1;app_state 装配时调用一次,重复 set 忽略)
    pub fn set_undo(&self, undo: Arc<crate::services::undo_service::UndoService>) {
        let _ = self.undo.set(undo);
    }

    pub fn register(&self, definition: ToolDefinition, execute: ToolExecutor) {
        self.register_with_timeout(definition, execute, None);
    }

    /// 带自定义执行超时的注册(批次 6.2 MCP 外部工具用,如 120s);
    /// timeout=None 与 register 完全一致(跟随注册表 tool_timeout,生产 30s),
    /// 既有调用方行为零变化。
    pub fn register_with_timeout(
        &self,
        definition: ToolDefinition,
        execute: ToolExecutor,
        timeout: Option<Duration>,
    ) {
        self.register_external(definition, execute, timeout, ToolOrigin::Builtin);
    }

    /// 带来源标记的注册:插件与 MCP 工具须经此登记 origin,
    /// 否则三档授权模式会把外部工具误当作受沙箱约束的内置工具。
    pub fn register_external(
        &self,
        definition: ToolDefinition,
        execute: ToolExecutor,
        timeout: Option<Duration>,
        origin: ToolOrigin,
    ) {
        let mut g = self.tools.lock().unwrap_or_else(|e| e.into_inner());
        g.insert(
            definition.name.clone(),
            RegisteredTool {
                definition,
                execute,
                timeout,
                origin,
            },
        );
        drop(g);
        self.invalidate_definitions_cache();
    }

    /// 失效工具定义快照(2026-09-14)。**所有写路径必须调用**——漏调会导致
    /// 新注册的工具(插件/MCP)不下发给模型。当前写路径只有 register_external 与 unregister。
    fn invalidate_definitions_cache(&self) {
        *self
            .definitions_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// 工具来源;未注册返回 None。裁决时用于区分沙箱内外的路径可信度。
    pub fn origin_of(&self, name: &str) -> Option<ToolOrigin> {
        self.tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .map(|t| t.origin)
    }

    /// 是否内置工具(受角色文件区沙箱约束)
    pub fn is_builtin(&self, name: &str) -> bool {
        self.origin_of(name) == Some(ToolOrigin::Builtin)
    }

    /// 按来源列出全部工具名(排序,确定性)。
    /// 供插件 `sync_plugins` 做「注册表 ↔ 新集合」差集(R2 增删同步)与 MCP 注销台账核对;
    /// 只读,不触碰定义快照缓存。
    pub fn names_by_origin(&self, origin: ToolOrigin) -> Vec<String> {
        let mut names: Vec<String> = self
            .tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|t| t.origin == origin)
            .map(|t| t.definition.name.clone())
            .collect();
        names.sort();
        names
    }
}

/// 实现 L1 的 [`crate::models::types::ToolRegistrar`] 窄接口：让 L3（`mcp/`）能经
/// `&dyn ToolRegistrar` 注册工具，而**不必** `use crate::tools::...`（否则构成 L3→L2
/// 越代依赖）。方法体直接委托到本结构体的同名固有方法，行为零变化。
impl crate::models::types::ToolRegistrar for ToolRegistry {
    fn register_external(
        &self,
        definition: ToolDefinition,
        execute: ToolExecutor,
        timeout: Option<Duration>,
        origin: ToolOrigin,
    ) {
        ToolRegistry::register_external(self, definition, execute, timeout, origin);
    }

    fn unregister(&self, name: &str) {
        ToolRegistry::unregister(self, name);
    }
}

impl ToolRegistry {
    pub fn unregister(&self, name: &str) {
        self.tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(name);
        self.invalidate_definitions_cache();
    }

    pub fn get(&self, name: &str) -> Option<RegisteredTool> {
        self.tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
    }

    pub fn list_definitions(&self) -> Vec<ToolDefinition> {
        self.definitions_snapshot().as_ref().clone()
    }

    /// 工具定义的共享快照(2026-09-14 性能)。
    /// 首次调用构建一次(锁内取全部定义 → 排序),之后返回同一 `Arc` 直到注册表变化。
    /// 热路径若只需遍历/过滤,用本方法避免 `list_definitions` 的整体 clone。
    pub fn definitions_snapshot(&self) -> Arc<Vec<ToolDefinition>> {
        if let Some(hit) = self
            .definitions_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
        {
            return hit;
        }
        let mut definitions: Vec<_> = self
            .tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|t| t.definition.clone())
            .collect();
        definitions.sort_by(|a, b| a.name.cmp(&b.name));
        let snapshot = Arc::new(definitions);
        *self
            .definitions_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(snapshot.clone());
        snapshot
    }

    /// 生成给模型看的工具使用指南(自然语言清单:名称 + 一句话功能 + 何时调用)。
    /// 与 list_definitions() 同源(始终与实际注册工具同步),供 agent 系统提示词动态注入;
    /// 调用时机对内置工具用静态映射,未知名(脚本插件工具)回退其 description。
    pub fn tool_guidance(&self) -> String {
        self.tool_guidance_for(&self.list_definitions())
    }

    /// 为本次请求实际下发的工具定义生成指南。Custom 步骤必须使用此接口,
    /// 避免提示词列出步骤不可见的注册工具。
    pub fn tool_guidance_for(&self, defs: &[ToolDefinition]) -> String {
        if defs.is_empty() {
            return String::new();
        }
        let mut defs = defs.to_vec();
        defs.sort_by(|a, b| a.name.cmp(&b.name));
        let mut out =
            String::from("你可以通过 function calling 调用以下工具,需要时再调用,不必每轮都调:");
        for d in &defs {
            let when = tool_when(&d.name);
            if when.is_empty() {
                // 未知工具(脚本插件):无内置「何时调用」映射,仅列名称与功能描述
                out.push_str(&format!("\n- {}:{}", d.name, d.description.trim()));
            } else {
                out.push_str(&format!(
                    "\n- {}:{}。{}",
                    d.name,
                    d.description.trim(),
                    when
                ));
            }
        }
        out
    }

    /// 最终执行边界:查工具 → 权限裁决 → JSON.parse 参数 → 调用(async,带超时)。
    /// 所有调用方都必须经过这里，避免 executor 或插件路径绕过授权。
    pub async fn execute(
        &self,
        name: &str,
        args_json: &str,
        ctx: ToolContext,
    ) -> Result<String, String> {
        let tool = self
            .get(name)
            .ok_or_else(|| format!("未注册的工具:{name}。请先用 todo 工具查看可用能力,或改用已注册的工具名(区分大小写)"))?;
        let decision = self.permissions.decide(name, &ctx);
        if !decision.allowed {
            return Err(format!(
                "工具 \"{name}\" 未执行:{}。下一步:在授权弹窗中允许,或改用无需授权的只读工具(如 read/todo)",
                decision.reason
            ));
        }
        // 无调用身份的路径(反射/侦察等):快照不绑定工具调用,行为与旧版一致
        self.run_tool(tool, args_json, ctx, None)
            .await
            .map(|o| o.output)
    }

    /// 已裁决执行:跳过权限裁决,直接按给定 decision 语义执行(仍查工具存在性)。
    /// 供 Custom 白名单等已显式放行的路径使用——避免「外层放行、execute 二次裁决拒绝」
    /// 的双层裁决冲突;权限模型依旧唯一(ToolPermissionManager),此处只是信任上游裁决。
    pub async fn execute_with_decision(
        &self,
        name: &str,
        args_json: &str,
        ctx: ToolContext,
        decision: &PermissionDecision,
    ) -> Result<String, String> {
        self.execute_with_decision_meta(name, args_json, ctx, decision, None)
            .await
            .map(|o| o.output)
    }

    /// 已裁决执行(携带执行元数据,批 D-1):与 `execute_with_decision` 同一实现体,
    /// 额外返回本次执行**成功落库的回退快照 id**;`identity` 为调用身份(run_id/call_id,
    /// 由引擎执行侧提供,随快照落库供前端精确绑定「回退到此处」)。
    /// 仅引擎主执行路径(executor.rs)需要元数据,其余调用方走上面的薄封装。
    pub async fn execute_with_decision_meta(
        &self,
        name: &str,
        args_json: &str,
        ctx: ToolContext,
        decision: &PermissionDecision,
        identity: Option<crate::services::undo_service::ToolCallIdentity>,
    ) -> Result<ToolExecOutcome, String> {
        if !decision.allowed {
            return Err(format!(
                "工具 \"{name}\" 未执行:{}。下一步:检查步骤白名单配置,或改用白名单内的工具",
                decision.reason
            ));
        }
        let tool = self
            .get(name)
            .ok_or_else(|| format!("未注册的工具:{name}。请先用 todo 工具查看可用能力,或改用已注册的工具名(区分大小写)"))?;
        self.run_tool(tool, args_json, ctx, identity).await
    }

    /// 参数解析 + 带超时执行 + 结果截断
    async fn run_tool(
        &self,
        tool: RegisteredTool,
        args_json: &str,
        ctx: ToolContext,
        identity: Option<crate::services::undo_service::ToolCallIdentity>,
    ) -> Result<ToolExecOutcome, String> {
        let name = tool.definition.name.clone();
        // 补回 serde 原错(含行列位置):模型给出的坏 JSON 常是截断/多余逗号,
        // 位置信息是判断「预算不足」还是「语法错误」的关键
        let args: Value = serde_json::from_str(args_json).map_err(|e| {
            format!("工具 \"{name}\" 参数解析失败({e}):{args_json}。下一步:改为合法 JSON 对象,键名与类型对照工具定义的 parameters")
        })?;
        // 批次 6.1 回退快照(两段式):写工具执行前取快照暂存,成功 commit,失败 discard。
        let stager = match self.undo.get() {
            Some(undo) => {
                let undo = undo.clone();
                let snap_name = name.clone();
                let snap_args = args.clone();
                let snap_ctx = ctx.clone();
                let snap_identity = identity.clone();
                crate::models::data_activity::spawn_blocking(move || {
                    undo.snapshot_before(&snap_name, &snap_args, &snap_ctx, snap_identity.as_ref())
                })
                .await
                .ok()
                .flatten()
            }
            None => None,
        };
        let fut = (tool.execute)(args, ctx);
        // 单工具自定义超时(MCP 等慢外部工具)优先,否则跟随注册表档(生产 30s)
        let timeout = tool.timeout.unwrap_or(self.tool_timeout);
        let output = match tokio::time::timeout(timeout, fut).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                if let Some(s) = stager {
                    s.discard();
                }
                return Err(e);
            }
            Err(_) => {
                if let Some(s) = stager {
                    s.discard();
                }
                return Err(format!(
                    "工具 \"{name}\" 执行超时({}s)。下一步:缩小参数范围(如减少读取量)后重试,或改用 agentgo 后台执行",
                    timeout.as_secs()
                ));
            }
        };
        let snapshot_id = match stager {
            Some(s) => s.commit(&output),
            None => None,
        };
        // 剥离仅供 UndoService 消费的内部 _undo 元数据,避免旧正文泄露进 LLM/SSE
        let output = if name == "worldbook_update" {
            serde_json::from_str::<Value>(&output)
                .ok()
                .and_then(|mut v| {
                    v.as_object_mut()?.remove("_undo");
                    Some(v.to_string())
                })
                .unwrap_or(output)
        } else {
            output
        };
        if output.len() > MAX_TOOL_OUTPUT_BYTES {
            // 保头 + 保尾截断(64KB 上限,兼容 CJK 多字节边界)
            let tail_bytes = MAX_TOOL_OUTPUT_BYTES / 4;
            let head_bytes = MAX_TOOL_OUTPUT_BYTES - tail_bytes;
            let mut head_cut = head_bytes;
            while head_cut > 0 && !output.is_char_boundary(head_cut) {
                head_cut -= 1;
            }
            // 尾部要从**下一个**合法边界起(向前推进),否则会切坏多字节
            let mut tail_cut = output.len() - tail_bytes;
            while tail_cut < output.len() && !output.is_char_boundary(tail_cut) {
                tail_cut += 1;
            }
            let tail_kept = output.len() - tail_cut;
            let mut truncated = String::with_capacity(MAX_TOOL_OUTPUT_BYTES + 128);
            truncated.push_str(&output[..head_cut]);
            truncated.push_str(&format!(
                "\n...\n[输出已截断:原始 {} 字节,保留前 {} + 后 {} 字节]\n",
                output.len(),
                head_cut,
                tail_kept
            ));
            truncated.push_str(&output[tail_cut..]);
            return Ok(ToolExecOutcome {
                output: truncated,
                snapshot_id,
            });
        }
        Ok(ToolExecOutcome {
            output,
            snapshot_id,
        })
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
