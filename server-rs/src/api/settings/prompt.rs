use crate::api::app_state::AppState;
use crate::api::validation;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::{unsupported_target, RETIRED_SETTINGS};

#[derive(Deserialize, Default)]
pub struct PromptPreviewQuery {
    pub session_id: Option<String>,
    pub character_id: Option<String>,
    pub mode: Option<String>,
}

#[derive(Serialize)]
struct PromptPreviewLayer {
    source: String,
    role: String,
    layer: u8,
    order: usize,
    content: String,
}

/// 预览响应的线格式载体(WB-E 批 2,遗留 L31):此前响应由 `json!` 手工拼,字段集合与
/// `web/src/api/types.ts` 的 `PromptPreview` 无机器比对——后端加字段、前端漏改不报错。
/// 改为结构体后即可登记进 `tools/check-contract.mjs`(该脚本按 `pub struct` 取字段集合)。
/// `warnings` 恒下发数组(空集也带),内容是**结构化码**,中文文案在
/// `web/src/utils/promptWarnings.ts` 单一出处映射。
#[derive(Serialize)]
pub struct PromptPreviewResponse {
    ok: bool,
    note: &'static str,
    layers: Vec<PromptPreviewLayer>,
    warnings: Vec<&'static str>,
}

fn push_preview_layer(
    layers: &mut Vec<PromptPreviewLayer>,
    source: impl Into<String>,
    role: impl Into<String>,
    layer: u8,
    content: impl Into<String>,
) {
    let content = content.into();
    if content.trim().is_empty() {
        return;
    }
    layers.push(PromptPreviewLayer {
        source: source.into(),
        role: role.into(),
        layer,
        order: layers.len(),
        content,
    });
}

fn stable_history_hash(text: &str) -> String {
    // 非加密用途：只用于预览中识别“内容是否变化”，不返回原文。
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// GET /api/settings/prompt-preview：按最终注入顺序输出来源层。
/// 历史层仅含 role/字符长度/稳定哈希，绝不返回聊天正文或连接密钥。
pub async fn prompt_preview(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PromptPreviewQuery>,
) -> Response {
    if unsupported_target(query.mode.as_deref()) {
        return validation(RETIRED_SETTINGS);
    }
    let mut layers = Vec::new();
    // WB-E 提示层(遗留 L31):告警以**结构化码**输出,中文文案在前端单一出处映射
    // (`web/src/utils/promptWarnings.ts`),避免提示词面文案在两侧分叉。
    let mut warnings: Vec<&'static str> = Vec::new();
    // 角色卡里是否有「会进 system 的常驻条目」:None = 本次预览没带角色卡上下文(无从判定)。
    let mut constant_system_entry: Option<bool> = None;
    let character_id = query
        .character_id
        .filter(|id| !id.trim().is_empty())
        .or_else(|| {
            query
                .session_id
                .as_deref()
                .and_then(|sid| state.sessions.get(sid))
                .map(|s| s.character_id)
        });
    let inject =
        crate::api::presets::effective_config(&state, character_id.as_deref()).tavern_snapshot();
    let is_pure_st_preset = inject.mode
        == crate::services::prompt_inject_service::InjectMode::StPreset
        && inject.st_preset.is_some();
    let settings = state.settings_snapshot().into_tavern_request();
    let user_persona = state
        .user_persona
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .resolve_for_character(character_id.as_deref());
    let template_missing_world_info = !is_pure_st_preset
        && !settings.agent_system_prompt.0.trim().is_empty()
        && !settings.agent_system_prompt.0.contains("{{world_info}}");
    if !is_pure_st_preset {
        if settings.agent_system_prompt.0.trim().is_empty() {
            let fallback = "内置角色扮演与文学创作模板（发送时按角色展开）";
            push_preview_layer(&mut layers, "default_template", "system", 5, fallback);
        } else {
            push_preview_layer(
                &mut layers,
                "custom_template",
                "system",
                5,
                settings.agent_system_prompt.0.clone(),
            );
        }
        if let Some(block) = user_persona.block() {
            push_preview_layer(&mut layers, "user_persona", "system", 3, block);
        }
    }

    if let Some(doc) = &inject.st_preset {
        for entry in &doc.prompt_order {
            if !entry.enabled {
                continue;
            }
            if let Some(item) = doc
                .prompts
                .iter()
                .find(|p| p.identifier == entry.identifier)
            {
                if entry.identifier == "personaDescription"
                    && item.injection_position
                        != crate::parsing::st_preset::INJECTION_POSITION_ABSOLUTE
                {
                    if user_persona.enabled {
                        push_preview_layer(
                            &mut layers,
                            "user_persona",
                            &item.role,
                            4,
                            user_persona.description.clone(),
                        );
                    }
                } else if !item.content.trim().is_empty() {
                    push_preview_layer(
                        &mut layers,
                        format!("st_preset:{}", item.name),
                        &item.role,
                        4,
                        item.content.clone(),
                    );
                }
            }
        }
    }

    let (preview_character, preview_entries) = match character_id.as_deref() {
        Some(character_id) => {
            // 角色卡 + 世界书条目读取(同步 SQLite)合并进同一阻塞任务(DB 并发改造)
            let cid = character_id.to_string();
            let characters = state.characters.clone();
            let world_books = state.world_books.clone();
            let (character, wb_entries) = state
                .db_call(move || {
                    let character = characters.get(&cid);
                    let entries = character
                        .as_ref()
                        .map(|_| world_books.collect_entries_for_character(&cid))
                        .unwrap_or_default();
                    (character, entries)
                })
                .await
                .unwrap_or((None, Vec::new()));
            match character {
                Some(character) => {
                    let mut entries = character
                        .data_raw
                        .as_ref()
                        .map(crate::parsing::world_book::character_book_entries)
                        .unwrap_or_default();
                    entries.extend(wb_entries);
                    (Some(character), entries)
                }
                None => (None, Vec::new()),
            }
        }
        None => (None, Vec::new()),
    };

    // 角色卡层(位置 3):仅在带角色卡上下文时展示。
    if let Some(character) = &preview_character {
        // 常驻条目中真正会被 {{world_info}} 带走的子集(role 缺省即 system,与引擎 sys_world 同判据)
        constant_system_entry = Some(preview_entries.iter().any(|entry| {
            entry.enabled && entry.constant && entry.role.as_deref().unwrap_or("system") == "system"
        }));
        // CARD-1:角色卡层改为 metadata——不再冒充 system 层。模板是否真把
        // description/personality/scenario/mes_example 送进 system,取决于模板占位符;
        // 内容原样展示供用户对照,不在这里二次拼装成一条假 system。
        let mut card_text = format!(
            "角色名：{}\n角色描述：{}",
            character.chara_name, character.description
        );
        let raw = character.data_raw.as_ref();
        for (label, key) in [
            ("性格", "personality"),
            ("场景", "scenario"),
            ("对话示例", "mes_example"),
        ] {
            if let Some(value) = raw
                .and_then(|r| r.get(key))
                .and_then(|v| v.as_str())
                .filter(|v| !v.trim().is_empty())
            {
                card_text.push_str(&format!("\n{label}：{value}"));
            }
        }
        card_text.push_str(
            "\n（供 {{character_description}} / {{personality}} / {{scenario}} / {{mes_example_block}} 宏展开；是否进入 system 取决于模板）",
        );
        push_preview_layer(
            &mut layers,
            "character_card_metadata",
            "metadata",
            3,
            card_text,
        );
        let summary = preview_entries
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| {
                format!(
                    "[{}] kind={} role={} length={} hash={}",
                    entry.comment,
                    if entry.constant {
                        "constant"
                    } else {
                        "triggered"
                    },
                    entry
                        .role
                        .as_deref()
                        .unwrap_or(if entry.constant { "system" } else { "user" }),
                    entry.content.chars().count(),
                    stable_history_hash(&entry.content),
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        push_preview_layer(&mut layers, "world_book", "metadata", 3, summary);
    }

    // 带角色卡上下文时以「确有常驻条目会被静默丢弃」为准,避免在全激发卡上报无信号的警;
    // 裸预览(设置页不选角色)无从判定条目集合,保守告警。
    if template_missing_world_info && constant_system_entry.unwrap_or(true) {
        warnings.push("template_missing_world_info");
    }

    if let Some(session_id) = query.session_id.as_deref() {
        // 历史摘要读取(同步 SQLite)挪进阻塞线程池(DB 并发改造)
        let sessions = state.sessions.clone();
        let sid = session_id.to_string();
        let history = state
            .db_call(move || sessions.get_messages(&sid))
            .await
            .unwrap_or_default();
        let summary = history
            .iter()
            .map(|message| {
                format!(
                    "role={} length={} hash={}",
                    message.role,
                    message.content.chars().count(),
                    stable_history_hash(&message.content)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        push_preview_layer(&mut layers, "history_summary", "metadata", 2, summary);
    }

    let note = "历史仅显示角色、长度与哈希。预览省略聊天正文和连接密钥。宏在发送时展开，工具说明按需追加。反思提示词用于单独检查。反思未通过且停止重试后才可能加入补充建议，常规预览不计入这些内容。";
    Json(PromptPreviewResponse {
        ok: true,
        note,
        layers,
        warnings,
    })
    .into_response()
}
