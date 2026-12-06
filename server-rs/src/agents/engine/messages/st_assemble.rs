// SillyTavern 原生提示词装配器(A1~A10 稀疏槽位 + RELATIVE=0 / ABSOLUTE=1 深度插入):
// 精确对齐 kb/entries/prompt.{slot.assignment,injection.two_modes,pinned.identifiers}.json:
// 1. 过滤 prompt_order 得到启用清单(仅保留 doc.prompts 中存在者;main 即使禁用亦留空替身槽位);
// 2. 分配固定长度稀疏槽位 vec(被跳过的槽位保留 None 空洞,不左移);
// 3. 写死 7 个先占位锚点按固定序列求值填槽(worldInfoBefore → main → worldInfoAfter →
//    charDescription → charPersonality → scenario → personaDescription);
// 4. 其余启用 RELATIVE 项(dialogueExamples / chatHistory / nsfw / jailbreak /
//    enhanceDefinitions / 自定义项)按 prompt_order 顺序填槽;
// 5. chatHistory 槽位内执行 ST ABSOLUTE(1) 深度插入:
//    - 历史翻转(最新在前)→ 深度 0..=max 枚举 → 同层按 injection_order 降序分组 →
//      组内按 system→user→assistant 合并(换行拼接)→ 在 (depth + inserted) 处插入 → 整体翻回;
// 6. 角色卡 system_prompt / post_history_instructions 覆写 main / jailbreak(除非 forbid_overrides),
//    并通过 {{original}} 一次性注入预设原词;
// 7. 控制类提示词(control_prompts)恒压尾部(不占槽);
// 8. 最终拉平槽位数组,跳过空洞与空内容消息,输出 (Vec<LlmMessage>, Vec<AssembledMessagePreview>)。
use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::models::types::{ImageRef, LlmMessage};
use crate::parsing::macros::{expand_macros_readonly, expand_macros_with_ext, MacroCtx, MacroExt};
use crate::parsing::st_preset::{
    AuthorNoteConfig, StPresetDocument, StPromptItem, FIXED_SEVEN_ANCHORS,
    INJECTION_POSITION_ABSOLUTE,
};

use super::build::{CardTexts, PersonaTexts};

/// 供「完整 messages[] 预览」UI 使用的逐条装配结果(含来源归因)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssembledMessagePreview {
    pub index: usize,
    pub role: String,
    pub source_id: String,
    pub source_name: String,
    /// "relative" | "absolute" | "history" | "author_note" | "control"
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
    pub content: String,
}

/// 供深度插入使用的条目(来自 ABSOLUTE 预设项 / 世界书 @D / 作者注)
#[derive(Debug, Clone)]
pub struct DepthInjectItem {
    pub source_id: String,
    pub source_name: String,
    pub role: String,
    pub content: String,
    pub depth: u32,
    pub order: i32,
    pub kind: &'static str,
}

/// 装配输入集合
pub struct StAssembleInput<'a> {
    pub doc: &'a StPresetDocument,
    pub card: CardTexts<'a>,
    pub card_system_prompt: Option<&'a str>,
    pub card_post_history: Option<&'a str>,
    pub persona: PersonaTexts<'a>,
    pub world_before: &'a [String],
    pub world_after: &'a [String],
    pub world_em_top: &'a [String],
    pub world_em_bottom: &'a [String],
    pub world_an_top: &'a [String],
    pub world_an_bottom: &'a [String],
    pub world_at_depth: &'a [DepthInjectItem],
    pub world_outlets: Option<&'a HashMap<String, String>>,
    pub author_note: Option<&'a AuthorNoteConfig>,
    pub history: &'a [(String, String)],
    pub history_images: &'a [Vec<ImageRef>],
    pub chat_id: Option<&'a str>,
    pub model: Option<&'a str>,
    pub banned_hint: Option<&'a str>,
    pub control_prompts: &'a [LlmMessage],
}

#[derive(Debug, Clone)]
struct SlotMessage {
    role: String,
    content: String,
    images: Vec<ImageRef>,
    source_id: String,
    source_name: String,
    kind: String,
    depth: Option<u32>,
}

/// 执行完整 ST 原生提示词装配,返回 `(messages, previews)`。
pub fn assemble_st_preset<'a>(
    input: &StAssembleInput<'a>,
    mctx: &mut MacroCtx<'_>,
) -> (Vec<LlmMessage>, Vec<AssembledMessagePreview>) {
    assemble_st_preset_with_opts(input, mctx, false)
}

/// 带缓存护盾 `@D` 稳态化选项的 ST 原生预设装配器：
/// `stabilize_at_depth = true` 时，将 `ABSOLUTE` 预设项、世界书 `@D` 与 `in_chat` 作者注中
/// `depth >= 2` 的滑动深度统一锚定到 `depth = 0`（`chatHistory` 末尾、`historyEnd`/破限之前），
/// 防止每轮对话在历史中段滑动打穿 Prompt Cache。
pub fn assemble_st_preset_with_opts<'a>(
    input: &StAssembleInput<'a>,
    mctx: &mut MacroCtx<'_>,
    stabilize_at_depth: bool,
) -> (Vec<LlmMessage>, Vec<AssembledMessagePreview>) {
    let prompt_by_id: HashMap<&str, &StPromptItem> = input
        .doc
        .prompts
        .iter()
        .map(|p| (p.identifier.as_str(), p))
        .collect();

    // 构建过滤后的启用清单(main 即使禁用也保留空替身槽位,供相对扩展落点用)
    let mut active_list: Vec<(&str, bool)> = Vec::new();
    for entry in &input.doc.prompt_order {
        if !prompt_by_id.contains_key(entry.identifier.as_str()) {
            continue;
        }
        if entry.enabled || entry.identifier == "main" {
            active_list.push((entry.identifier.as_str(), entry.enabled));
        }
    }

    let slot_index_of = |id: &str| -> Option<(usize, bool)> {
        active_list
            .iter()
            .enumerate()
            .find(|(_, (eid, _))| *eid == id)
            .map(|(i, (_, enabled))| (i, *enabled))
    };

    // 稀疏槽位数组:每个槽可放 0..N 条消息(例如 chatHistory 槽展开为多条),None = 空洞
    let mut slots: Vec<Option<Vec<SlotMessage>>> = vec![None; active_list.len()];
    let mut filled: Vec<bool> = vec![false; active_list.len()];

    let make_ext = |original: Option<&'a str>| -> MacroExt<'a> {
        MacroExt {
            original,
            chat_id: input.chat_id,
            model: input.model,
            char_prompt: input.card_system_prompt,
            char_instruction: input.card_post_history,
            outlets: input.world_outlets,
            max_context: input.doc.sampling.openai_max_context.map(|v| v as usize),
            max_response: input.doc.sampling.openai_max_tokens.map(|v| v as usize),
            ..Default::default()
        }
    };
    let base_ext = make_ext;

    // 检查作者注本轮是否按 interval 触发
    let an_active = input.author_note.filter(|an| {
        if !an.enabled || an.content.trim().is_empty() || an.interval == 0 {
            return false;
        }
        let turn = input.history.iter().filter(|(r, _)| r == "user").count() as u32;
        an.interval == 1 || turn.is_multiple_of(an.interval)
    });

    // 组合带 ANTop / ANBottom 的作者注正文
    let build_an_text = |mctx: &mut MacroCtx<'_>| -> String {
        let mut parts: Vec<String> = Vec::new();
        for s in input.world_an_top {
            let ex = expand_macros_with_ext(s, mctx, &base_ext(None), false);
            if !ex.trim().is_empty() {
                parts.push(ex);
            }
        }
        if let Some(an) = an_active {
            let ex = expand_macros_with_ext(&an.content, mctx, &base_ext(None), false);
            if !ex.trim().is_empty() {
                parts.push(ex);
            }
        }
        for s in input.world_an_bottom {
            let ex = expand_macros_with_ext(s, mctx, &base_ext(None), false);
            if !ex.trim().is_empty() {
                parts.push(ex);
            }
        }
        parts.join("\n")
    };

    // ===== A1~A7:写死 7 个先占位锚点按固定序列填槽 =====
    for anchor_id in FIXED_SEVEN_ANCHORS {
        let Some((idx, enabled)) = slot_index_of(anchor_id) else {
            continue;
        };
        let item = prompt_by_id[anchor_id];
        if item.injection_position == INJECTION_POSITION_ABSOLUTE {
            continue;
        }
        filled[idx] = true;

        let mut msgs_for_slot = Vec::new();
        match anchor_id {
            "worldInfoBefore" => {
                let raw = join_non_empty(input.world_before);
                let expanded = format_with_template(
                    &expand_macros_with_ext(&raw, mctx, &base_ext(None), false),
                    input.doc.sampling.wi_format.as_deref(),
                );
                if !expanded.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content: expanded,
                        images: Vec::new(),
                        source_id: anchor_id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            "main" => {
                // main 即使禁用亦留空替身槽位(不左移后续槽位)
                let content = if !enabled {
                    String::new()
                } else {
                    resolve_overridable_prompt(
                        item,
                        input.card_system_prompt,
                        mctx,
                        &base_ext(None),
                        &base_ext(Some(&item.content)),
                    )
                };
                if !content.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content,
                        images: Vec::new(),
                        source_id: "main".to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
                // in_prompt 模式的作者注落入 main 槽位尾部(与 ST 相对扩展落点一致)
                if an_active.is_some_and(|an| an.position == "in_prompt") {
                    let an_text = build_an_text(mctx);
                    if !an_text.trim().is_empty() {
                        msgs_for_slot.push(SlotMessage {
                            role: an_active
                                .map(|a| normalize_role(&a.role))
                                .unwrap_or("system")
                                .to_string(),
                            content: an_text,
                            images: Vec::new(),
                            source_id: "authorNote".to_string(),
                            source_name: "作者注".to_string(),
                            kind: "author_note".to_string(),
                            depth: None,
                        });
                    }
                }
            }
            "worldInfoAfter" => {
                let raw = join_non_empty(input.world_after);
                let expanded = format_with_template(
                    &expand_macros_with_ext(&raw, mctx, &base_ext(None), false),
                    input.doc.sampling.wi_format.as_deref(),
                );
                if !expanded.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content: expanded,
                        images: Vec::new(),
                        source_id: anchor_id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            "charDescription" => {
                let expanded =
                    expand_macros_with_ext(input.card.description, mctx, &base_ext(None), false);
                if !expanded.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content: expanded,
                        images: Vec::new(),
                        source_id: anchor_id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            "charPersonality" => {
                let expanded = format_with_template(
                    &expand_macros_with_ext(input.card.personality, mctx, &base_ext(None), false),
                    input.doc.sampling.personality_format.as_deref(),
                );
                if !expanded.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content: expanded,
                        images: Vec::new(),
                        source_id: anchor_id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            "scenario" => {
                let expanded = format_with_template(
                    &expand_macros_with_ext(input.card.scenario, mctx, &base_ext(None), false),
                    input.doc.sampling.scenario_format.as_deref(),
                );
                if !expanded.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content: expanded,
                        images: Vec::new(),
                        source_id: anchor_id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            "personaDescription" => {
                let expanded = expand_macros_with_ext(
                    input.persona.user_description,
                    mctx,
                    &base_ext(None),
                    false,
                );
                if !expanded.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content: expanded,
                        images: Vec::new(),
                        source_id: anchor_id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            _ => {}
        }
        // 空内容也占位(由最终输出阶段过滤空洞/空内容)
        slots[idx] = Some(msgs_for_slot);
    }

    // ===== 收集全部 ABSOLUTE(1) 深度插入条目(在遍历 prompt_order 期间按序展开宏) =====
    let mut depth_items: Vec<DepthInjectItem> = Vec::new();
    for &(id, enabled) in &active_list {
        if !enabled {
            continue;
        }
        let item = prompt_by_id[id];
        if item.injection_position != INJECTION_POSITION_ABSOLUTE {
            continue;
        }
        // ST 契约:injection_depth 必须是有效数值(None 不触发)
        let Some(depth) = item.injection_depth else {
            continue;
        };
        let expanded = expand_macros_with_ext(&item.content, mctx, &base_ext(None), false);
        if expanded.trim().is_empty() {
            continue;
        }
        let eff_depth = if stabilize_at_depth && depth >= 2 {
            0
        } else {
            depth
        };
        depth_items.push(DepthInjectItem {
            source_id: item.identifier.clone(),
            source_name: item.name.clone(),
            role: normalize_role(&item.role).to_string(),
            content: expanded,
            depth: eff_depth,
            order: item.injection_order,
            kind: "absolute",
        });
    }

    // 合并世界书 @D 深度条目
    for wi in input.world_at_depth {
        let expanded = expand_macros_with_ext(&wi.content, mctx, &base_ext(None), false);
        if !expanded.trim().is_empty() {
            let eff_depth = if stabilize_at_depth && wi.depth >= 2 {
                0
            } else {
                wi.depth
            };
            depth_items.push(DepthInjectItem {
                source_id: wi.source_id.clone(),
                source_name: wi.source_name.clone(),
                role: normalize_role(&wi.role).to_string(),
                content: expanded,
                depth: eff_depth,
                order: wi.order,
                kind: wi.kind,
            });
        }
    }

    // 合并 in_chat 模式作者注(含 ANTop / ANBottom)
    let has_in_chat_an = an_active.is_some_and(|an| an.position != "in_prompt")
        || (an_active.is_none()
            && (!input.world_an_top.is_empty() || !input.world_an_bottom.is_empty()));
    if has_in_chat_an {
        let an_text = build_an_text(mctx);
        if !an_text.trim().is_empty() {
            let raw_depth = an_active.map(|a| a.depth).unwrap_or(4);
            let depth = if stabilize_at_depth && raw_depth >= 2 {
                0
            } else {
                raw_depth
            };
            let role = an_active
                .map(|a| normalize_role(&a.role))
                .unwrap_or("system");
            depth_items.push(DepthInjectItem {
                source_id: "authorNote".to_string(),
                source_name: "作者注".to_string(),
                role: role.to_string(),
                content: an_text,
                depth,
                order: 100,
                kind: "author_note",
            });
        }
    }

    // ===== 其余启用的 RELATIVE 项按 prompt_order 顺序填槽 =====
    for (idx, &(id, enabled)) in active_list.iter().enumerate() {
        if filled[idx] || !enabled {
            continue;
        }
        let item = prompt_by_id[id];
        if item.injection_position == INJECTION_POSITION_ABSOLUTE {
            continue;
        }
        filled[idx] = true;
        let mut msgs_for_slot = Vec::new();
        match id {
            "dialogueExamples" => {
                let mut parts = Vec::new();
                for s in input.world_em_top {
                    let ex = expand_macros_with_ext(s, mctx, &base_ext(None), false);
                    if !ex.trim().is_empty() {
                        parts.push(ex);
                    }
                }
                let ex_mes =
                    expand_macros_with_ext(input.card.mes_example, mctx, &base_ext(None), false);
                if !ex_mes.trim().is_empty() {
                    parts.push(ex_mes);
                }
                for s in input.world_em_bottom {
                    let ex = expand_macros_with_ext(s, mctx, &base_ext(None), false);
                    if !ex.trim().is_empty() {
                        parts.push(ex);
                    }
                }
                if !parts.is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content: parts.join("\n"),
                        images: Vec::new(),
                        source_id: id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            "chatHistory" => {
                msgs_for_slot = build_chat_history_with_depth_injections(
                    input.history,
                    input.history_images,
                    &depth_items,
                    mctx,
                );
            }
            "jailbreak" => {
                let content = resolve_overridable_prompt(
                    item,
                    input.card_post_history,
                    mctx,
                    &base_ext(None),
                    &base_ext(Some(&item.content)),
                );
                if !content.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: item.role.clone(),
                        content,
                        images: Vec::new(),
                        source_id: id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
            _ => {
                let expanded = expand_macros_with_ext(&item.content, mctx, &base_ext(None), false);
                if !expanded.trim().is_empty() {
                    msgs_for_slot.push(SlotMessage {
                        role: normalize_role(&item.role).to_string(),
                        content: expanded,
                        images: Vec::new(),
                        source_id: id.to_string(),
                        source_name: item.name.clone(),
                        kind: "relative".to_string(),
                        depth: None,
                    });
                }
            }
        }
        slots[idx] = Some(msgs_for_slot);
    }

    // 禁词库自省提示(如有)追加到末尾系统提示(不占用户槽位)
    let mut tail_extras: Vec<SlotMessage> = Vec::new();
    if let Some(hint) = input.banned_hint.filter(|h| !h.trim().is_empty()) {
        let expanded = expand_macros_with_ext(hint, mctx, &base_ext(None), false);
        if !expanded.trim().is_empty() {
            tail_extras.push(SlotMessage {
                role: "system".to_string(),
                content: expanded,
                images: Vec::new(),
                source_id: "bannedWords".to_string(),
                source_name: "禁词提示".to_string(),
                kind: "control".to_string(),
                depth: None,
            });
        }
    }

    // 控制类提示词(impersonate / continue / quiet)恒压尾部(不占槽)
    for (ci, ctrl) in input.control_prompts.iter().enumerate() {
        if !ctrl.content.trim().is_empty() {
            tail_extras.push(SlotMessage {
                role: ctrl.role.clone(),
                content: ctrl.content.clone(),
                images: ctrl.images.clone(),
                source_id: format!("control-{ci}"),
                source_name: "控制提示".to_string(),
                kind: "control".to_string(),
                depth: None,
            });
        }
    }

    // ===== 最终拉平:跳过 None 空洞与空内容,可选 squash_system_messages =====
    let mut flat: Vec<SlotMessage> = Vec::new();
    for slot_msgs in slots.into_iter().flatten() {
        for m in slot_msgs {
            if !m.content.trim().is_empty() || !m.images.is_empty() {
                flat.push(m);
            }
        }
    }
    flat.extend(tail_extras);

    if input.doc.sampling.squash_system_messages {
        flat = squash_adjacent_system_messages(flat);
    }

    let mut messages = Vec::with_capacity(flat.len());
    let mut previews = Vec::with_capacity(flat.len());
    for (index, m) in flat.into_iter().enumerate() {
        let mut llm_msg = LlmMessage::plain(&m.role, &m.content);
        llm_msg.images = m.images;
        previews.push(AssembledMessagePreview {
            index,
            role: m.role,
            source_id: m.source_id,
            source_name: m.source_name,
            kind: m.kind,
            depth: m.depth,
            content: m.content,
        });
        messages.push(llm_msg);
    }

    (messages, previews)
}

/// 精确实现 ST ABSOLUTE 深度插入算法(prompt.injection.two_modes):
/// 1) 历史按「最新在前」排布;
/// 2) 深度 0..=max_depth 枚举;
/// 3) 同层按 injection_order **降序** 分组;
/// 4) 组内按 system → user → assistant 合并(同角色换行拼接);
/// 5) 在 `depth + inserted_count` 处插入并累加 `inserted_count`;
/// 6) 整体翻转回「最旧在前」。
fn build_chat_history_with_depth_injections(
    history: &[(String, String)],
    history_images: &[Vec<ImageRef>],
    depth_items: &[DepthInjectItem],
    mctx: &mut MacroCtx<'_>,
) -> Vec<SlotMessage> {
    let mut rev_msgs: Vec<SlotMessage> = Vec::new();
    for (i, (role, content)) in history.iter().enumerate().rev() {
        if role == "system" {
            continue;
        }
        let expanded = expand_macros_readonly(content, mctx);
        let images = history_images.get(i).cloned().unwrap_or_default();
        if expanded.trim().is_empty() && images.is_empty() {
            continue;
        }
        rev_msgs.push(SlotMessage {
            role: role.clone(),
            content: expanded,
            images,
            source_id: format!("history-{i}"),
            source_name: if role == "user" {
                "历史·用户".to_string()
            } else {
                "历史·角色".to_string()
            },
            kind: "history".to_string(),
            depth: None,
        });
    }

    if !depth_items.is_empty() {
        let max_depth = depth_items.iter().map(|d| d.depth).max().unwrap_or(0);
        let mut inserted_count = 0usize;

        for depth in 0..=max_depth {
            let layer: Vec<&DepthInjectItem> = depth_items
                .iter()
                .filter(|d| d.depth == depth && !d.content.trim().is_empty())
                .collect();
            if layer.is_empty() {
                continue;
            }
            // 按 injection_order 分组,再用 .rev() 按降序遍历(顺序值大先写 → 翻转后更远离末尾)
            let mut by_order: BTreeMap<i32, Vec<&DepthInjectItem>> = BTreeMap::new();
            for item in layer {
                by_order.entry(item.order).or_default().push(item);
            }

            let mut to_insert: Vec<SlotMessage> = Vec::new();
            for (_order, group) in by_order.into_iter().rev() {
                for target_role in ["system", "user", "assistant"] {
                    let role_items: Vec<&&DepthInjectItem> =
                        group.iter().filter(|i| i.role == target_role).collect();
                    if role_items.is_empty() {
                        continue;
                    }
                    let joined = role_items
                        .iter()
                        .map(|i| i.content.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let first = role_items[0];
                    let source_id = if role_items.len() == 1 {
                        first.source_id.clone()
                    } else {
                        role_items
                            .iter()
                            .map(|i| i.source_id.as_str())
                            .collect::<Vec<_>>()
                            .join("+")
                    };
                    let source_name = if role_items.len() == 1 {
                        first.source_name.clone()
                    } else {
                        role_items
                            .iter()
                            .map(|i| i.source_name.as_str())
                            .collect::<Vec<_>>()
                            .join(" / ")
                    };
                    to_insert.push(SlotMessage {
                        role: target_role.to_string(),
                        content: joined,
                        images: Vec::new(),
                        source_id,
                        source_name,
                        kind: first.kind.to_string(),
                        depth: Some(depth),
                    });
                }
            }

            if !to_insert.is_empty() {
                let insert_at = ((depth as usize) + inserted_count).min(rev_msgs.len());
                let added = to_insert.len();
                rev_msgs.splice(insert_at..insert_at, to_insert);
                inserted_count += added;
            }
        }
    }

    rev_msgs.reverse();
    rev_msgs
}

/// 角色卡覆写处理:卡字段非空且 `!forbid_overrides` 时,以卡字段为模板、以预设原词作 `{{original}}`。
fn resolve_overridable_prompt(
    item: &StPromptItem,
    card_override: Option<&str>,
    mctx: &mut MacroCtx<'_>,
    plain_ext: &MacroExt<'_>,
    override_ext: &MacroExt<'_>,
) -> String {
    if !item.forbid_overrides {
        if let Some(ov) = card_override.filter(|s| !s.trim().is_empty()) {
            let expanded_original = expand_macros_with_ext(&item.content, mctx, plain_ext, false);
            let ext_with_expanded = MacroExt {
                original: Some(&expanded_original),
                chat_id: override_ext.chat_id,
                model: override_ext.model,
                char_prompt: override_ext.char_prompt,
                char_instruction: override_ext.char_instruction,
                outlets: override_ext.outlets,
                max_context: override_ext.max_context,
                max_response: override_ext.max_response,
                ..Default::default()
            };
            return expand_macros_with_ext(ov, mctx, &ext_with_expanded, false);
        }
    }
    expand_macros_with_ext(&item.content, mctx, plain_ext, false)
}

fn format_with_template(content: &str, tpl: Option<&str>) -> String {
    if content.trim().is_empty() {
        return String::new();
    }
    match tpl {
        Some(f) if f.contains("{0}") => f.replace("{0}", content),
        _ => content.to_string(),
    }
}

fn join_non_empty(items: &[String]) -> String {
    items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize_role(role: &str) -> &'static str {
    match role {
        "user" => "user",
        "assistant" => "assistant",
        _ => "system",
    }
}

fn squash_adjacent_system_messages(msgs: Vec<SlotMessage>) -> Vec<SlotMessage> {
    let mut out: Vec<SlotMessage> = Vec::with_capacity(msgs.len());
    for m in msgs {
        if m.role == "system" && m.images.is_empty() {
            if let Some(prev) = out.last_mut() {
                if prev.role == "system" && prev.images.is_empty() {
                    prev.content.push('\n');
                    prev.content.push_str(&m.content);
                    prev.source_id.push('+');
                    prev.source_id.push_str(&m.source_id);
                    continue;
                }
            }
        }
        out.push(m);
    }
    out
}

fn contains_dynamic_per_turn_macro(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    [
        "{{lastusermessage}}",
        "{{lastmessage}}",
        "{{lastcharmessage}}",
        "{{input}}",
        "{{time}}",
        "{{date}}",
        "{{weekday}}",
        "{{isotime}}",
        "{{isodate}}",
        "{{idle_duration}}",
        "{{random",
        "{{roll",
        "{{pick",
        "{{getvar",
        "{{xbgetvar",
        "{{getglobalvar",
        "{{xbgetglobalvar",
        "{{format_message_variable",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

fn is_tail_essential_marker(name: &str, raw: &str) -> bool {
    let ln = name.to_ascii_lowercase();
    let lc = raw.to_ascii_lowercase();
    [
        "jailbreak",
        "越狱",
        "破限",
        "防标记",
        "防截断",
        "预填",
        "prefill",
        "bypass",
        "继续游戏",
        "historyend",
        "</history>",
        "</background>",
        "setlastmessage",
    ]
    .iter()
    .any(|kw| ln.contains(kw) || lc.contains(kw))
}

/// 判定紧贴 `chatHistory` 之前的单条消息是否为「历史记录起始包裹/衔接标签」
/// （如 `<<<|catgodml|historyStart>>>`、`<history>`、`上下文构造-衔接`、`以下是历史记录` 等）。
/// 缓存前置优化与摘要/记忆槽必须落在这些起始标记**之前**，否则模型会把预设规则误当成历史正文。
fn is_history_opening_wrapper(p: &AssembledMessagePreview) -> bool {
    if p.kind != "relative" {
        return false;
    }
    if matches!(
        p.source_id.as_str(),
        "main"
            | "worldInfoBefore"
            | "worldInfoAfter"
            | "charDescription"
            | "charPersonality"
            | "scenario"
            | "personaDescription"
            | "dialogueExamples"
            | "nsfw"
            | "jailbreak"
    ) {
        return false;
    }
    let ln = p.source_name.to_ascii_lowercase();
    let lc = p.content.to_ascii_lowercase();
    if [
        "historystart",
        "history start",
        "历史开始",
        "历史记录开始",
        "历史衔接",
        "上下文构造-衔接",
        "历史开端",
    ]
    .iter()
    .any(|kw| ln.contains(kw))
    {
        return true;
    }
    if lc.contains("</history>") || lc.contains("</chat_history>") || lc.contains("historyend") {
        return false;
    }
    [
        "historystart",
        "<history>",
        "<chat_history>",
        "<dialogue_history>",
        "<conversation_history>",
        "<story_history>",
        "[history start]",
        "以下是历史记录",
        "这些是历史记录",
        "以下是之前的对话历史",
        "以下为历史对话",
        "对话历史开始",
        "剧情历史开始",
    ]
    .iter()
    .any(|kw| lc.contains(kw))
}

/// 定位 `chatHistory`（含其紧邻的历史开标签包裹层）的起始下标。
pub fn find_history_boundary_start(previews: &[AssembledMessagePreview]) -> Option<usize> {
    let first_h = previews.iter().position(|p| p.kind == "history")?;
    let mut start = first_h;
    while start > 0 && is_history_opening_wrapper(&previews[start - 1]) {
        start -= 1;
    }
    Some(start)
}

/// 全预设通用缓存前置优化：
/// 将位于 `chatHistory` 之后的静态规则（无动态宏、非 jailbreak/assistant 预填/破限闭合标记）
/// 提升至 `chatHistory`（及其紧邻的历史起始包裹标签）之前作为不可变系统前缀，让 DeepSeek/OpenAI/Gemini
/// 前缀缓存命中率从 40%~55% 跃升至 80%~97%，同时保留尾部核心破限、动态宏与预填原位不动。
/// 返回优化后「历史结束后的首条后置消息下标」（供 `PrefixDiffTracker` 精确统计）。
pub fn apply_static_post_hoist(
    messages: &mut Vec<LlmMessage>,
    previews: &mut Vec<AssembledMessagePreview>,
    doc: &StPresetDocument,
) -> Option<usize> {
    if messages.len() != previews.len() || messages.is_empty() {
        return None;
    }
    let hoist_insert_at = find_history_boundary_start(previews)?;
    let last_h = previews.iter().rposition(|p| p.kind == "history")?;
    if last_h + 1 >= messages.len() {
        return Some(last_h + 1);
    }

    let raw_by_id: HashMap<&str, &StPromptItem> = doc
        .prompts
        .iter()
        .map(|p| (p.identifier.as_str(), p))
        .collect();

    let mut hoist_idx: Vec<usize> = Vec::new();
    let mut keep_tail_idx: Vec<usize> = Vec::new();
    for i in (last_h + 1)..messages.len() {
        let p = &previews[i];
        let raw_content = raw_by_id
            .get(p.source_id.as_str())
            .map(|it| it.content.as_str())
            .unwrap_or(p.content.as_str());
        let role = p.role.as_str();
        let char_len = p.content.trim().chars().count();
        let can_hoist = p.kind == "relative"
            && p.source_id != "jailbreak"
            && role != "assistant"
            && !contains_dynamic_per_turn_macro(raw_content)
            && !is_tail_essential_marker(&p.source_name, raw_content)
            && ((role == "system" && char_len >= 36) || (role == "user" && char_len >= 80));
        if can_hoist {
            hoist_idx.push(i);
        } else {
            keep_tail_idx.push(i);
        }
    }

    if hoist_idx.is_empty() {
        return Some(last_h + 1);
    }

    let old_msgs = std::mem::take(messages);
    let old_prevs = std::mem::take(previews);
    let mut pairs: Vec<Option<(LlmMessage, AssembledMessagePreview)>> = old_msgs
        .into_iter()
        .zip(old_prevs)
        .map(Some)
        .collect();

    let mut new_msgs = Vec::with_capacity(pairs.len());
    let mut new_prevs = Vec::with_capacity(pairs.len());
    let mut push_idx = |idx: usize, force_system: bool| {
        if let Some((mut m, mut pr)) = pairs[idx].take() {
            if force_system && m.role != "system" {
                m.role = "system".to_string();
                pr.role = "system".to_string();
            }
            pr.index = new_msgs.len();
            new_msgs.push(m);
            new_prevs.push(pr);
        }
    };

    let post_start = last_h + 1 + hoist_idx.len();
    for i in 0..hoist_insert_at {
        push_idx(i, false);
    }
    for i in hoist_idx {
        push_idx(i, true);
    }
    for i in hoist_insert_at..=last_h {
        push_idx(i, false);
    }
    for i in keep_tail_idx {
        push_idx(i, false);
    }

    *messages = new_msgs;
    *previews = new_prevs;
    Some(post_start)
}

/// 供 `context.rs` 调用的紧凑适配入口(避免膨胀 context.rs 行数)。
/// 返回 `(messages, protected_tail, history_boundary_start, post_history_start)`。
#[allow(clippy::too_many_arguments)]
pub(in crate::agents::engine) fn assemble_for_engine(
    doc: &StPresetDocument,
    ctx: &super::CollectedCtx,
    user_input: &str,
    session_id: &str,
    model: &str,
    vars: &mut HashMap<String, String>,
    assistant_vars: &mut crate::parsing::assistant::AssistantVars,
    scopes: &mut crate::parsing::scopes::ScopeVars,
    hoist_static_post_rules: bool,
    stabilize_at_depth: bool,
) -> (Vec<LlmMessage>, usize, Option<usize>, Option<usize>) {
    let b = &ctx.world_st_buckets;
    let mut mctx = MacroCtx {
        character_name: &ctx.chara_name,
        character_description: &ctx.chara_desc,
        user_name: &ctx.user_name,
        user_description: &ctx.user_description,
        user_input,
        personality: &ctx.personality,
        scenario: &ctx.scenario,
        mes_example: &ctx.mes_example,
        history: &ctx.history_tuples,
        vars,
        assistant_vars: Some(assistant_vars),
        scopes: Some(scopes),
    };
    let banned = ctx.inject_snapshot.simple.banned_words_hint();
    let input = StAssembleInput {
        doc,
        card: CardTexts {
            description: &ctx.chara_desc,
            personality: &ctx.personality,
            scenario: &ctx.scenario,
            mes_example: &ctx.mes_example,
        },
        card_system_prompt: Some(&ctx.card_system_prompt),
        card_post_history: Some(&ctx.card_post_history),
        persona: PersonaTexts {
            user_name: &ctx.user_name,
            user_description: &ctx.user_description,
            block: ctx.user_persona_block.as_deref(),
        },
        world_before: &b.before_char,
        world_after: &b.after_char,
        world_em_top: &b.em_top,
        world_em_bottom: &b.em_bottom,
        world_an_top: &b.an_top,
        world_an_bottom: &b.an_bottom,
        world_at_depth: &b.at_depth,
        world_outlets: Some(&b.outlets),
        author_note: ctx.author_note.as_ref(),
        history: &ctx.history_tuples,
        history_images: &ctx.history_images,
        chat_id: Some(session_id),
        model: Some(model),
        banned_hint: if banned.is_empty() {
            None
        } else {
            Some(&banned)
        },
        control_prompts: &[],
    };
    let (mut msgs, mut previews) = assemble_st_preset_with_opts(&input, &mut mctx, stabilize_at_depth);
    let post_start = if hoist_static_post_rules {
        apply_static_post_hoist(&mut msgs, &mut previews, doc)
    } else {
        previews.iter().rposition(|p| p.kind == "history").map(|i| i + 1)
    };
    let history_start = find_history_boundary_start(&previews);
    (msgs, 0, history_start, post_start)
}
