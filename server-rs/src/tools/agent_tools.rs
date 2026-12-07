// Agent 强化工具集(中层 L3 青层工具域):聚合入口 + 共享定义。
// 按功能域拆分到同目录子模块(见 tools/mod.rs):
//   agent_tools_shared  共享件:路径安全校验/文件区读写/RNG/role 工具
//   agent_tools_read    read      读取世界书/角色提示词/skill/文件/子任务结果(支持同步多次查询)
//   agent_tools_write   write/replace/create 写入/修改/创建气泡与文件区文件
//   agent_tools_agent   agentgo/agentend/sleep/todo 子智能体编排与计划表
//   agent_tools_search  search    联网搜索(DuckDuckGo 默认,端点可配置;SSRF 防护共用)
// 本文件仅保留:ToolDeps 依赖集合、register_agent_tools 聚合入口、测试。
// 外部路径兼容:crate::tools::agent_tools::{ToolDeps, register_agent_tools,
// character_file_root, resolve_public_http_url} 均经本文件/pub use 保持可用。
use crate::connectors::Connector;
use crate::services::agent_session_service::AgentSessionService;
use crate::services::agent_subtask_service::AgentSubtaskService;
use crate::services::character_service::CharacterService;
use crate::services::session_service::SessionService;
use crate::services::settings_service::RuntimeSettings;
use crate::services::skill_service::SkillService;
use crate::services::world_book_service::WorldBookService;
use crate::tools::registry::ToolRegistry;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::RwLock;

// 各功能域注册函数(register_agent_tools 聚合调用;测试经 use super::* 复用)
use super::agent_tools_agent::{
    register_agentend, register_agentgo, register_sleep, register_todo,
};
use super::agent_tools_read::register_read;
use super::agent_tools_search::register_search;
use super::agent_tools_shared::register_role;
use super::agent_tools_write::{register_create, register_replace, register_write};

// 保持原公共导出路径:crate::tools::agent_tools::character_file_root(shared 定义)
pub use super::agent_tools_shared::character_file_root;
// 批次 6.1:undo_service 恢复快照时复用同一路径安全与会话隔离规则(模块本身私有,经本文件重导出)
pub(crate) use super::agent_tools_shared::{resolve_character_file_rel, safe_rel_path};
// 保持原公共导出路径:crate::tools::agent_tools::resolve_public_http_url(search 定义)
// 被 api/resource.rs 以 `use crate::tools::agent_tools::resolve_public_http_url` 引用;
// 原可见性即为 pub(crate),故用 pub(crate) use re-export(crate 内可达)。
pub(crate) use super::agent_tools_search::resolve_public_http_url;

/// 工具依赖集合(注册时注入;启动时构造一次)
pub struct ToolDeps {
    pub sessions: Arc<SessionService>,
    pub characters: Arc<CharacterService>,
    pub world_books: Arc<WorldBookService>,
    pub agent_sessions: Arc<AgentSessionService>,
    pub subtasks: Arc<AgentSubtaskService>,
    pub skills: Arc<SkillService>,
    pub settings: Arc<Mutex<RuntimeSettings>>,
    pub connector: Arc<RwLock<Connector>>,
    pub data_dir: PathBuf,
    /// 图像通道(视觉能力包 D4):视觉工具的图像输出落盘与引用构造复用同一实例
    pub images: Arc<crate::services::image_service::ImageService>,
    pub image_gen: Arc<crate::services::image_gen::ImageGenService>,
    /// 跨会话记忆蒸馏(落地项 2):memory_write / memory_read 共用
    pub memory: Arc<crate::services::memory_service::MemoryService>,
    /// 聊天引擎(批次 4.3b 子 agent 工具化:run_subtask 经 run_tool_loop 跑白名单
    /// 工具循环)。构造时序:ToolDeps 先于 AgentEngine 创建(工具注册在引擎之前),
    /// 故用 OnceLock + Weak 由 app_state 在引擎构造后注入,防循环引用;
    /// 未注入(单测等)时子任务回退纯生成路径。
    pub engine: std::sync::OnceLock<std::sync::Weak<crate::agents::engine::AgentEngine>>,
    /// SQLite 句柄:bash 工具的审计落库(exec_audit)用。与 AppState 同源同一 Arc。
    pub db: Arc<crate::models::db::Db>,
    /// 任务服务(批次 4.3b:task: 前缀虚拟 session 的子 agent 进度经任务事件桥
    /// 发 agent_status,并落 task_llm_calls/task_usage;Weak 防循环,缺省 = 非任务模式)
    pub tasks: std::sync::OnceLock<std::sync::Weak<crate::services::task_service::TaskService>>,
    /// 电脑操作急停开关(CU-1,2026-10-06):与 AppState 同源同一 `Arc`——
    /// 工具执行侧(当前 = screenshot)置位后返回 CONTROL_STOPPED;端点/按钮负责置位与恢复。
    pub cu_control: Arc<crate::services::computer_use::ComputerUseControl>,
}

impl ToolDeps {
    /// 运行期设置快照:lock 后立即 clone 返回,锁中毒时 into_inner 恢复取值。
    /// 快照语义:不留锁跨 await —— 工具处理器多为 async,散点 .lock() 易把
    /// 锁守卫带进 await 点;统一经本方法取独立副本(与 AppState/AgentEngine 同名同语义)。
    pub fn settings_snapshot(&self) -> RuntimeSettings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 测试用空依赖(临时目录 + mock 连接器)。
    /// 返回 (守卫, 依赖):守卫不能存进 ToolDeps(其 data_dir 是 PathBuf),
    /// 由调用方持有并须活到 deps 之后(解构绑定按逆序析构,守卫在前即最后析构)
    /// 可见性 pub(crate):tools 下各工具域测试(含 agent_tools_fs)共用同一份空依赖。
    #[cfg(test)]
    pub(crate) fn dummy_for_test() -> (crate::utils::test_support::TempDataDir, Self) {
        let dir = crate::utils::test_support::TempDataDir::new("tool-test");
        let db = Arc::new(crate::models::db::Db::open(&dir.join("t.db"), &dir).unwrap());
        let sessions = Arc::new(SessionService::new(db.clone()));
        let images = Arc::new(crate::services::image_service::ImageService::new(dir.path().to_path_buf()));
        let image_gen = Arc::new(crate::services::image_gen::ImageGenService::new(dir.path().to_path_buf(), images.clone(), sessions.clone()));
        let deps = ToolDeps {
            sessions,
            characters: Arc::new(CharacterService::new(db.clone(), dir.path().to_path_buf())),
            world_books: Arc::new(WorldBookService::new(db.clone())),
            agent_sessions: Arc::new(AgentSessionService::new(db.clone())),
            subtasks: Arc::new(AgentSubtaskService::new(db.clone())),
            db: db.clone(),
            skills: Arc::new(SkillService::new(db.clone())),
            settings: Arc::new(Mutex::new(RuntimeSettings::from_config(&crate::config::AppConfig::from_env()))),
            connector: Arc::new(RwLock::new(Connector::Mock(crate::connectors::mock::MockConnector::new()))),
            data_dir: dir.path().to_path_buf(),
            images,
            image_gen,
            memory: Arc::new(crate::services::memory_service::MemoryService::new(db)),
            engine: std::sync::OnceLock::new(),
            tasks: std::sync::OnceLock::new(),
            cu_control: Arc::new(crate::services::computer_use::ComputerUseControl::new()),
        };
        (dir, deps)
    }
}

/// 注册全部强化工具
pub fn register_agent_tools(registry: &ToolRegistry, deps: Arc<ToolDeps>) {
    register_read(registry, deps.clone());
    register_role(registry, deps.clone());
    register_write(registry, deps.clone());
    register_replace(registry, deps.clone());
    register_create(registry, deps.clone());
    register_agentgo(registry, deps.clone());
    register_sleep(registry, deps.clone());
    register_agentend(registry, deps.clone());
    register_todo(registry, deps.clone());
    register_search(registry, deps.clone());
}

#[cfg(test)]
#[path = "agent_tools_tests.rs"]
mod tests;
