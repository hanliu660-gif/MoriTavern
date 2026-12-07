use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::models::ownership::{normalize_workspace_rel, WriteOwnership};
use crate::models::tool_policy::{self, TaskAuthorizationMode};

// ---------- 工具 ----------
#[derive(Debug, Clone, Serialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// 任务侧工具链路的预算载体(PRODCAP-2)。
///
/// 同时承载任务授权和父循环实际工具/连接快照，子 agent 继承且只收窄权限。
/// 聊天路径 `budget` 恒 `None`。
///
/// **墙钟预算刻意不在此结构内**:子 agent 运行在父循环一轮之内,父层轮末闸门即其上限;
/// 两处各记一次账必然漂移(任务模式提交 3 D3 的既定口径,PRODCAP-2 沿用)。
/// 任务级总预算的到点收尾走 `TaskRunContext.deadline`(见 `task_engine`),亦不在此。
#[derive(Debug, Clone)]
pub struct ToolBudget {
    pub verification: Option<Arc<tool_policy::VerificationSpec>>,
    pub execution: Option<Arc<tool_policy::ToolExecutionSettings>>,
    /// 任务冻结设置计算的文本与工具定义输入预算；0 = 不启用阶段压缩。
    /// 图像另留保守余量，不宣称等于提供商真实的多模态上下文窗口。
    pub input_token_budget: u32,
    /// 任务侧收紧后的语义熔断三值(`0` = 该位关闭,原样保持)
    pub semantic_guard: Option<(usize, usize, usize)>,
    /// 连续无新信息的只读调用上限(TQUAL-15;`None`/0 = 关闭)。达到上限先提醒一次,
    /// 再次达到则中止本步；新读取/验证事实或工作区实质变更重置计数。
    ///
    /// 只有任务侧装配填值;聊天路径 `budget` 恒 `None`。子 agent 继承父值,但工具循环
    /// 只在闸门名单含工作区写工具时启用本检测,子 agent 的只读白名单会自动关闭它。
    pub readonly_streak_limit: Option<usize>,
    /// 连续「无本主文件实质变更或新事实」的轮数上限(TQUAL-15;`None`/0 = 关闭)。
    ///
    /// 与只读守卫互补：临时文件实质变更可重置只读计数，却不一定推进交付物；
    /// 本守卫只在 scope 带声明文件（team 主 agent）时启用，按「声明文件实质变更
    /// 或新的读取/验证事实」重置，连续 N 轮无进展即带产出收尾。
    pub no_progress_limit: Option<usize>,
    /// 集成主分片读取软提醒阈值(SKY-8;`None`/0 = 关闭)。
    ///
    /// 累计**成功** `fs_read` 次数达到该值后注入一次「梳理接口与验收条件」提醒并透出
    /// 「分片读取提醒」事件。只提醒不熔断：依赖汇点主的只读/无进展守卫本就关闭，
    /// 步骤墙钟与团队份额仍是上限。仅 team::run_main 对集成主填值。
    pub shard_read_nudge_after: Option<usize>,
    /// 任务三档授权档位(2026-11-06;None = 旧任务/聊天)。
    ///
    /// 未绑定工作区的任务 `ToolContext.scope` 为 None，权限层仍需要拿到档位；
    /// 这里与 `ExecScope::task_authorization` 同源，裁决时先读 scope、再读 budget。
    pub task_authorization: Option<TaskAuthorizationMode>,
}

#[derive(Debug, Clone)]
pub struct ToolContext {
    pub session_id: String,
    pub character_id: String,
    /// 子智能体嵌套深度(主 Agent 为 0;子任务内再派发时 +1)。
    /// 深度守卫:子 agent 以 `agent_depth + 1` 运行,达 `subagent_max_depth` 后不再派发
    /// (见 `tools/agent_tools_agent.rs`)。
    pub agent_depth: u32,
    /// 工作区作用域(任务绑定了工作区时非空;聊天路径恒 None)。
    /// 子 agent 继承父 ctx 的 scope(同一个 Arc,读写记录共享)。
    pub scope: Option<Arc<ExecScope>>,
    /// 任务侧预算载体(PRODCAP-2;聊天路径恒 None)。
    /// 子 agent 派发路径经它透传语义熔断三值;子 agent 自身 ctx 原样继承(嵌套派发不断链)。
    pub budget: Option<ToolBudget>,
}

/// 运行期工作区作用域:任务绑定了工作区时由任务引擎构造,随 ToolContext 逐调用传递。
/// 同时承载「本 run 内读过哪些文件」的记录(fs_write/fs_edit 的先读后写校验用)。
///
/// 不变量:workspace 是**创建期已 canonicalize 的绝对路径**(冻结),运行期不再重新解析
/// 用户输入;`read` 记录以同口径解析后的绝对路径为键(见 `tools::workspace_guard`)。
pub struct ExecScope {
    /// 创建期已 canonicalize 的绝对路径(冻结)
    workspace: PathBuf,
    /// bash 的 cwd 是否强制落在工作区内
    jail: bool,
    /// 本 run 内读过的文件 → 读取时刻的 (mtime, 长度)。
    /// 用 mtime+长度而非内容哈希:单次 stat 即可判定「读后被外部改动」,
    /// 误判面(同长度同 mtime 的内容替换)在实践中不需要花费整文件读取来封堵。
    reads: Mutex<HashMap<PathBuf, (SystemTime, u64)>>,
    /// 本 scope 的写入者身份(TMR-4;None = 不启用文件所有权)。
    /// 只有 team 主 agent 的派生 scope 会填;聊天/审计/solo/multi 恒 None。
    owner: Option<String>,
    /// 本 owner 在规划器里声明的负责文件(错误文案用;已归一化)。
    declared_files: Vec<String>,
    /// 同一次 team 运行内共享的「声明 + 认领」表(TMR-4)。
    ownership: Option<Arc<WriteOwnership>>,
    /// 本任务的三档授权档位(2026-11-06;None = 旧任务/聊天,保持改动前行为)。
    ///
    /// 随 `ExecScope` 下传到每个工具调用,权限裁决据此走 Step/Workspace/Auto 分支。
    /// 放进 scope 而不是 `ToolContext`:聊天路径没有 scope,天然不受任务档位影响;
    /// 团队/自定义派生 scope 时 `with_write_ownership` 会原样复制。
    task_authorization: Option<TaskAuthorizationMode>,
}

impl ExecScope {
    pub fn new(workspace: PathBuf, jail: bool) -> Self {
        ExecScope {
            workspace,
            jail,
            reads: Mutex::new(HashMap::new()),
            owner: None,
            declared_files: Vec::new(),
            ownership: None,
            task_authorization: None,
        }
    }

    /// 设置任务三档授权档位(构造期一次性使用;不改 workspace/jail)。
    pub fn with_task_authorization(mut self, mode: Option<TaskAuthorizationMode>) -> Self {
        self.task_authorization = mode;
        self
    }

    /// 本任务的三档授权档位(None = 旧任务/聊天)。
    pub fn task_authorization(&self) -> Option<TaskAuthorizationMode> {
        self.task_authorization
    }

    /// 派生一个「带写入者身份」的 scope(TMR-4)。
    ///
    /// 复用 workspace/jail 与同一张 `WriteOwnership`(跨主共享);读记录**独立**
    /// ——每个主 agent 有自己的先读后写台账,不会因为另一个主读过而允许盲写。
    pub fn with_write_ownership(
        &self,
        ownership: Arc<WriteOwnership>,
        owner: String,
        declared_files: Vec<String>,
    ) -> Arc<Self> {
        Arc::new(ExecScope {
            workspace: self.workspace.clone(),
            jail: self.jail,
            reads: Mutex::new(HashMap::new()),
            owner: Some(owner),
            declared_files,
            ownership: Some(ownership),
            task_authorization: self.task_authorization,
        })
    }

    /// 本 scope 声明的负责文件（已归一化；空 = 未启用所有权）。
    /// 供工具循环的「声明文件无进展」守卫读取，不暴露可变访问。
    pub fn declared_files(&self) -> &[String] {
        &self.declared_files
    }

    /// 是否启用了写入所有权（team 主 agent 的派生 scope）。
    ///
    /// bash 用它在**执行前**决定要不要解析命令写目标：聊天/solo/审计路径恒 false，
    /// 零额外开销；启用时 `reserve_write` 才可能拒绝。
    pub fn has_write_ownership(&self) -> bool {
        self.ownership.is_some() && self.owner.is_some()
    }

    /// 写入前「检查 + 认领」(TMR-4)。未启用所有权时恒 Ok(聊天/单主模式零行为变化)。
    ///
    /// 路径必须是 `safe_workspace_path` 解析后的工作区内绝对路径;本方法只把它压成
    /// 相对键,不重复做越界防护(闸门在 tools 层)。
    pub fn reserve_write(&self, path: &Path) -> Result<(), String> {
        let (Some(ownership), Some(owner)) = (&self.ownership, &self.owner) else {
            return Ok(());
        };
        let Some(key) = self.relative_key(path) else {
            // 解析出来的路径不在工作区内(理论上闸门已拦):不启用所有权判定,
            // 让原有越界错误路径继续负责报错,避免把安全错误伪装成所有权冲突。
            return Ok(());
        };
        ownership.reserve(owner, &key).map_err(|conflict_owner| {
            let listed = if self.declared_files.is_empty() {
                "(规划器未声明你的负责文件)".to_string()
            } else {
                let head: Vec<&str> = self
                    .declared_files
                    .iter()
                    .take(10)
                    .map(|s| s.as_str())
                    .collect();
                let more = if self.declared_files.len() > head.len() {
                    format!(" 等 {} 个", self.declared_files.len())
                } else {
                    String::new()
                };
                format!("{}{}", head.join("、"), more)
            };
            format!(
                "文件所有权冲突:{key} 属于「{conflict_owner}」;你是「{owner}」。\
                 你负责的文件:{listed}。请只修改你负责的文件;\
                 若必须改动其他文件,请在结果正文说明原因,不要直接覆盖。"
            )
        })
    }

    /// 工作区内绝对路径 → 规范化相对键(与声明侧同一函数,单一出处)。
    fn relative_key(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.workspace).ok()?;
        let raw = rel.to_string_lossy().replace('\\', "/");
        normalize_workspace_rel(&raw)
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    /// bash 的 cwd 是否强制落在工作区内(false = 维持改造前语义)
    pub fn jail(&self) -> bool {
        self.jail
    }

    /// 记录「刚读过 path」;`stamp` 由 [`ExecScope::stamp_of`] 取得。
    /// 锁中毒按 into_inner 恢复(项目锁纪律:读记录不是不变量,失败方向不影响安全判定)。
    pub fn note_read(&self, path: &Path, stamp: (SystemTime, u64)) {
        self.reads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), stamp);
    }

    /// 单次 stat 取 (mtime, 长度);文件不存在/无权限时返回 Err。
    pub fn stamp_of(path: &Path) -> std::io::Result<(SystemTime, u64)> {
        let meta = std::fs::metadata(path)?;
        let mtime = meta.modified()?;
        Ok((mtime, meta.len()))
    }

    /// 先读后写校验(防盲写)。三种结果的文案即给模型的下一步动作。
    pub fn check_read_before_write(&self, path: &Path) -> Result<(), String> {
        let recorded = self
            .reads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .copied();
        let Some(recorded) = recorded else {
            return Err("尚未读取该文件,请先用 fs_read 读取后再改(防盲写)".into());
        };
        let now = Self::stamp_of(path)
            .map_err(|e| format!("无法确认文件当前状态(读取后被删除或不可访问?): {e}"))?;
        if now != recorded {
            return Err("文件在读取后被外部修改,请重新 fs_read 后再改".into());
        }
        Ok(())
    }
}

impl std::fmt::Debug for ExecScope {
    /// 只暴露「绑定了哪个工作区 + 是否 jail」,不打印读记录(体积大且与调试无关)
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExecScope")
            .field("workspace", &self.workspace)
            .field("jail", &self.jail)
            .finish()
    }
}

/// 工具执行器签名（**L1 契约**：工具注册表与各 L3 加载器共用）。
///
/// 2026-09-14 从 `tools/registry.rs` 下沉至此。理由：`plugins/`（L3 插件加载器）与
/// `mcp/`（L3 客户端）都需要**构造**执行器来注册工具，若该类型留在 L2 的 `tools/`，
/// 两者都会构成 `L3→L2` 越代依赖。类型别名是纯契约、无实现，与
/// `ToolDefinition` / `ToolContext` 同处 L1 最合适。
pub type ToolExecutor = std::sync::Arc<
    dyn Fn(Value, ToolContext) -> futures::future::BoxFuture<'static, Result<String, String>>
        + Send
        + Sync,
>;

/// 已装载的脚本执行体（**L1 契约**）。
///
/// 2026-09-14 从 `scripts/loader.rs`（L3）下沉至此。理由：`services::script_authorization_service`
/// （L2）需要用它计算脚本内容哈希（授权门），若类型留在 L3，就构成 `L2→L3` 越代依赖
/// （规则 J 实测检出）。它是纯数据形状、无行为，与 `ToolDefinition` 同类。
///
/// 字段语义与 `scripts::loader::collect_enabled_scripts` 的产出保持一致。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedScript {
    pub id: String,
    pub name: String,
    pub content: String,
    /// script 作用域变量（data）
    pub data: Value,
}

/// 工具注册能力的最小接口（**L1 契约**，宿主注入用）。
///
/// 2026-09-14 新增。理由：L3 的 `mcp/` 需要把发现的远端工具登记进工具表，
/// 但**不能**直接依赖 `tools::registry::ToolRegistry`（L2 设施，会构成 `L3→L2`）。
/// 故定义此窄接口，由 L2 的注册表实现、由组合根把 `&dyn ToolRegistrar` 注入给 L3。
///
/// **这是「青层能力经显式接缝注入」的标准形态**，与 `task_core::TaskBackend`
/// 断开 `task_engine→task_service` 是同一手法（见 `docs/契约-架构与数据.md` §3）。
pub trait ToolRegistrar: Send + Sync {
    /// 注册一个**外部来源**工具（插件 / MCP）。实现方须据此把参数视为不可信。
    fn register_external(
        &self,
        definition: ToolDefinition,
        execute: ToolExecutor,
        timeout: Option<std::time::Duration>,
        origin: crate::models::tool_policy::ToolOrigin,
    );

    /// 注销工具（插件删除 / MCP 服务器退出时用）；不存在时静默忽略。
    fn unregister(&self, name: &str);
}

/// 让 `Arc<T>` 可直接当 `&dyn ToolRegistrar` 使用（组合根通常持有 `Arc<ToolRegistry>`）。
///
/// 没有它，`self.mcp.start(servers, &self.tool_registry)` 会因
/// `Arc<ToolRegistry>` 未实现该 trait 而无法编译——宿主不得不先 deref 或改持裸引用，
/// 反而增加装配摩擦。转发实现保持行为零变化。
impl<T: ToolRegistrar + ?Sized> ToolRegistrar for std::sync::Arc<T> {
    fn register_external(
        &self,
        definition: ToolDefinition,
        execute: ToolExecutor,
        timeout: Option<std::time::Duration>,
        origin: crate::models::tool_policy::ToolOrigin,
    ) {
        (**self).register_external(definition, execute, timeout, origin);
    }

    fn unregister(&self, name: &str) {
        (**self).unregister(name);
    }
}

// ---------- Skill 库 ----------
/// 提示词技能(skill):read 工具按名/关键词读取,可注入上下文。
/// 渐进披露(落地项 3):system 仅注入 name+description 紧凑清单,
/// 正文按需经 read(type=skill) 读取;allowed_tools/run_as_subagent/model
/// 为调度增强预留元数据(旧库缺列由迁移补默认)。
#[derive(Debug, Clone, Serialize)]
pub struct SkillRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub content: String,
    pub enabled: bool,
    pub created_at: String,
    /// 工具白名单(JSON 数组字符串;空数组 = 不限制)
    pub allowed_tools: String,
    /// 是否可作为子智能体技能派发(0/1;默认 false)
    pub run_as_subagent: bool,
    /// 可选模型名覆盖(空 = 用当前模型)
    pub model: String,
    /// 虚拟文件夹路径(IMPHUB「附件管理」;空串 = 未分组)。
    /// 仅元数据,不做真实目录;库内统一存「A/B」形式(规整见 `utils::folder_path`)
    pub folder: String,
}

// ---------- 子智能体任务(agentgo / agentend) ----------
#[derive(Debug, Clone, Serialize)]
pub struct AgentSubtaskRecord {
    pub id: String,
    pub session_id: String,
    pub character_id: String,
    pub name: String,
    pub instruction: String,
    /// pending | running | done | error | ended
    pub status: String,
    pub result: String,
    pub error: String,
    pub created_at: String,
    pub updated_at: String,
    /// 首次进入终态(done/error/ended)的时刻;pending/running 期间为空串。
    /// 有了它,调用方不必再靠 `status` 反推「何时完成」,也不必用 `ended` 兼表中断与完成
    /// (见 docs/功能-变更史.md)。
    pub finished_at: String,
}
