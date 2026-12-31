// 导入导出路由:/api/export/chat、/api/import/chat(SillyTavern 兼容)
// + /api/export/bundle(IMPHUB 综合导出,bundle v1,2026-10-09)
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{
    content_disposition_attachment, db_err, not_found, sanitize_export_filename, validation,
};
use crate::models::types::StMessage;
use crate::parsing::chat_jsonl::{format_st_jsonl, parse_st_jsonl};
use crate::parsing::regex_script::RegexScript;
use crate::services::prompt_inject_service::PromptInjectConfig;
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
//      类型化后可与前端 `ImportBundle` 做差集比对(同 FlowBundle 的登记口径);
//      调用方不必各自记得裁。

/// 段键版本(`kedai_import_bundle` 的值)。导入侧 `> 1` 拒绝(「文件由更新版本导出」)。
pub const IMPORT_BUNDLE_VERSION: u32 = 1;

/// 导出件生成方声明(仅溯源展示;导入端忽略)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleGenerator {
    pub app: String,
    pub version: String,
}

/// 保留 v1 备份字段。导入时只提取独立的酒馆预设文档，旧规则不生效。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetEntriesSection {
    pub format: String,
    #[serde(flatten)]
    pub config: PromptInjectConfig,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptsSection {
    pub system: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BundleSections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_entries: Option<PresetEntriesSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompts: Option<PromptsSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex_scripts: Option<Vec<RegexScript>>,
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
    pub sections: BundleSections,
}

/// 组装导出件(**纯函数**:单测据此锁段序/版本键/模式取段,不必起服务)。
///
pub fn build_bundle(
    version: &str,
    exported_at: String,
    sections: BundleSections,
) -> ImportBundleEnvelope {
    ImportBundleEnvelope {
        version: IMPORT_BUNDLE_VERSION,
        exported_at,
        generator: BundleGenerator {
            app: "kedai".to_string(),
            version: version.to_string(),
        },
        sections,
    }
}

#[derive(Deserialize)]
pub struct ExportBundleQuery {
    #[serde(default)]
    pub mode: Option<String>,
}

/// 导出端点的响应形状(**具名结构体,不得换回 `json!`**):段序契约全靠这里——
/// `json!` 会把信封塞进 `serde_json::Value`,而 `Value` 的 Map 是 BTreeMap(键按**字母序**),
/// 具名结构体直序列化进响应体,字段声明序即输出序。
#[derive(Serialize)]
struct ExportBundleResponse {
    ok: bool,
    bundle: ImportBundleEnvelope,
    warnings: Vec<String>,
}
pub async fn export_bundle(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExportBundleQuery>,
) -> Response {
    // ① 预设条目(仅角色扮演):导出件里 floors 按 order 排序并重编为 0..n
    if !matches!(q.mode.as_deref(), None | Some("" | "roleplay")) {
        return crate::api::validation("仅支持导出酒馆配置");
    }
    let preset_entries = {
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
    };
    let prompts = Some(PromptsSection {
        system: state.settings_snapshot().agent_system_prompt.0,
    });
    let regex_scripts = {
        Some(
            state
                .regex
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get()
                .scripts
                .clone(),
        )
    };
    let envelope = build_bundle(
        env!("CARGO_PKG_VERSION"),
        crate::models::db::now_iso(),
        BundleSections {
            preset_entries,
            prompts,
            regex_scripts,
        },
    );
    Json(ExportBundleResponse {
        ok: true,
        bundle: envelope,
        warnings: vec![],
    })
    .into_response()
}

/// GET /api/export/rescue-bundle — 旧版内容副本（不含完整角色卡或预设正文）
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
        "note": "旧版内容副本，仅支持恢复角色基本资料和会话文字。含聊天原文，请妥善保管。",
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

/// 下载与系统分享都会在返回前接管文件，失败路径也不能留下临时副本。
#[cfg(any(test, target_os = "android"))]
fn stage_native_export(
    cache: &std::path::Path,
    body: &[u8],
    transfer: impl FnOnce(&str) -> Result<String, String>,
) -> Result<String, String> {
    struct Pending(std::path::PathBuf);
    impl Drop for Pending {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let path = cache
        .join("exports_tmp")
        .join(format!("exp-{}.bin", uuid::Uuid::new_v4()));
    crate::utils::fs_atomic::write_atomic(&path, body)
        .map_err(|_| "无法写入导出暂存文件，请检查可用空间".to_string())?;
    let file = Pending(path);
    transfer(file.0.to_str().ok_or("暂存路径无效")?)
}

#[cfg(any(test, target_os = "android"))]
fn native_export_receipt(mode: &str, result: Result<(String, String), String>) -> Response {
    let (location, name) = match result {
        Ok(value) => value,
        Err(error) => return crate::api::internal(error),
    };
    if location.trim().is_empty() {
        return crate::api::internal("系统未返回导出回执");
    }
    let file_name = if mode == "downloads" {
        match location
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.trim().is_empty())
        {
            Some(name) => name,
            None => return crate::api::internal("系统未返回保存文件名"),
        }
    } else {
        &name
    };
    Json(json!({
        "ok": true,
        "location": location,
        "file_name": file_name,
        "mode": mode,
    }))
    .into_response()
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
        use crate::services::native_bridge_android::{
            get_update_cache_dir, save_file_to_downloads, share_file_from_path,
        };
        let result = tokio::task::spawn_blocking(move || {
            let updates = get_update_cache_dir()?;
            let cache = std::path::Path::new(&updates)
                .parent()
                .ok_or("无法定位导出缓存目录")?;
            stage_native_export(cache, &body, |path| {
                if mode == "share" {
                    share_file_from_path(&safe_name, path)
                } else {
                    save_file_to_downloads(&safe_name, path)
                }
            })
            .map(|location| (location, safe_name))
        })
        .await
        .map_err(|_| "原生导出线程失败".to_string())
        .and_then(std::convert::identity);
        native_export_receipt(mode, result)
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

    #[test]
    fn native_export_cleans_files_on_success_and_failure() {
        let root = crate::utils::test_support::TempDataDir::new("android-export");
        for ok in [true, false] {
            let result = stage_native_export(&root, b"abc", |name| {
                assert_eq!(std::fs::read(name).unwrap(), b"abc");
                if ok {
                    Ok("下载/文本.txt".to_owned())
                } else {
                    Err("取消".to_owned())
                }
            });
            assert_eq!(result.is_ok(), ok);
            assert_eq!(
                std::fs::read_dir(root.join("exports_tmp")).unwrap().count(),
                0
            );
        }
    }

    #[tokio::test]
    async fn native_export_errors_and_renamed_downloads_reach_the_caller() {
        use axum::body::to_bytes;
        for error in [
            Err("中断".to_owned()),
            Ok(("".into(), "a.txt".into())),
            Ok(("下载/".into(), "a.txt".into())),
        ] {
            assert_eq!(native_export_receipt("downloads", error).status(), 500);
        }
        for (mode, location, expected) in [
            ("downloads", "下载/MoriTavern/a (2).txt", "a (2).txt"),
            ("share", "已调起系统分享", "a.txt"),
        ] {
            let response = native_export_receipt(mode, Ok((location.to_string(), "a.txt".into())));
            assert_eq!(response.status(), 200);
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                json!({"ok":true,"location":location,"file_name":expected,"mode":mode})
            );
        }
    }

    /// 全 6 段都能填上的载荷(用于锁「模式取段」与「段序」)
    fn full_sections() -> BundleSections {
        BundleSections {
            preset_entries: Some(PresetEntriesSection {
                format: "kedai_inject".to_string(),
                config: PromptInjectConfig::default(),
            }),
            prompts: Some(PromptsSection {
                system: "r".to_string(),
            }),
            regex_scripts: Some(Vec::new()),
        }
    }

    /// 段序固定:serde 按字段声明序输出 —— preset_entries → flows → prompts → skills
    /// → regex_scripts → plugins(手拼 json! 的 Map 会按字母序,故必须由类型承载)
    #[test]
    fn bundle_section_order_is_fixed() {
        let envelope = build_bundle("9.9.9", "t".into(), full_sections());
        let text = serde_json::to_string(&envelope).unwrap();
        assert!(
            text.starts_with(r#"{"kedai_import_bundle":1,"exported_at":"t","generator":"#),
            "信封键序/版本键不对: {text}"
        );
        let pos = |k: &str| text.find(&format!("\"{k}\"")).unwrap_or(usize::MAX);
        assert!(pos("preset_entries") < pos("prompts"), "{text}");
        assert!(pos("prompts") < pos("regex_scripts"), "{text}");
        assert_eq!(envelope.generator.app, "kedai");
        assert_eq!(envelope.generator.version, "9.9.9");
        let value = serde_json::to_value(&envelope).unwrap();
        assert_eq!(value["sections"]["prompts"], json!({"system":"r"}));
        for retired in ["skills", "flows", "plugins", "runtime", "task"] {
            assert!(!text.contains(&format!("\"{retired}\"")));
        }
    }
    /// 空段省略 + 载荷全在 sections 内(顶层不得出现段键)
    #[test]
    fn envelope_keeps_payload_inside_sections() {
        let envelope = build_bundle("9.9.9", "t".into(), BundleSections::default());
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
}
