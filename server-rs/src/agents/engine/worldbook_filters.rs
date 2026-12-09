// 世界书 Phase 5 过滤与额外扫描字段辅助(自 worldbook.rs 拆出以遵守 check-file-size 上限):
//   - extra scan fields (match_persona_description / match_character_description /
//     match_character_personality / match_character_depth_prompt / match_scenario / match_creator_notes)
//   - characterFilter (names + tags + isExclude)
//   - triggers (normal / continue / swipe / regenerate / quiet)
//   - multi-group comma-separated group registration
//   - MVU stage tag & dynamic content predicates
use std::collections::HashSet;

use crate::parsing::assistant::RenderCtx;
use crate::parsing::world_book::WorldEntry;

/// 额外扫描字段上下文(对齐 ST `WorldInfoBuffer.#globalScanData`)
#[derive(Debug, Default, Clone)]
pub(crate) struct WorldExtraScanFields<'a> {
    pub persona_description: &'a str,
    pub character_description: &'a str,
    pub character_personality: &'a str,
    pub character_depth_prompt: &'a str,
    pub scenario: &'a str,
    pub creator_notes: &'a str,
    /// `should_scan = true` 的动态注入提示词文本(随消息池一并扫描)
    pub injected_scan_texts: Vec<String>,
}

/// 角色过滤上下文(对齐 ST `characterFilter`: names + tags + isExclude)
#[derive(Debug, Default, Clone)]
pub(crate) struct WorldCharacterFilterCtx<'a> {
    pub character_id: &'a str,
    pub character_name: &'a str,
    pub character_avatar: &'a str,
    pub character_tags: Vec<String>,
}

/// 判定世界书条目 comment 是否含 `[mvu_update]` 标签(大小写不敏感,对齐 MagVarUpdate `UPDATE_REGEX`)。
pub(crate) fn is_mvu_update_entry(comment: &str) -> bool {
    comment.to_ascii_lowercase().contains("[mvu_update]")
}

/// 判定世界书条目 comment 是否含 `[mvu_plot]` 标签(大小写不敏感,对齐 MagVarUpdate `PLOT_REGEX`)。
pub(crate) fn is_mvu_plot_entry(comment: &str) -> bool {
    comment.to_ascii_lowercase().contains("[mvu_plot]")
}

/// 按 MVU 请求阶段判定是否排除世界书条目(对齐 MagVarUpdate `filter_entries.ts:126-133`):
/// - 常规剧情装配(`is_extra_analysis = false`):排除仅含 `[mvu_update]` 且不含 `[mvu_plot]` 的条目;
/// - 额外变量分析(`is_extra_analysis = true`):排除仅含 `[mvu_plot]` 且不含 `[mvu_update]` 的条目;
/// - 同时含两个标签或均不含标签的条目(含 `[InitVar]`)不受本规则排除。
pub(crate) fn should_exclude_mvu_stage_entry(comment: &str, is_extra_analysis: bool) -> bool {
    let is_update = is_mvu_update_entry(comment);
    let is_plot = is_mvu_plot_entry(comment);
    if is_extra_analysis {
        is_plot && !is_update
    } else {
        is_update && !is_plot
    }
}

/// 判定世界书条目原文是否含每轮动态宏或 EJS 模板脚本（此类条目不可提到静态前缀，只能留在尾部）。
pub(crate) fn world_entry_has_dynamic_content(raw: &str) -> bool {
    if raw.contains("<%") {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    [
        "{{getvar",
        "{{xbgetvar",
        "{{getglobalvar",
        "{{xbgetglobalvar",
        "{{format_message_variable",
        "{{lastusermessage",
        "{{lastmessage",
        "{{lastcharmessage",
        "{{input",
        "{{time}}",
        "{{date}}",
        "{{weekday}}",
        "{{isotime}}",
        "{{isodate}}",
        "{{idle_duration}}",
        "{{idleduration}}",
        "{{random",
        "{{roll",
        "{{pick",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

/// 判定条目是否满足 `triggers` 生成类型过滤(对齐 ST `world-info.js:4807`):
/// - 空 `triggers` 列表允许所有生成类型;
/// - 非空列表仅当当前 `generation_type`(默认 `"normal"`)在列表中(大小写不敏感)时通过。
pub(crate) fn entry_passes_triggers(e: &WorldEntry, generation_type: Option<&str>) -> bool {
    if e.st.triggers.is_empty() {
        return true;
    }
    let current = generation_type
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("normal");
    e.st.triggers
        .iter()
        .any(|t| t.eq_ignore_ascii_case(current))
}

/// 剥离常见图片扩展名(如 ST characterFilter.names 存 `"Alice.png"` 时也能匹配 `"Alice"`)
fn strip_avatar_ext(s: &str) -> &str {
    let lower = s.to_ascii_lowercase();
    for ext in [".png", ".webp", ".jpg", ".jpeg", ".gif", ".json"] {
        if lower.ends_with(ext) && s.len() > ext.len() {
            return &s[..s.len() - ext.len()];
        }
    }
    s
}

/// 判定条目是否满足 `characterFilter` 角色/标签过滤(对齐 ST `world-info.js:4816-4843`):
/// - `names` 非空时比对当前角色的 id / name / avatar(及其去扩展名/文件名基名);
///   `is_exclude=true` 命中即跳过,`is_exclude=false` 未命中即跳过;
/// - `tags` 非空时比对当前角色的标签集合(大小写不敏感),同理按 `is_exclude` 裁决。
pub(crate) fn entry_passes_character_filter(
    e: &WorldEntry,
    cf_ctx: &WorldCharacterFilterCtx<'_>,
    render_ctx: &RenderCtx<'_>,
) -> bool {
    let Some(ref cf) = e.st.character_filter else {
        return true;
    };
    if !cf.names.is_empty() {
        let mut candidates: Vec<String> = Vec::new();
        let push_clean = |list: &mut Vec<String>, s: &str| {
            let t = s.trim();
            if !t.is_empty() {
                list.push(t.to_string());
                let base = t.rsplit(['/', '\\']).next().unwrap_or(t);
                if base != t && !base.is_empty() {
                    list.push(base.to_string());
                }
                let stem = strip_avatar_ext(base);
                if stem != base && !stem.is_empty() {
                    list.push(stem.to_string());
                }
            }
        };
        push_clean(&mut candidates, cf_ctx.character_id);
        push_clean(&mut candidates, cf_ctx.character_name);
        push_clean(&mut candidates, cf_ctx.character_avatar);
        if let Some(c) = render_ctx.data.character {
            push_clean(&mut candidates, &c.name);
            if let Some(av) = c.avatar_url.as_deref() {
                push_clean(&mut candidates, av);
            }
        }
        let name_included = cf.names.iter().any(|n| {
            let nt = n.trim();
            let n_stem = strip_avatar_ext(nt.rsplit(['/', '\\']).next().unwrap_or(nt));
            candidates.iter().any(|c| {
                c.eq_ignore_ascii_case(nt) || (!n_stem.is_empty() && c.eq_ignore_ascii_case(n_stem))
            })
        });
        let filtered = if cf.is_exclude {
            name_included
        } else {
            !name_included
        };
        if filtered {
            return false;
        }
    }
    if !cf.tags.is_empty() {
        let tag_included = cf_ctx.character_tags.iter().any(|t| {
            cf.tags
                .iter()
                .any(|want| t.trim().eq_ignore_ascii_case(want.trim()))
        });
        let filtered = if cf.is_exclude {
            tag_included
        } else {
            !tag_included
        };
        if filtered {
            return false;
        }
    }
    true
}

/// 收集条目启用的额外扫描字段文本(对齐 ST `WorldInfoBuffer.get()` lines 299-316):
/// 仅当条目开启对应 `match_*` 开关且上下文存在非空值时追加,外加 `should_scan` 注入文本。
pub(crate) fn collect_extra_scan_texts(
    e: &WorldEntry,
    extra: &WorldExtraScanFields<'_>,
    render_ctx: &RenderCtx<'_>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_non_empty = |s: &str| {
        if !s.trim().is_empty() {
            out.push(s.to_string());
        }
    };
    if e.st.match_persona_description {
        push_non_empty(extra.persona_description);
    }
    if e.st.match_character_description {
        let desc = if !extra.character_description.trim().is_empty() {
            extra.character_description
        } else {
            render_ctx
                .data
                .character
                .map(|c| c.description.as_str())
                .unwrap_or("")
        };
        push_non_empty(desc);
    }
    if e.st.match_character_personality {
        let pers = if !extra.character_personality.trim().is_empty() {
            extra.character_personality
        } else {
            render_ctx
                .data
                .character
                .map(|c| c.personality.as_str())
                .unwrap_or("")
        };
        push_non_empty(pers);
    }
    if e.st.match_character_depth_prompt {
        push_non_empty(extra.character_depth_prompt);
    }
    if e.st.match_scenario {
        let scen = if !extra.scenario.trim().is_empty() {
            extra.scenario
        } else {
            render_ctx
                .data
                .character
                .map(|c| c.scenario.as_str())
                .unwrap_or("")
        };
        push_non_empty(scen);
    }
    if e.st.match_creator_notes {
        push_non_empty(extra.creator_notes);
    }
    for s in &extra.injected_scan_texts {
        push_non_empty(s);
    }
    out
}

/// 将逗号分隔的包含组名逐个写入 `already_activated_groups`(修复 `"groupA, groupB"` 整体键失配)
pub(crate) fn insert_activated_groups(set: &mut HashSet<String>, raw_group: &str) {
    for g in super::worldbook_group::split_groups(raw_group) {
        set.insert(g);
    }
}

/// Phase 5 宏与世界书共享元数据(头像路径、角色深度提示、创作者注、备用开场、标签、滑动版本、空闲时长等)
#[derive(Debug, Default, Clone)]
pub(crate) struct CollectedMacroMeta {
    pub user_avatar_path: String,
    pub char_avatar_path: String,
    pub char_depth_prompt: String,
    pub char_creator_notes: String,
    pub char_first_message: String,
    pub alternate_greetings: Vec<String>,
    pub character_tags: Vec<String>,
    pub last_generation_type: String,
    pub idle_duration: String,
    pub last_swipe_id: Option<usize>,
    pub current_swipe_id: Option<usize>,
    pub first_displayed_message_id: Option<usize>,
}

impl CollectedMacroMeta {
    pub(crate) fn extract(
        character: Option<&crate::models::types::CharacterRecord>,
        history: &[crate::models::types::MessageRecord],
        projected_len: usize,
        generation_type: &str,
    ) -> Self {
        let mut meta = Self {
            last_generation_type: generation_type.to_string(),
            first_displayed_message_id: Some(history.len().saturating_sub(projected_len)),
            ..Default::default()
        };
        if let Some(c) = character {
            meta.char_avatar_path = c
                .avatar_path
                .clone()
                .or_else(|| {
                    c.data_raw
                        .as_ref()
                        .and_then(|r| r.get("avatar").and_then(|v| v.as_str()))
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            meta.char_creator_notes = c.creator_notes.clone().unwrap_or_default();
            meta.char_first_message = c.first_mes.clone().unwrap_or_default();
            meta.alternate_greetings = c.alternate_greetings.clone().unwrap_or_default();
            if let Some(raw) = c.data_raw.as_ref() {
                if meta.char_creator_notes.is_empty() {
                    if let Some(s) = raw
                        .get("creator_notes")
                        .or_else(|| raw.get("data").and_then(|d| d.get("creator_notes")))
                        .and_then(|v| v.as_str())
                    {
                        meta.char_creator_notes = s.to_string();
                    }
                }
                if meta.char_first_message.is_empty() {
                    if let Some(s) = raw
                        .get("first_mes")
                        .or_else(|| raw.get("data").and_then(|d| d.get("first_mes")))
                        .and_then(|v| v.as_str())
                    {
                        meta.char_first_message = s.to_string();
                    }
                }
                if meta.alternate_greetings.is_empty() {
                    if let Some(arr) = raw
                        .get("alternate_greetings")
                        .or_else(|| raw.get("data").and_then(|d| d.get("alternate_greetings")))
                        .and_then(|v| v.as_array())
                    {
                        meta.alternate_greetings = arr
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect();
                    }
                }
                // V2 character_depth_prompt: extensions.depth_prompt.prompt
                let depth_prompt = raw
                    .get("extensions")
                    .or_else(|| raw.get("data").and_then(|d| d.get("extensions")))
                    .and_then(|ex| ex.get("depth_prompt"))
                    .and_then(|dp| dp.get("prompt"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                meta.char_depth_prompt = depth_prompt.to_string();
                if let Some(arr) = raw
                    .get("tags")
                    .or_else(|| raw.get("data").and_then(|d| d.get("tags")))
                    .and_then(|v| v.as_array())
                {
                    meta.character_tags = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect();
                }
            }
        }
        // Swipe IDs: 从最后一条 assistant 消息的 extra 提取 1-based (last_swipe_id, current_swipe_id)
        if let Some(last_ai) = history.iter().rev().find(|m| m.role == "assistant") {
            let (last, cur) = crate::parsing::macros::extract_swipe_ids_from_extra(&last_ai.extra);
            meta.last_swipe_id = last;
            meta.current_swipe_id = cur;
        }
        // Idle duration: 从最近一条带有效时间戳的消息计算距今空闲时长
        let now_secs = chrono::Utc::now().timestamp();
        let last_ts_secs = history.iter().rev().find_map(|m| {
            if let Some(ms) = m.extra.get("ts").and_then(|v| v.as_i64()) {
                return Some(ms / 1000);
            }
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&m.created_at) {
                return Some(dt.timestamp());
            }
            chrono::NaiveDateTime::parse_from_str(&m.created_at, "%Y-%m-%d %H:%M:%S")
                .ok()
                .map(|ndt| ndt.and_utc().timestamp())
        });
        if let Some(ts) = last_ts_secs {
            let diff = (now_secs - ts).max(0);
            meta.idle_duration = crate::parsing::macros::humanize_duration_secs(diff, false);
        }
        meta
    }

    pub(crate) fn apply_to_ext<'a>(&'a self, ext: &mut crate::parsing::macros::MacroExt<'a>) {
        if !self.char_depth_prompt.is_empty() {
            ext.char_depth_prompt = Some(&self.char_depth_prompt);
        }
        if !self.char_creator_notes.is_empty() {
            ext.char_creator_notes = Some(&self.char_creator_notes);
        }
        if !self.char_first_message.is_empty() {
            ext.char_first_message = Some(&self.char_first_message);
        }
        if !self.alternate_greetings.is_empty() {
            ext.alternate_greetings = &self.alternate_greetings;
        }
        if !self.last_generation_type.is_empty() {
            ext.last_generation_type = Some(&self.last_generation_type);
        }
        if !self.idle_duration.is_empty() {
            ext.idle_duration = Some(&self.idle_duration);
        }
        ext.first_displayed_message_id = self.first_displayed_message_id;
    }
}

/// 将 EJS `injectPrompt` 登记项与前端请求 `injected_prompts` 按 position/depth/role/order
/// 统一并入 `generate_before` / `generate_after` / `world_at_depth` / `world_st_buckets`。
#[allow(clippy::too_many_arguments)]
pub(crate) fn merge_dynamic_injections(
    ejs_injected: Vec<crate::parsing::assistant::InjectedPrompt>,
    req_injected: &[crate::models::types::InjectPromptItem],
    is_st_preset: bool,
    generate_before: &mut Vec<String>,
    generate_after: &mut Vec<String>,
    world_at_depth: &mut Vec<super::worldbook::WorldInjection>,
    world_st_buckets: &mut super::worldbook::StWorldBuckets,
) {
    use super::messages::st_assemble::DepthInjectItem;
    use super::worldbook::WorldInjection;
    use crate::models::types::InjectPromptPosition;

    let push_depth = |world_at_depth: &mut Vec<WorldInjection>,
                      world_st_buckets: &mut super::worldbook::StWorldBuckets,
                      id: String,
                      role: String,
                      content: String,
                      depth: usize,
                      order: i64| {
        world_at_depth.push(WorldInjection {
            role: role.clone(),
            text: content.clone(),
            state_block: false,
            at_depth: Some(depth as i64),
        });
        world_st_buckets.at_depth.push(DepthInjectItem {
            source_id: if id.is_empty() {
                "injected_prompt".to_string()
            } else {
                format!("injected:{id}")
            },
            source_name: id,
            role,
            content,
            depth: depth.min(u32::MAX as usize) as u32,
            order: order.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            kind: "injected_prompt",
        });
    };

    // 1) EJS injectPrompt (aligns with ST extension_prompt_types: -1 none, 0 after, 1 in_chat, 2 before)
    let mut ejs_sorted = ejs_injected;
    ejs_sorted.sort_by_key(|p| (p.order, p.position));
    for p in ejs_sorted {
        if p.prompt.trim().is_empty() || p.position == -1 {
            continue;
        }
        let role = p.role.unwrap_or_else(|| "system".to_string());
        if p.position == 1 || p.depth.is_some() {
            let depth = p.depth.unwrap_or(0).max(0) as usize;
            push_depth(
                world_at_depth,
                world_st_buckets,
                p.key,
                role,
                p.prompt,
                depth,
                p.order,
            );
        } else if p.position == 2 {
            if is_st_preset {
                world_st_buckets.before_char.push(p.prompt);
            } else {
                generate_before.push(p.prompt);
            }
        } else if role != "system" {
            push_depth(
                world_at_depth,
                world_st_buckets,
                p.key,
                role,
                p.prompt,
                0,
                p.order,
            );
        } else if is_st_preset {
            world_st_buckets.after_char.push(p.prompt);
        } else {
            generate_after.push(p.prompt);
        }
    }

    // 2) Chat request `injected_prompts` (Phase 5 shared contract)
    let mut req_sorted: Vec<&crate::models::types::InjectPromptItem> =
        req_injected.iter().collect();
    req_sorted.sort_by_key(|p| p.effective_order());
    for item in req_sorted {
        if item.content.trim().is_empty() {
            continue;
        }
        let pos = item.normalized_position();
        if pos == InjectPromptPosition::None {
            continue;
        }
        let id = item.id.clone().unwrap_or_default();
        let role = item.normalized_role().to_string();
        let order = item.effective_order();
        match pos {
            InjectPromptPosition::None => {}
            InjectPromptPosition::BeforeChat => {
                if is_st_preset {
                    world_st_buckets.before_char.push(item.content.clone());
                } else {
                    generate_before.push(item.content.clone());
                }
            }
            InjectPromptPosition::AfterChat => {
                if role != "system" {
                    push_depth(
                        world_at_depth,
                        world_st_buckets,
                        id,
                        role,
                        item.content.clone(),
                        0,
                        order,
                    );
                } else if is_st_preset {
                    world_st_buckets.after_char.push(item.content.clone());
                } else {
                    generate_after.push(item.content.clone());
                }
            }
            InjectPromptPosition::InChat => {
                push_depth(
                    world_at_depth,
                    world_st_buckets,
                    id,
                    role,
                    item.content.clone(),
                    item.effective_depth(),
                    order,
                );
            }
        }
    }
}
