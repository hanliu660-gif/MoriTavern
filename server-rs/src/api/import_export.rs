// 导入导出路由:/api/export/chat、/api/import/chat(SillyTavern 兼容)
// + /api/export/bundle(IMPHUB 综合导出,bundle v1,2026-10-09)
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{
    content_disposition_attachment, db_err, internal, not_found, sanitize_export_filename,
    validation,
};
use crate::models::types::StMessage;
use crate::parsing::chat_jsonl::{format_st_jsonl, parse_st_jsonl};
use crate::parsing::regex_script::RegexScript;
use crate::plugins::ToolPluginLoader;
use crate::services::agent_flow_service::FlowBundle;
use crate::services::prompt_inject_service::PromptInjectConfig;
use crate::services::settings_service::AppMode;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct SessionQuery {
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Deserialize)]
pub struct ImportBody {
    #[serde(default)]
    pub session_id: Option<String>,
    pub messages: Vec<StMessage>,
}

/// GET /api/export/chat:导出会话消息
pub async fn export_chat(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SessionQuery>,
) -> Response {
    let Some(sid) = q.session_id else {
        return validation("缺少 session_id 查询参数");
    };
    if sid.trim().is_empty() {
        return validation("缺少 session_id 查询参数");
    }
    let svc = state.sessions.clone();
    let sid_q = sid.clone();
    let messages = match state
        .db_call(move || {
            // 存在性校验 + 导出合并进同一阻塞任务(两次读取一次调度)
            svc.get(&sid_q)?;
            Some(svc.export_chat(&sid_q))
        })
        .await
    {
        Err(e) => return db_err(&e),
        Ok(None) => return not_found("会话不存在"),
        Ok(Some(m)) => m,
    };
    Json(json!({ "session_id": sid, "messages": messages })).into_response()
}

/// POST /api/import/chat:导入消息(**原子替换**——失败不改动原数据;空数组 = 清空)
pub async fn import_chat(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ImportBody>,
) -> Response {
    let Some(sid) = body.session_id else {
        return validation("缺少 session_id");
    };
    if sid.trim().is_empty() {
        return validation("缺少 session_id");
    }
    let svc = state.sessions.clone();
    let sid_q = sid.clone();
    let imported = state
        .db_call(move || {
            // 存在性校验 + 导入合并进同一阻塞任务
            svc.get(&sid_q)?;
            Some(svc.import_chat(&sid_q, body.messages))
        })
        .await;
    match imported {
        Err(e) => db_err(&e),
        Ok(None) => not_found("会话不存在"),
        Ok(Some(Ok(n))) => Json(json!({ "ok": true, "imported": n })).into_response(),
        Ok(Some(Err(e))) => validation(e),
    }
}

#[derive(Deserialize)]
pub struct ImportJsonlBody {
    #[serde(default)]
    pub session_id: Option<String>,
    pub jsonl: String,
}

#[derive(Deserialize)]
pub struct CleanExportQuery {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
}

/// GET /api/export/chat/clean?session_id=...&format=md|html（Phase 3.3：干净阅读版导出，剔除 <think>/MVU 脏标签）
pub async fn export_chat_clean(
    State(state): State<Arc<AppState>>,
    Query(q): Query<CleanExportQuery>,
) -> Response {
    let Some(sid) = q.session_id.filter(|s| !s.trim().is_empty()) else {
        return validation("缺少 session_id 查询参数");
    };
    let is_html = q
        .format
        .as_deref()
        .map(|f| f.eq_ignore_ascii_case("html"))
        .unwrap_or(false);
    let sessions = state.sessions.clone();
    let chars = state.characters.clone();
    let sid_q = sid.clone();
    let res = state
        .db_call(move || {
            let sess = sessions.get(&sid_q)?;
            let char_name = chars
                .get(&sess.character_id)
                .map(|c| c.chara_name)
                .unwrap_or_else(|| "角色".to_string());
            let msgs = sessions.get_messages(&sid_q);
            Some((sess.character_id, sess.title, char_name, msgs))
        })
        .await;
    let (char_id, title, char_name, msgs) = match res {
        Err(e) => return db_err(&e),
        Ok(None) => return not_found("会话不存在"),
        Ok(Some(v)) => v,
    };
    let user_name = state
        .user_persona
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .resolve_for_character(Some(&char_id))
        .user_name()
        .unwrap_or("用户")
        .to_string();

    let clean_stem = if title.trim().is_empty() {
        format!("reading-{sid}")
    } else {
        format!("{}-干净阅读版", title.trim())
    };
    if is_html {
        let html = crate::services::branch_meta_service::format_clean_html(
            &title, &char_name, &user_name, &msgs,
        );
        (
            axum::http::StatusCode::OK,
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "text/html; charset=utf-8".to_string(),
                ),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    content_disposition_attachment(&format!("{clean_stem}.html")),
                ),
            ],
            html,
        )
            .into_response()
    } else {
        let md = crate::services::branch_meta_service::format_clean_markdown(
            &title, &char_name, &user_name, &msgs,
        );
        (
            axum::http::StatusCode::OK,
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "text/markdown; charset=utf-8".to_string(),
                ),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    content_disposition_attachment(&format!("{clean_stem}.md")),
                ),
            ],
            md,
        )
            .into_response()
    }
}

/// GET /api/export/chat/jsonl?session_id=... — 导出 SillyTavern 标准 `.jsonl` 聊天记录
pub async fn export_chat_jsonl(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SessionQuery>,
) -> Response {
    let Some(sid) = q.session_id.filter(|s| !s.trim().is_empty()) else {
        return validation("缺少 session_id 查询参数");
    };
    let sessions = state.sessions.clone();
    let chars = state.characters.clone();
    let user_name = state
        .user_persona
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .user_name()
        .unwrap_or("用户")
        .to_string();
    let sid_q = sid.clone();
    let res = state
        .db_call(move || {
            let sess = sessions.get(&sid_q)?;
            let char_name = chars
                .get(&sess.character_id)
                .map(|c| c.chara_name)
                .unwrap_or_else(|| "Character".to_string());
            let msgs = sessions.export_chat(&sid_q);
            Some((sess.created_at, sess.title, char_name, msgs))
        })
        .await;
    match res {
        Err(e) => db_err(&e),
        Ok(None) => not_found("会话不存在"),
        Ok(Some((created_at, title, char_name, msgs))) => {
            let body = format_st_jsonl(&msgs, &user_name, &char_name, &created_at, None);
            let stem = if title.trim().is_empty() {
                format!("{char_name}-{sid}")
            } else {
                format!("{char_name}-{}", title.trim())
            };
            (
                axum::http::StatusCode::OK,
                [
                    (
                        axum::http::header::CONTENT_TYPE,
                        "application/x-ndjson; charset=utf-8".to_string(),
                    ),
                    (
                        axum::http::header::CONTENT_DISPOSITION,
                        content_disposition_attachment(&format!("{stem}.jsonl")),
                    ),
                ],
                body,
            )
                .into_response()
        }
    }
}

/// POST /api/import/chat/jsonl — 导入 SillyTavern `.jsonl` 聊天记录(任一行损坏整份拒收,原子替换)
pub async fn import_chat_jsonl(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<ImportJsonlBody>,
) -> Response {
    let Some(sid) = body.session_id.filter(|s| !s.trim().is_empty()) else {
        return validation("缺少 session_id");
    };
    let parsed = match parse_st_jsonl(&body.jsonl) {
        Ok(p) => p,
        Err(e) => return validation(e),
    };
    let svc = state.sessions.clone();
    let sid_q = sid.clone();
    let msgs = parsed.messages;
    let imported = state
        .db_call(move || {
            svc.get(&sid_q)?;
            Some(svc.import_chat(&sid_q, msgs))
        })
        .await;
    match imported {
        Err(e) => db_err(&e),
        Ok(None) => not_found("会话不存在"),
        Ok(Some(Ok(n))) => Json(json!({
            "ok": true,
            "imported": n,
            "user_name": parsed.user_name,
            "character_name": parsed.character_name,
            "chat_metadata": parsed.chat_metadata,
        }))
        .into_response(),
        Ok(Some(Err(e))) => validation(e),
    }
}

// ==================== 综合导出:IMPHUB bundle v1(2026-10-09) ====================
//
// 导出件是**跨机器文件**(用户会拷到另一台机器再导入),字段漂移代价最高;
// 故与流程搬运包(FlowBundle)同款纪律——**具名结构体,不用 json! 手拼**:
//   ① 段序固定:`serde_json::Map` 默认按字母序,`json!` 拼出来的段序不受控;
//      serde 按字段声明序序列化,段序由类型定义一处锁定(单测逐段断言);
//   ② 形状可机检:bundle 是前端「综合导入」预览与执行两侧共读的线格式,
//      类型化后可与前端 `ImportBundle` 做差集比对(同 FlowBundle 的登记口径);
//   ③ 模式取段单一出处:①预设条目/⑥正则是角色扮演专属,裁剪收在 [`build_bundle`] 里,
//      调用方不必各自记得裁。

/// 段键版本(`kedai_import_bundle` 的值)。导入侧 `> 1` 拒绝(「文件由更新版本导出」)。
pub const IMPORT_BUNDLE_VERSION: u32 = 1;

/// 导出件生成方声明(仅溯源展示;导入端忽略)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleGenerator {
    pub app: String,
    pub version: String,
}

/// ① 预设条目段:kedai 注入形态(判别位 `format` + 注入配置本体)。
/// `st_preset` 形态不落本结构——那是「酒馆预设原文件整段交后端解析」的另一条路,
/// 由前端按文件形状分流到 `POST /api/prompt-inject/import`(见 IMPHUB 执行稿 §2.1.5)。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetEntriesSection {
    pub format: String,
    #[serde(flatten)]
    pub config: PromptInjectConfig,
}

/// ③④ 提示词段:系统 agent 提示词(双模式变体)+ 运行时主 Agent 提示词(双文件)。
/// 空串语义 = 「未自定义」(导入侧不写该变体、不覆盖本机)——契约文档同一口径。
///
/// `runtime_task`(RTSPLIT-1,2026-11-02)是任务模式那份 `AGENTS_RUNTIME.task.md`。
/// `#[serde(default)]` + 省略空值保证 bundle v1 向后兼容:旧导出件没有该键(读入即空串,
/// 导入侧按「未自定义」处理);新导出件在任务侧未自定义时也不写该键(旧导入端忽略未知键)。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptsSection {
    pub system: SystemPrompts,
    pub runtime: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub runtime_task: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemPrompts {
    pub roleplay: String,
    pub task: String,
}

/// ⑤ 技能段条目:与导入形状(`SkillImport`)同形——不带 id/created_at
/// (导入端按 name 覆盖,id 由本机分配),`allowed_tools` 是**数组**(不是库里的 JSON 字符串)。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillEntry {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    #[serde(default)]
    pub run_as_subagent: bool,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub folder: String,
}

/// ⑦ 插件段条目:文件名 + 文件夹 + 插件配置本体(导出时已按解析后的规范形状归一)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginEntry {
    pub file: String,
    #[serde(default)]
    pub folder: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parameters: serde_json::Value,
    pub script: String,
}

/// 6 段载荷。段缺省(`None`)→ 序列化时**整段省略**;task 模式天然不含 ①⑥。
/// 字段声明序 = 导出件的段序契约:**preset_entries → flows → prompts → skills → regex_scripts → plugins**。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BundleSections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_entries: Option<PresetEntriesSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flows: Option<FlowBundle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompts: Option<PromptsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<SkillEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex_scripts: Option<Vec<RegexScript>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<Vec<PluginEntry>>,
}

/// 综合导出件(信封 + 段):顶层只放元信息,**全部内容进 `sections`**
/// (未知段键天然可忽略,前向兼容规则清晰)。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportBundleEnvelope {
    /// 版本键(见 [`IMPORT_BUNDLE_VERSION`])
    #[serde(rename = "kedai_import_bundle")]
    pub version: u32,
    pub exported_at: String,
    pub generator: BundleGenerator,
    /// 导出方模式(仅供人工识别;导入取段一律以本机当前模式为准)
    pub app_mode: String,
    pub sections: BundleSections,
}

/// 组装导出件(**纯函数**:单测据此锁段序/版本键/模式取段,不必起服务)。
///
/// 模式裁剪在**这里**做:roleplay 全 6 段,task 只 ②③④⑤⑦——把段都取出来交给本函数,
/// 由它按模式裁,避免「哪个调用方忘了裁」这类分叉(①⑥ 是角色扮演专属)。
pub fn build_bundle(
    mode: AppMode,
    version: &str,
    exported_at: String,
    mut sections: BundleSections,
) -> ImportBundleEnvelope {
    if mode == AppMode::Task {
        sections.preset_entries = None;
        sections.regex_scripts = None;
    }
    ImportBundleEnvelope {
        version: IMPORT_BUNDLE_VERSION,
        exported_at,
        generator: BundleGenerator {
            app: "kedai".to_string(),
            version: version.to_string(),
        },
        app_mode: mode.as_str().to_string(),
        sections,
    }
}

#[derive(Deserialize)]
pub struct ExportBundleQuery {
    /// 导出模式:`roleplay`(缺省,兼容不带 mode 的调用方)/ `task`——决定包含哪些段(①⑥ 仅角色扮演)
    #[serde(default)]
    pub mode: Option<String>,
}

/// 导出端点的响应形状(**具名结构体,不得换回 `json!`**):段序契约全靠这里——
/// `json!` 会把信封塞进 `serde_json::Value`,而 `Value` 的 Map 是 BTreeMap(键按**字母序**),
/// ①→⑦ 的段序会在 HTTP 边界被静默打乱(实测:端点级测试抓出 flows 排到 preset_entries 之前);
/// 具名结构体直序列化进响应体,字段声明序即输出序。
#[derive(Serialize)]
struct ExportBundleResponse {
    ok: bool,
    bundle: ImportBundleEnvelope,
    /// 插件目录里解析失败的文件(不导出;原因如实回报,不影响其余段)
    warnings: Vec<String>,
}

/// GET /api/export/bundle?mode=roleplay|task:组装**综合导出件**(IMPHUB bundle v1)。
///
/// 各段来源(与综合导入的逐段执行端点一一对应):
/// - ① preset_entries:内存注入配置(恒 `kedai_inject`;floors 按 order 排序并重编——导出件归一)
/// - ② flows:流程库全库搬运包(与 /api/agent-flows/export 同一函数,形状同源)
/// - ③④ prompts:设置里的双模式系统提示词(**原始值**,空串 = 未自定义)+ DATA_DIR 运行时提示词
/// - ⑤ skills:技能库全量(含停用;含 folder)
/// - ⑥ regex_scripts:全局正则库(角色扮演专属)
/// - ⑦ plugins:data/plugins/tools/*.json 的解析结果(解析失败的项**不导出**,原因随 `warnings` 回报)
pub async fn export_bundle(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExportBundleQuery>,
) -> Response {
    let mode = AppMode::parse(q.mode.as_deref().unwrap_or(""));

    // ① 预设条目(仅角色扮演):导出件里 floors 按 order 排序并重编为 0..n
    let preset_entries = if mode == AppMode::Roleplay {
        let cfg = state
            .prompt_inject
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get()
            .clone();
        let mut floors = cfg.floors;
        floors.sort_by_key(|f| f.order);
        for (i, f) in floors.iter_mut().enumerate() {
            f.order = i;
        }
        Some(PresetEntriesSection {
            format: "kedai_inject".to_string(),
            config: PromptInjectConfig {
                mode: cfg.mode,
                simple: cfg.simple,
                floors,
                st_preset: cfg.st_preset,
                active_preset_id: cfg.active_preset_id,
            },
        })
    } else {
        None
    };

    // ② 流程:全库搬运包(持锁只读,与 export_agent_flows 同一路径)
    let flow = state.flow.clone();
    let flows = match state
        .db_call(move || {
            let svc = flow.lock().unwrap_or_else(|e| e.into_inner());
            svc.export_bundle(None)
        })
        .await
    {
        Ok(Ok(bundle)) => Some(bundle),
        Ok(Err(e)) => return validation(e),
        Err(e) => return internal(e),
    };

    // ③④ 提示词:设置(不留锁跨 await,取快照)+ 运行时主提示词文件(RTSPLIT-1 起两份)
    let settings = state.settings_snapshot();
    // 角色扮演那份:文件缺失时回退内置默认(与运行时注入同源),故用 read()
    let runtime = match state.runtime_prompt.read() {
        Ok(text) => text,
        Err(e) => return internal(e),
    };
    // 任务那份:缺省为空(无内置默认)。读到错误不当作「未自定义」——那会把
    // 「文件坏了」伪装成「没配置」,导出件静默少一段。
    let runtime_task = match state.runtime_prompt_task.read_optional() {
        Ok(text) => text.unwrap_or_default(),
        Err(e) => return internal(e),
    };
    let prompts = Some(PromptsSection {
        system: SystemPrompts {
            roleplay: settings.agent_system_prompt.0.clone(),
            // task 变体是覆盖层原始值(None = 未自定义 → 空串);不导出 for_mode 合并后的
            // 内置缺省词——那会把「跟随内置演进」变成「导入即钉死当前版本」
            task: settings
                .task
                .agent_system_prompt
                .as_ref()
                .map(|v| v.0.clone())
                .unwrap_or_default(),
        },
        runtime,
        runtime_task,
    });

    // ⑤ 技能:库全量(含停用)
    let skills = state.skills.clone();
    let skill_records = match state.db_call(move || skills.list(false)).await {
        Ok(list) => list,
        Err(e) => return internal(e),
    };
    let skills = Some(
        skill_records
            .into_iter()
            .map(|s| SkillEntry {
                name: s.name,
                description: s.description,
                content: s.content,
                allowed_tools: crate::services::skill_service::parse_allowed_tools(
                    &s.allowed_tools,
                ),
                run_as_subagent: s.run_as_subagent,
                model: s.model,
                folder: s.folder,
            })
            .collect::<Vec<_>>(),
    );

    // ⑥ 全局正则(仅角色扮演)
    let regex_scripts = if mode == AppMode::Roleplay {
        Some(
            state
                .regex
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get()
                .scripts
                .clone(),
        )
    } else {
        None
    };

    // ⑦ 插件:磁盘解析结果(同步遍历 + 逐文件解析,挪阻塞线程池;B-1)
    let dir = state.config.data_dir.join("plugins").join("tools");
    let (loaded, warnings) = crate::models::data_activity::spawn_blocking(move || {
        ToolPluginLoader::new(dir).parse_all()
    })
    .await
    .unwrap_or_default();
    let plugins = Some(
        loaded
            .into_iter()
            .map(|p| PluginEntry {
                file: p.file,
                folder: p.folder,
                name: p.definition.name,
                description: p.definition.description,
                parameters: p.definition.parameters,
                script: p.script,
            })
            .collect::<Vec<_>>(),
    );

    let envelope = build_bundle(
        mode,
        env!("CARGO_PKG_VERSION"),
        crate::models::db::now_iso(),
        BundleSections {
            preset_entries,
            flows,
            prompts,
            skills,
            regex_scripts,
            plugins,
        },
    );
    Json(ExportBundleResponse {
        ok: true,
        bundle: envelope,
        warnings,
    })
    .into_response()
}

/// GET /api/export/rescue-bundle — 一键整库抢救备份（角色卡 + 全部会话与消息 + 世界书 + 正则 + 预设 + 面具 + 群聊，绝不包含 API 密钥）
pub async fn export_rescue_bundle(State(state): State<Arc<AppState>>) -> Response {
    let chars_svc = state.characters.clone();
    let sess_svc = state.sessions.clone();
    let wb_svc = state.world_books.clone();
    let db_snap = state
        .db_call(move || {
            let characters = chars_svc.list();
            let sessions = sess_svc.list_all();
            let mut chats = Vec::with_capacity(sessions.len());
            for s in sessions {
                let messages = sess_svc.export_chat(&s.id);
                chats.push(json!({
                    "id": s.id,
                    "character_id": s.character_id,
                    "character_name": s.character_name,
                    "title": s.title,
                    "updated_at": s.updated_at,
                    "messages": messages,
                }));
            }
            let world_books = wb_svc.list();
            (characters, chats, world_books)
        })
        .await;
    let (characters, chats, world_books) = match db_snap {
        Ok(v) => v,
        Err(e) => return db_err(&e),
    };
    let regex_scripts = state
        .regex
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .scripts
        .clone();
    let prompt_inject = state
        .prompt_inject
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .clone();
    let user_persona = state
        .user_persona
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .clone();
    let group_chats = state
        .group_chat
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .list();
    let preset_metas = state
        .preset_library
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .list();

    Json(json!({
        "moritavern_rescue_bundle": 1,
        "exported_at": crate::models::db::now_iso(),
        "version": env!("CARGO_PKG_VERSION"),
        "note": "不含任何 API Key 与密钥，仅供整库安全备份与灾难抢救",
        "counts": {
            "characters": characters.len(),
            "sessions": chats.len(),
            "world_books": world_books.len(),
            "regex_scripts": regex_scripts.len(),
            "group_chats": group_chats.len(),
            "presets": preset_metas.len(),
        },
        "characters": characters,
        "sessions": chats,
        "world_books": world_books,
        "regex_scripts": regex_scripts,
        "prompt_inject": prompt_inject,
        "user_persona": user_persona,
        "group_chats": group_chats,
        "presets_meta": preset_metas,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct NativeExportQuery {
    pub name: String,
    #[serde(default)]
    pub mode: Option<String>,
}

/// POST /api/export/native-save?name=...&mode=downloads|share
///
/// Android 端统一文本/二进制落盘通道：前端直接 POST 原始字节流（无 JNI 字符串大小上限、
/// 支持 PNG/图片/大备份），服务端落入应用私有缓存临时文件后同步调用 Kotlin MediaStore.Downloads
/// （默认 `下载/MoriTavern/<name>`）或系统分享选单，并返回真实保存路径或同步错误。
pub async fn export_native_save(
    Query(q): Query<NativeExportQuery>,
    body: axum::body::Bytes,
) -> Response {
    let safe_name = sanitize_export_filename(&q.name, "");
    if safe_name.is_empty() {
        return validation("缺少合法的导出文件名");
    }
    let mode = match q.mode.as_deref().map(str::trim) {
        None | Some("") | Some("downloads") => "downloads",
        Some("share") => "share",
        Some(other) => return validation(format!("不支持的导出模式: {other}")),
    };
    #[cfg(target_os = "android")]
    {
        let mode_owned = mode.to_string();
        let name_owned = safe_name.clone();
        let result = tokio::task::spawn_blocking(move || -> Result<(String, String), String> {
            let updates_dir = crate::services::native_bridge_android::get_update_cache_dir()?;
            let cache_root = std::path::Path::new(&updates_dir)
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| std::path::PathBuf::from(&updates_dir));
            let tmp_dir = cache_root.join("exports_tmp");
            std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建导出暂存目录失败: {e}"))?;
            let tmp_path = tmp_dir.join(format!("exp-{}.bin", uuid::Uuid::new_v4()));
            std::fs::write(&tmp_path, &body).map_err(|e| format!("写入导出暂存文件失败: {e}"))?;
            let tmp_str = tmp_path.to_string_lossy().into_owned();
            let bridge_res = if mode_owned == "share" {
                crate::services::native_bridge_android::share_file_from_path(&name_owned, &tmp_str)
            } else {
                crate::services::native_bridge_android::save_file_to_downloads(
                    &name_owned,
                    &tmp_str,
                )
            };
            if bridge_res.is_err() {
                let _ = std::fs::remove_file(&tmp_path);
            }
            let location = bridge_res?;
            let actual_name = location
                .rsplit(['/', '\\'])
                .next()
                .filter(|s| !s.is_empty() && mode_owned == "downloads")
                .unwrap_or(&name_owned)
                .to_string();
            Ok((location, actual_name))
        })
        .await;
        match result {
            Err(e) => internal(format!("原生导出线程失败: {e}")),
            Ok(Err(e)) => internal(e),
            Ok(Ok((location, file_name))) => Json(json!({
                "ok": true,
                "location": location,
                "file_name": file_name,
                "mode": mode,
            }))
            .into_response(),
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (&body, mode, safe_name);
        validation("原生直存通道仅用于 Android 客户端")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 全 6 段都能填上的载荷(用于锁「模式取段」与「段序」)
    fn full_sections() -> BundleSections {
        BundleSections {
            preset_entries: Some(PresetEntriesSection {
                format: "kedai_inject".to_string(),
                config: PromptInjectConfig::default(),
            }),
            flows: Some(FlowBundle {
                kedai_flow_bundle: 1,
                exported_at: "t".to_string(),
                root_id: None,
                flows: Vec::new(),
            }),
            prompts: Some(PromptsSection {
                system: SystemPrompts {
                    roleplay: "r".to_string(),
                    task: "t".to_string(),
                },
                runtime: "x".to_string(),
                runtime_task: String::new(),
            }),
            skills: Some(Vec::new()),
            regex_scripts: Some(Vec::new()),
            plugins: Some(Vec::new()),
        }
    }

    /// 段序固定:serde 按字段声明序输出 —— preset_entries → flows → prompts → skills
    /// → regex_scripts → plugins(手拼 json! 的 Map 会按字母序,故必须由类型承载)
    #[test]
    fn bundle_section_order_is_fixed() {
        let envelope = build_bundle(AppMode::Roleplay, "9.9.9", "t".into(), full_sections());
        let text = serde_json::to_string(&envelope).unwrap();
        assert!(
            text.starts_with(r#"{"kedai_import_bundle":1,"exported_at":"t","generator":"#),
            "信封键序/版本键不对: {text}"
        );
        let pos = |k: &str| text.find(&format!("\"{k}\"")).unwrap_or(usize::MAX);
        assert!(pos("preset_entries") < pos("flows"), "{text}");
        assert!(pos("flows") < pos("prompts"), "{text}");
        assert!(pos("prompts") < pos("skills"), "{text}");
        assert!(pos("skills") < pos("regex_scripts"), "{text}");
        assert!(pos("regex_scripts") < pos("plugins"), "{text}");
        assert_eq!(envelope.generator.app, "kedai");
        assert_eq!(envelope.generator.version, "9.9.9");
        assert_eq!(envelope.app_mode, "roleplay");
    }

    /// 模式取段:task 模式**一律裁掉** ①预设条目与 ⑥正则(哪怕调用方填了),
    /// 其余四段照旧;app_mode 如实记录导出方模式
    #[test]
    fn task_mode_drops_roleplay_only_sections() {
        let envelope = build_bundle(AppMode::Task, "9.9.9", "t".into(), full_sections());
        assert!(envelope.sections.preset_entries.is_none());
        assert!(envelope.sections.regex_scripts.is_none());
        assert!(envelope.sections.flows.is_some());
        assert!(envelope.sections.prompts.is_some());
        assert!(envelope.sections.skills.is_some());
        assert!(envelope.sections.plugins.is_some());
        assert_eq!(envelope.app_mode, "task");
        let text = serde_json::to_string(&envelope).unwrap();
        assert!(!text.contains("preset_entries"), "task 导出不得含①: {text}");
        assert!(!text.contains("regex_scripts"), "task 导出不得含⑥: {text}");
    }

    /// 空段省略 + 载荷全在 sections 内(顶层不得出现段键)
    #[test]
    fn envelope_keeps_payload_inside_sections() {
        let envelope = build_bundle(
            AppMode::Roleplay,
            "9.9.9",
            "t".into(),
            BundleSections::default(),
        );
        let text = serde_json::to_string(&envelope).unwrap();
        assert!(text.contains(r#""sections":{}"#), "空段应整体省略: {text}");
        // 顶层只放元信息:段键只应出现在 sections 之内(此处全空,故整体不出现)
        for key in [
            "preset_entries",
            "flows",
            "prompts",
            "skills",
            "regex_scripts",
            "plugins",
        ] {
            assert!(
                !text.contains(&format!("\"{key}\"")),
                "段键漏到顶层: {text}"
            );
        }
    }

    /// ⑤ 技能段条目形状:allowed_tools 是**数组**(不是库里的 JSON 字符串),folder 透传
    #[test]
    fn skill_entry_shape_is_import_ready() {
        let entry = SkillEntry {
            name: "写作".to_string(),
            description: "d".to_string(),
            content: "c".to_string(),
            allowed_tools: vec!["read".to_string()],
            run_as_subagent: false,
            model: String::new(),
            folder: "写作/草稿".to_string(),
        };
        let v = serde_json::to_value(&entry).unwrap();
        assert_eq!(v["allowed_tools"], json!(["read"]));
        assert_eq!(v["folder"], "写作/草稿");
        // 反向也收得下(导入端把段条目直接喂给 POST /api/skills 的 SkillImport)
        let back: SkillEntry = serde_json::from_value(v).unwrap();
        assert_eq!(back.folder, "写作/草稿");
    }
}
