// 应用共享状态(axum State):汇聚 DB、服务、连接器、引擎、工具
use crate::agents::engine::{AgentEngine, EngineCore, EngineExt, EnginePrompt, EngineStorage};
use crate::config::AppConfig;
use crate::models::db::Db;
use crate::services::agent_session_service::AgentSessionService;
use crate::services::audio_service::AudioService;
use crate::services::character_service::CharacterService;
use crate::services::kaleido_state_service::KaleidoStateService;
use crate::services::memory_service::MemoryService;
use crate::services::preset_library_service::PresetLibraryService;
use crate::services::prompt_inject_service::PromptInjectService;
use crate::services::quick_reply_service::QuickReplyService;
use crate::services::regex_service::RegexScriptService;
use crate::services::script_authorization_service::ScriptAuthorizationService;
use crate::services::session_service::SessionService;
use crate::services::settings_service::{ConnectorPool, RuntimeSettings};
use crate::services::token_service::TokenService;
use crate::services::undo_service::UndoService;
use crate::services::user_persona_service::UserPersonaService;
use crate::services::user_script_service::UserScriptService;
use crate::services::world_book_service::WorldBookService;
use crate::tools::agent_tools::ToolDeps;
use crate::tools::registry::ToolRegistry;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{watch, Mutex as AsyncMutex, RwLock};

/// 核心服务组(M4.3 归组):数据层 + 业务服务 + 引擎/工具。
/// 这些是请求处理的主干依赖,由 `AppState` 经 `Deref` 直接透出——
/// `state.db` / `state.sessions` / `state.engine` 等既有访问路径**零改动**,
/// 但结构上已与下面的「运行关注点」分组分离,职责边界可见。
pub struct CoreServices {
    pub config: AppConfig,
    pub engine: Arc<AgentEngine>,
    pub characters: Arc<CharacterService>,
    /// 契约注册表(引擎与多步工具共享同一实例;P7 起 HTTP 出口共用)
    pub contract_registry: Arc<crate::contracts::ContractRegistry>,
    /// 契约运行态(P5):KaleidoState 会话级事实源 + 领域 changelog
    pub kaleido_state: Arc<KaleidoStateService>,
    pub sessions: Arc<SessionService>,
    pub agent_sessions: Arc<AgentSessionService>,
    pub world_books: Arc<WorldBookService>,
    pub tool_registry: Arc<ToolRegistry>,
    pub token_service: Arc<Mutex<TokenService>>,
    /// SQLite 句柄(Token 累计统计)
    pub db: Arc<Db>,
    /// 当前生效模型(与 engine 内保持一致)
    pub model: Arc<Mutex<String>>,
    /// 运行期设置(API 连接 + 生成参数),前端可编辑并持久化到 data/settings.json
    pub settings: Arc<Mutex<RuntimeSettings>>,
    /// 提示词注入配置(简单模式 + 楼层系统 + ST 原生预设),持久化到 data/prompt_floors.json
    pub prompt_inject: Arc<Mutex<PromptInjectService>>,
    /// 多预设库 + 会话级作者注(data/presets/ + data/author_notes.json)
    pub preset_library: Arc<Mutex<PresetLibraryService>>,
    /// 用户设定(角色扮演专属):DATA_DIR/user_persona.json;任务模式不消费
    pub user_persona: Arc<Mutex<UserPersonaService>>,
    /// 全局正则库(IMPHUB ⑥,2026-10-09):跨角色的**显示层**正则,
    /// 持久化到 data/regex_scripts.json;前端与卡级正则合并后应用(全局在前、卡级在后)
    pub regex: Arc<Mutex<RegexScriptService>>,
    /// 音频播放器状态(bgm/ambient 双通道),持久化到 data/audio.json
    pub audio: Arc<Mutex<AudioService>>,
    /// 快速回复(Quick Replies):getqr 的渲染数据源,SQLite 持久化
    pub quick_replies: Arc<QuickReplyService>,
    /// 用户脚本(ScriptTree,阶段三):global 存 SQLite,character 存角色卡 extensions.tavern_helper
    pub user_scripts: Arc<UserScriptService>,
    /// 角色卡脚本授权台账(2026-09-14):后端脚本执行门(fail-closed;known-limitations L12)
    pub script_authorizations: Arc<ScriptAuthorizationService>,
    /// 跨会话记忆蒸馏(落地项 2):按角色维度共享的长期记忆条目
    pub memory: Arc<MemoryService>,
    /// 回退快照(批次 6.1「undo」):写工具逆操作快照的暂存/列表/恢复
    pub undo: Arc<UndoService>,
    /// slash 命令注册表(阶段四 4a)
    pub slash: Arc<crate::slash::SlashRegistry>,
    /// 图像通道(DATA_DIR/images;视觉能力包 D2):聊天附件落盘、
    /// /api/images 路由与引擎历史图像解析共用同一实例
    pub images: Arc<crate::services::image_service::ImageService>,
    /// 全栈生图服务(A+B+C:5大后端/双轨提词/社区标签/DNA/分流/画廊/Inpaint)
    pub image_gen: Arc<crate::services::image_gen::ImageGenService>,
    /// 路由体检与保缓存轻量微扰配置(DATA_DIR/route_guard.json)
    pub route_guard: Arc<Mutex<crate::services::route_guard_service::RouteGuardService>>,
    /// 多端增量同步配置与局域网临时配对主机状态(DATA_DIR/sync.json)
    pub sync: Arc<Mutex<crate::services::sync_service::SyncService>>,
    /// 结构化记忆表格配置服务(Phase 3.1; DATA_DIR/memory_tables.json)
    pub memory_tables: Arc<Mutex<crate::services::memory_table_service::MemoryTableService>>,
    /// 多角色 TTS 语音朗读配置与音频缓存服务(Phase 3.2; DATA_DIR/tts.json)
    pub tts: Arc<Mutex<crate::services::tts_service::TtsService>>,
    /// 剧情分支树元数据服务(Phase 3.3; DATA_DIR/branch_meta.json)
    pub branch_meta: Arc<Mutex<crate::services::branch_meta_service::BranchMetaService>>,
    /// 角色档案游玩时长追踪服务(DATA_DIR/character_playtime.json)
    pub character_playtime:
        Arc<Mutex<crate::services::character_stats_service::CharacterPlaytimeService>>,
    /// 多角色群聊服务(Phase 4.1; DATA_DIR/group_chats.json)
    pub group_chat: Arc<Mutex<crate::services::group_chat_service::GroupChatService>>,
    /// 数据位置(盘符选择):状态查询、旧数据迁移与指针写入(2026-11 批次)
    pub data_location: Arc<crate::services::data_location_service::DataLocationService>,
}

/// 并发与限流脚手架(M4.3 归组):只服务于「串行化 / 取消 / 防滥用」,
/// 不承载业务语义。与 CoreServices 分组的价值在于:排查并发问题时看这一组即可。
pub struct ConcurrencyGuards {
    pub(crate) image_reviews: super::image_gen::review::Pending,
    /// 设置更新事务锁:串行化读取、校验、持久化和内存替换,避免部分更新互相覆盖。
    pub settings_update: Arc<AsyncMutex<()>>,
    /// chat/send 在进入异步引擎前的原子占位及取消标志,stop 可取消消息写入/启动前请求。
    pub pending_runs: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    /// bootstrap 令牌桶限频(每对端 IP 一窗口计数),防本地恶意网页/脚本高频枚举 token。
    pub bootstrap_limiter: Arc<Mutex<HashMap<String, (std::time::Instant, u32)>>>,
}

/// 应用共享状态(axum State):核心服务 + 并发脚手架。
/// 字段访问经 `Deref` 透出到两个分组,故 `state.db` / `state.settings_update` 等
/// 既有写法保持不变。
pub struct AppState {
    pub core: CoreServices,
    pub guards: ConcurrencyGuards,
}

impl std::ops::Deref for AppState {
    type Target = CoreServices;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl AppState {
    pub fn new(config: AppConfig) -> Result<Arc<AppState>, String> {
        let db = Arc::new(Db::open_for_library(
            &config.data_dir.join("kedai.db"),
            &config.data_dir,
            cfg!(target_os = "android") && config.data_root.is_some(),
        )?);

        let characters = Arc::new(CharacterService::new(db.clone(), config.data_dir.clone()));
        let kaleido_state = Arc::new(KaleidoStateService::new(db.clone()));
        let sessions = Arc::new(SessionService::new(db.clone()));
        let agent_sessions = Arc::new(AgentSessionService::new(db.clone()));
        // Android 防系统相册误扫：自动在数据根、头像目录与生图目录写入 .nomedia，
        // 防止角色头像与剧情配图出现在手机系统相册/图库里。
        #[cfg(target_os = "android")]
        {
            for dir in [
                config.data_root.as_deref(),
                Some(config.data_dir.join("avatars").as_path()),
                Some(config.images_dir.as_path()),
            ]
            .into_iter()
            .flatten()
            {
                let _ = std::fs::create_dir_all(dir);
                let marker = dir.join(".nomedia");
                if !marker.exists() {
                    let _ = std::fs::write(&marker, b"");
                }
            }
        }
        // 图像通道(根模式为 <root>/outputs/images;旧模式为 DATA_DIR/images):附件落盘 /
        // 历史解析 / 图像路由共用同一实例。目录由配置派生,服务本身仍按文件名白名单读。
        let images = Arc::new(crate::services::image_service::ImageService::new_in(
            config.images_dir.clone(),
        ));
        let image_gen = Arc::new(crate::services::image_gen::ImageGenService::new(
            config.data_dir.clone(),
            images.clone(),
            sessions.clone(),
        ));
        let memory_tables = Arc::new(Mutex::new(
            crate::services::memory_table_service::MemoryTableService::load(&config.data_dir),
        ));
        let tts = Arc::new(Mutex::new(crate::services::tts_service::TtsService::load(
            &config.data_dir,
        )));
        let branch_meta = Arc::new(Mutex::new(
            crate::services::branch_meta_service::BranchMetaService::load(&config.data_dir),
        ));
        let character_playtime = Arc::new(Mutex::new(
            crate::services::character_stats_service::CharacterPlaytimeService::load(
                &config.data_dir,
            ),
        ));
        let mut group_chat =
            crate::services::group_chat_service::GroupChatService::load(&config.data_dir);
        group_chat.recover_close(&db)?;
        let group_chat = Arc::new(Mutex::new(group_chat));
        // 数据位置服务:持有配置快照(数据目录/图像/任务草稿的当前来源),迁移在
        // spawn_blocking 里跑(见 api/data_location.rs);此处只需装配。
        let data_location = Arc::new(
            crate::services::data_location_service::DataLocationService::new(
                config.clone(),
                db.data_activity.clone(),
            ),
        );
        let world_books = Arc::new(WorldBookService::new(db.clone()));
        // 跨会话记忆蒸馏(落地项 2):记忆槽注入 / memory 工具写入 / 蒸馏 API 共用
        let memory = Arc::new(MemoryService::new(db.clone()));
        // 快速回复(getqr 渲染数据源)
        let quick_replies = Arc::new(QuickReplyService::new(db.clone()));
        // 用户脚本(ScriptTree,阶段三)
        let user_scripts = Arc::new(UserScriptService::new(db.clone()));
        let script_authorizations = Arc::new(ScriptAuthorizationService::new(db.clone()));
        // slash 命令注册表(阶段四 4a):注册内置命令;engine 与 API 共享同一实例
        let slash = crate::slash::SlashRegistry::new();

        // 注入默认「系统助手」角色(无提示词)
        characters.seed_default_character();

        // 运行期设置:优先 data/settings.json,否则回退环境配置。
        // 构造期尚无并发,先持有值再入 Mutex,避免「刚创建即加锁读出」的往返
        let loaded_settings = RuntimeSettings::load(&config.data_dir, &config);
        crate::services::connection_fallback_service::refresh_runtime_index(
            &config.data_dir,
            &loaded_settings.connections,
        );

        // 构建连接器:优先使用运行期设置(settings.json)中的 Base URL / Key / 模型,
        // 否则用户保存的 API 配置在重启后会丢失,界面模型显示回退为 .env 默认值。
        let (base_url, api_key, initial_model) = (
            loaded_settings.openai_base_url.clone(),
            loaded_settings.openai_api_key.clone(),
            loaded_settings.model.clone(),
        );
        // 目标连接器类型由**默认连接**解析(多套连接批次):与 PUT /api/settings 的重建共用
        // 同一个函数,保证「重启后的类型」与「保存后立即生效的类型」口径一致 ——
        // 显式 mock 用 mock、无可用连接用 mock、有凭据则 openai-compatible,
        // 否则用户「退出演示模式」后一旦重启又回到 mock,设置里填的 API 配置永远不生效。
        let connector_type = crate::services::settings_service::resolve_connector_target(
            loaded_settings.active_connection(),
            &config.connector,
        );
        // 接口方言随默认连接(与 PUT 重建同一来源);无可用连接时用默认档
        let api_style = loaded_settings
            .active_connection()
            .map(|p| p.api_style.clone())
            .unwrap_or_else(|| crate::connectors::openai_compatible::API_STYLE_CHAT.to_string());
        // 能力位随默认连接(视觉能力包 D1;与 PUT 重建同一来源),无可用连接时全关
        let connector_caps = loaded_settings
            .active_connection()
            .map(|p| p.connector_capabilities())
            .unwrap_or_default();
        let settings = Arc::new(Mutex::new(loaded_settings));
        // 记忆服务接入运行期设置(淘汰容量/字符预算阈值来源;OnceLock 幂等注入)
        memory.attach_settings(settings.clone());
        let connector = crate::connectors::build_connector(
            connector_type,
            &base_url,
            &api_key,
            &initial_model,
            &api_style,
            connector_caps,
        );
        let connector = Arc::new(RwLock::new(connector));

        let tool_registry = Arc::new(ToolRegistry::new());
        let deps = Arc::new(ToolDeps {
            #[cfg(test)]
            db: db.clone(),
            sessions: sessions.clone(),
            characters: characters.clone(),
            world_books: world_books.clone(),
            settings: settings.clone(),
            image_gen: image_gen.clone(),
            memory: memory.clone(),
        });
        crate::tools::register_builtin_tools(&tool_registry, deps);
        // 回退快照(批次 6.1「undo」):与 SessionService 共用同一 Arc<Db> 句柄
        // (ToolDeps 上没有 db 连接池,直接同源构造是最小侵入路径);注入注册表供
        // run_tool 两段式收口(执行前快照/成功 commit/失败 discard),API 经 state.undo 访问。
        let undo = Arc::new(UndoService::new(
            db.clone(),
            sessions.clone(),
            memory.clone(),
            settings.clone(),
        ));
        undo.set_world_books(world_books.clone());
        tool_registry.set_undo(undo.clone());

        // 契约注册表:引擎与多步工具共享同一实例(缓存一致;改卡后写路径 invalidate)。
        // 批次 B.6:注册表不再依赖服务类型,注入两个取数据闭包(角色卡 data_raw / 世界书条目)。
        let contract_registry = Arc::new(crate::contracts::ContractRegistry::new(
            {
                let characters = characters.clone();
                move |id: &str| characters.get(id).and_then(|c| c.data_raw)
            },
            {
                let world_books = world_books.clone();
                move |id: &str| world_books.collect_entries_for_character(id)
            },
        ));
        // 世界书写路径 → 契约缓存失效钩子(2026-10-14 修复批):独立世界书是
        // [nlkaleido_contract] 契约来源之一,而 worldbook_update 归档工具与脚本
        // importRawWorldbook 都绕过 API 端点直写 WorldBookService——钩子挂在服务层
        // 唯一写汇聚点,这些路径自动覆盖,防止「改世界书后引擎继续用旧契约直到重启」。
        // 全局书影响任意角色,无法定位单条 → 整体清空(与 API 层原口径一致)。
        {
            let registry = contract_registry.clone();
            world_books.set_write_hook(Arc::new(move || registry.clear()));
        }
        // P4:多步模式工具(get_state/apply_patch)。契约经共享 registry(与引擎同缓存);
        // 不进入 agent 正文模式的默认下发列表(chat.rs 过滤)。P6:apply_patch 契约生效时
        // 经 kaleido 服务留痕(changelog + meta.pending 维护)。
        crate::tools::multistep::register_multistep_tools(
            &tool_registry,
            sessions.clone(),
            contract_registry.clone(),
            kaleido_state.clone(),
        );
        let prompt_inject = Arc::new(Mutex::new(PromptInjectService::new(
            config.data_dir.clone(),
        )));
        let preset_library = Arc::new(Mutex::new(PresetLibraryService::new(&config.data_dir)));

        // 用户设定(角色扮演专属;任务模式不消费);同样先于 engine 创建
        let user_persona = Arc::new(Mutex::new(UserPersonaService::new(config.data_dir.clone())));
        let route_guard = Arc::new(Mutex::new(
            crate::services::route_guard_service::RouteGuardService::new(config.data_dir.clone()),
        ));
        let sync = Arc::new(Mutex::new(crate::services::sync_service::SyncService::new(
            config.data_dir.clone(),
        )));

        // 全局正则库(IMPHUB ⑥):跨角色的显示层正则;渲染侧消费点在前端
        // (与卡级脚本合并后应用),后端只负责整体读写与落盘
        let regex = Arc::new(Mutex::new(RegexScriptService::new(config.data_dir.clone())));

        // 音频播放器状态(bgm/ambient 双通道);仅 URL 播放,播放列表/设置持久化到 data/audio.json
        let audio = Arc::new(Mutex::new(AudioService::new(config.data_dir.clone())));
        let engine = Arc::new(
            AgentEngine::new(
                EngineCore {
                    connector: connector.clone(),
                    // 连接器池(二维批次 5b):进程内唯一一份,引擎与任务服务共用
                    connector_pool: std::sync::Arc::new(ConnectorPool::new()),
                    settings: settings.clone(),
                    db: db.clone(),
                    initial_model: initial_model.clone(),
                },
                EngineStorage {
                    characters: characters.clone(),
                    sessions: sessions.clone(),
                    agent_sessions: agent_sessions.clone(),
                    world_books: world_books.clone(),
                    contract_registry: contract_registry.clone(),
                    kaleido_state: kaleido_state.clone(),
                    images: images.clone(),
                },
                EnginePrompt {
                    prompt_inject: prompt_inject.clone(),
                    user_persona: user_persona.clone(),
                    quick_replies: quick_replies.clone(),
                    data_dir: config.data_dir.clone(),
                    memory: memory.clone(),
                },
                EngineExt {
                    tool_registry: tool_registry.clone(),
                    user_scripts: user_scripts.clone(),
                    script_authorizations: script_authorizations.clone(),
                    slash: slash.clone(),
                },
            )
            .with_regex_service(regex.clone())
            .with_preset_library(preset_library.clone())
            .with_image_gen(image_gen.clone())
            .with_route_guard(route_guard.clone())
            .with_memory_tables(memory_tables.clone()),
        );
        let engine_model = engine.model();
        let token_service = Arc::new(Mutex::new(TokenService::new()));

        Ok(Arc::new(AppState {
            core: CoreServices {
                config,
                contract_registry,
                engine,
                characters,
                kaleido_state,
                sessions,
                agent_sessions,
                world_books,
                tool_registry,
                token_service,
                db,
                model: Arc::new(Mutex::new(engine_model)),
                settings,
                prompt_inject,
                preset_library,
                user_persona,
                regex,
                audio,
                quick_replies,
                user_scripts,
                script_authorizations,
                memory,
                undo,
                slash,
                images,
                image_gen,
                route_guard,
                sync,
                memory_tables,
                tts,
                branch_meta,
                character_playtime,
                group_chat,
                data_location,
            },
            guards: ConcurrencyGuards {
                image_reviews: Default::default(),
                settings_update: Arc::new(AsyncMutex::new(())),
                pending_runs: Arc::new(Mutex::new(HashMap::new())),
                bootstrap_limiter: Arc::new(Mutex::new(HashMap::new())),
            },
        }))
    }

    /// 运行期设置快照:lock 后立即 clone 返回,锁中毒时 into_inner 恢复取值。
    /// 快照语义:不留锁跨 await —— 调用方拿到独立副本,锁在本函数内即释放,
    /// async 读路径一律走本方法而不是散点 .lock();写路径仍由 settings.rs 的
    /// settings_update 事务锁串行化后直接替换内存值。
    pub fn settings_snapshot(&self) -> RuntimeSettings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 失效契约缓存(角色卡写路径调用:契约来源之一变化)。
    /// 世界书写路径不再经此方法——契约缓存随 WorldBookService 的写钩子整体清空
    /// (见 AppState::new 的接线;工具/脚本写路径同样覆盖)。
    pub fn invalidate_contracts_for_character(&self, character_id: &str) {
        self.engine.invalidate_character_contract(character_id);
    }

    /// 在阻塞线程池执行只读 DB 闭包(2026-08 DB 并发改造:把同步 rusqlite 调用
    /// 移出 tokio worker,避免阻塞事件循环)。闭包收到只读池连接;
    /// 闭包内亦可调用持 Db 的 services 只读方法(它们各自从池取连接,互不冲突)。
    pub async fn db_read<T, F>(&self, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&rusqlite::Connection) -> Result<T, String> + Send + 'static,
    {
        let db = self.db.clone();
        crate::models::data_activity::spawn_blocking(move || {
            let conn = db.read()?;
            f(&conn)
        })
        .await
        .map_err(|e| format!("只读任务执行失败: {e}"))?
    }

    /// 在阻塞线程池执行写 DB 闭包。注意:闭包执行期间持有唯一写连接,
    /// 不得再调用会重新获取写锁的 services 写方法(Mutex 非重入,会自死锁);
    /// services 写方法请用 db_call(连接由服务内部按需获取)。
    pub async fn db_write<T, F>(&self, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&rusqlite::Connection) -> Result<T, String> + Send + 'static,
    {
        let db = self.db.clone();
        crate::models::data_activity::spawn_blocking(move || {
            let conn = db.write();
            f(&conn)
        })
        .await
        .map_err(|e| format!("写库任务执行失败: {e}"))?
    }

    /// 在阻塞线程池执行任意持 Db 的 services 同步调用(读或写不限;
    /// 连接由服务方法内部按需获取,故无 db_write 的重入死锁约束)。
    pub async fn db_call<T, F>(&self, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        crate::models::data_activity::spawn_blocking(f)
            .await
            .map_err(|e| format!("DB 任务执行失败: {e}"))
    }
}
