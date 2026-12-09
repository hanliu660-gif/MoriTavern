// 世界书注入:条目匹配与分组(常态·激发)、状态块构建与随机注入概率
use super::worldbook_filters::{
    collect_extra_scan_texts, entry_passes_character_filter, entry_passes_triggers,
    insert_activated_groups, should_exclude_mvu_stage_entry, world_entry_has_dynamic_content,
};
pub(crate) use super::worldbook_filters::{WorldCharacterFilterCtx, WorldExtraScanFields};
use super::*;

/// 世界书条目匹配并拼接注入文本。
/// 规则:
///   - constant=true 的条目始终注入
///   - 非 constant 条目:enabled 前提下按 keys / keys_secondary(副关键词)/ regex 命中;
///     窗口长度按条目 depth 限制为最近 N 条**用户消息**(0 = 全部历史,缺省 4),
///     匹配池取该窗口跨度内的全部消息(user + assistant,WB-A / 决策 D1=B2)
///   - case_sensitive=true 时大小写敏感匹配
///   - use_probability 时按 probability% 随机决定命中后是否注入
///   - 注入顺序:entries 已按 position → order → id 排序,输出保持该顺序
///
/// 每条命中/常驻条目的 content 先经酒馆助手渲染(EJS 模板 + {{format_message_variable}} 等)。
/// 单条世界书注入(6 层规范):role 为注入消息角色
#[derive(Debug, Clone)]
pub(crate) struct WorldInjection {
    pub role: String,
    pub text: String,
    /// 本条目是**引擎生成的变量状态块**,而非用户世界书条目。
    pub state_block: bool,
    /// ST `@D`（position=4）精确插入深度:Some(d) 时按距末尾 d 条非 system 消息插入;
    /// None = 走常规 system / user_tail 注入。
    pub at_depth: Option<i64>,
}

/// 会话级世界书条目粘性/冷却状态(按非 system 消息条数计数,重生成/回滚自动失效)
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WorldTimingState {
    pub triggered_at: usize,
    pub sticky_until: usize,
    pub cooldown_until: usize,
}

/// ST 八档世界书位置桶(position 0..=7,供 ST 原生预设装配器精准落位):
/// - 0..=6:按 order 升序(先按 order 降序遍历再前插,等价于最终升序)
/// - 7(outlet):按 order 降序(后插 push),同名用换行拼接,空 outlet_name 丢弃
#[derive(Debug, Default, Clone)]
pub(crate) struct StWorldBuckets {
    pub before_char: Vec<String>,
    pub after_char: Vec<String>,
    pub an_top: Vec<String>,
    pub an_bottom: Vec<String>,
    pub at_depth: Vec<super::messages::st_assemble::DepthInjectItem>,
    pub em_top: Vec<String>,
    pub em_bottom: Vec<String>,
    pub outlets: HashMap<String, String>,
}

impl StWorldBuckets {
    /// 大小写不敏感检查八档世界书桶内是否已出现某子串（用于判定是否已自带 `<UpdateVariable>` 协议或状态树）。
    pub(crate) fn contains_case_insensitive(&self, needle_lower: &str) -> bool {
        let hit = |s: &str| s.to_lowercase().contains(needle_lower);
        self.before_char.iter().any(|s| hit(s))
            || self.after_char.iter().any(|s| hit(s))
            || self.an_top.iter().any(|s| hit(s))
            || self.an_bottom.iter().any(|s| hit(s))
            || self.em_top.iter().any(|s| hit(s))
            || self.em_bottom.iter().any(|s| hit(s))
            || self.at_depth.iter().any(|d| hit(&d.content))
            || self.outlets.values().any(|s| hit(s))
    }
}

/// 根据角色卡 `character_book.recursive_scanning` 声明与条目 `delay_until_recursion` 决定有效递归深度：
/// - 显式 true → 3；显式 false → 0；
/// - 未声明（ST 默认关闭递归）时仅当存在启用中的 `delay_until_recursion` 条目才开启 3 层递归，否则 0，
///   防止大型世界书的常驻路由索引把全城几十万字条目全部递归引爆进单轮上下文。
pub(crate) fn effective_recursion_depth(
    cb_recursive: Option<bool>,
    entries: &[crate::parsing::world_book::WorldEntry],
) -> usize {
    match cb_recursive {
        Some(true) => 3,
        Some(false) => 0,
        None => {
            if entries
                .iter()
                .any(|e| e.enabled && e.st.delay_until_recursion)
            {
                3
            } else {
                0
            }
        }
    }
}

/// ST 预设模式下 MVU 状态更新输出标签协议（当角色卡世界书已通过 `{{format_message_variable}}` / 规则条目
/// 注入了当前状态与字段契约，但未自带 `<UpdateVariable><JSONPatch>` 标签封装指令时，仅补挂此精简协议到 `@D0`）。
pub(crate) const MVU_PROTOCOL_ONLY_PROMPT: &str = "[状态更新协议]\n\
当本轮剧情使状态变量发生事实时，必须在回复末尾输出 `<UpdateVariable>` 块（内嵌 `<JSONPatch>` 标准 RFC 6902 JSON 数组，支持 add / replace / remove，严格遵守前文变量契约与路径规范）；无变化则不要输出。格式示例：\n\
<UpdateVariable>\n\
<JSONPatch>\n\
[{\"op\":\"replace\",\"path\":\"/示例路径\",\"value\":\"新值\"}]\n\
</JSONPatch>\n\
</UpdateVariable>";

/// ST 预设模式下补齐 MVU `<UpdateVariable>` 输出协议（`st_assemble` 仅消费 `st_buckets`，不读 `world.constant/triggered`）：
/// - 若 `vars` 为空或世界书已含 `<UpdateVariable` 标签指令，不做任何重复注入；
/// - 若世界书已渲染过状态树，仅挂精简标签协议 `MVU_PROTOCOL_ONLY_PROMPT`；否则挂完整状态块 `full_state_block`。
pub(crate) fn inject_st_mvu_protocol_if_missing(
    buckets: &mut StWorldBuckets,
    vars: &AssistantVars,
    full_state_block: Option<&str>,
) -> bool {
    if vars.is_empty() || buckets.contains_case_insensitive("<updatevariable") {
        return false;
    }
    let has_state_already = buckets.contains_case_insensitive("stat_data")
        || buckets.contains_case_insensitive("当前状态")
        || vars.tree().as_object().is_some_and(|obj| {
            let mut checked = 0usize;
            for k in obj.keys().take(3) {
                checked += 1;
                if !buckets.contains_case_insensitive(&k.to_lowercase()) {
                    return false;
                }
            }
            checked > 0
        });
    let content = if has_state_already {
        MVU_PROTOCOL_ONLY_PROMPT.to_string()
    } else {
        full_state_block
            .map(|s| s.to_string())
            .unwrap_or_else(|| state_block_text(vars))
    };
    buckets
        .at_depth
        .push(super::messages::st_assemble::DepthInjectItem {
            source_id: "mori-mvu-protocol".to_string(),
            source_name: "MVU 状态更新协议".to_string(),
            role: "system".to_string(),
            content,
            depth: 0,
            order: 9999,
            kind: "absolute",
        });
    true
}

/// 世界书扫描高级选项(递归深度、粘性/冷却状态表、激发条目字符预算、组评分开关、组装期 placement=5 正则)
pub(crate) struct WorldScanOptions<'a> {
    pub max_recursion_depth: usize,
    pub timing: Option<&'a mut HashMap<i64, WorldTimingState>>,
    pub max_triggered_chars: Option<usize>,
    pub global_group_scoring: bool,
    pub prompt_regex: &'a [crate::parsing::regex_script::RegexScript],
    pub regex_macros: Option<crate::parsing::regex_script::RegexMacroCtx<'a>>,
    /// 会话 KV 变量只读视图(供世界书 key/keysecondary 展开 `{{getvar::...}}` 等宏)
    pub session_vars: Option<&'a HashMap<String, String>>,
    /// 缓存护盾：非 constant 关键词触发且原位为 before_char(0)/after_char(1) 的条目自动改挂尾部 @D1
    pub route_triggered_wb_to_tail: bool,
    /// 缓存护盾：稳定 @D(pos=4) 与作者注邻位(ANTop=2/ANBottom=3) 深度注入——
    /// 纯静态蓝灯常驻条目自动提到 after_char 静态前缀，动态或深层 @D>=2 锚定历史末尾 @D0
    pub stabilize_at_depth: bool,
    /// MVU 阶段过滤(对齐 MagVarUpdate `filter_entries.ts`):
    /// false(默认·常规剧情装配)排除仅含 `[mvu_update]` 的条目;
    /// true(额外变量分析阶段)排除仅含 `[mvu_plot]` 的条目。
    pub is_extra_analysis: bool,
    /// Phase 5:额外扫描字段(match_persona_description / match_character_description 等)
    pub extra_scan: WorldExtraScanFields<'a>,
    /// Phase 5:生成类型触发过滤(`normal` / `continue` / `swipe` / `regenerate` / `quiet`;None 视作 `normal`)
    pub generation_type: Option<&'a str>,
    /// Phase 5:角色过滤上下文(`characterFilter` names + tags + isExclude)
    pub character_filter_ctx: WorldCharacterFilterCtx<'a>,
}

impl Default for WorldScanOptions<'_> {
    fn default() -> Self {
        Self {
            max_recursion_depth: 3,
            timing: None,
            max_triggered_chars: None,
            global_group_scoring: false,
            prompt_regex: &[],
            regex_macros: None,
            session_vars: None,
            route_triggered_wb_to_tail: false,
            stabilize_at_depth: false,
            is_extra_analysis: false,
            extra_scan: WorldExtraScanFields::default(),
            generation_type: None,
            character_filter_ctx: WorldCharacterFilterCtx::default(),
        }
    }
}

/// 世界书收集结果(6 层规范 + ST 八档桶):按注入位置分为两组——
/// constant(常态,位置3)与 triggered(激发,位置1),并附带完整 ST 8 档落桶 `st_buckets`。
#[derive(Debug, Default)]
pub(crate) struct WorldText {
    /// 常态条目(位置3):role=system 拼入 system 文本;role=user/assistant 作独立消息紧跟 system
    pub constant: Vec<WorldInjection>,
    /// 激发条目(位置1):role=user 追加最新用户消息尾部;role=assistant 作独立消息;
    /// role=system 在尾部钳制为 user
    pub triggered: Vec<WorldInjection>,
    /// ST 原生 8 档位置桶(0=before,1=after,2=ANTop,3=ANBottom,4=@D,5=EMTop,6=EMBottom,7=Outlet)
    pub st_buckets: StWorldBuckets,
}

impl WorldInjection {
    /// 用户世界书条目(角色卡内嵌 character_book + 独立世界书)
    pub(crate) fn entry(role: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            text: text.into(),
            state_block: false,
            at_depth: None,
        }
    }

    /// ST `@D`（position=4）深度注入条目
    pub(crate) fn entry_at_depth(
        role: impl Into<String>,
        text: impl Into<String>,
        depth: i64,
    ) -> Self {
        Self {
            role: role.into(),
            text: text.into(),
            state_block: false,
            at_depth: Some(depth.max(0)),
        }
    }

    /// 引擎生成的变量状态块(见 [`WorldInjection::state_block`] 字段说明)
    pub(crate) fn state_block(role: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            text: text.into(),
            state_block: true,
            at_depth: None,
        }
    }

    /// 解析条目注入角色:显式 role 优先;缺省 constant → system,激发 → user
    fn from_entry(e: &crate::parsing::world_book::WorldEntry, default_role: &str) -> String {
        e.role.as_deref().unwrap_or(default_role).to_string()
    }
}

/// 分组建世界书文本:常态(constant=true → 位置3)与激发(触发命中 → 位置1)各一组。
/// 每组内部保持 entries 传入顺序(collect_entries 已按 position→order→id 排序)。
/// 兼容入口:空渲染上下文(无 getwi/getqr 等外部数据,仅变量树)。
pub(crate) fn collect_world_text_grouped(
    entries: &[crate::parsing::world_book::WorldEntry],
    history: &[crate::models::types::MessageRecord],
    assistant_vars: &mut AssistantVars,
) -> WorldText {
    let mut ctx = crate::parsing::assistant::RenderCtx::new(assistant_vars);
    collect_world_text_grouped_with(entries, history, &mut ctx)
}

/// 分组建世界书文本(带渲染上下文,默认开启有界递归深度 3,无粘性/预算限制)
pub(crate) fn collect_world_text_grouped_with(
    entries: &[crate::parsing::world_book::WorldEntry],
    history: &[crate::models::types::MessageRecord],
    ctx: &mut crate::parsing::assistant::RenderCtx<'_>,
) -> WorldText {
    collect_world_text_grouped_with_opts(entries, history, ctx, WorldScanOptions::default())
}

/// 完整 ST 语义世界书分组收集(C7):
/// - 支持有界递归扫描(深度上限 `max_recursion_depth`,尊重 `exclude_recursion`/`prevent_recursion`/`delay_until_recursion`)
/// - 支持会话级 `sticky` / `cooldown` 状态跟踪(按 user 回合数,回滚自动清理)
/// - 支持 `@D`（`position == 4`）深度标注与角色保留
/// - 支持激发条目总字符预算裁剪(按 `(order, id)` 优先级保留高优条目)
pub(crate) fn collect_world_text_grouped_with_opts(
    entries: &[crate::parsing::world_book::WorldEntry],
    history: &[crate::models::types::MessageRecord],
    ctx: &mut crate::parsing::assistant::RenderCtx<'_>,
    mut opts: WorldScanOptions<'_>,
) -> WorldText {
    use crate::parsing::assistant::{apply_entry_decorators, render_assistant_content_with};
    use crate::parsing::world_book::{entry_matches_texts, entry_probability_pass};
    use crate::services::prompt_kit::{world_entry_roll, world_entry_text, WorldScanPool};
    let mut world = WorldText::default();
    if entries.is_empty() {
        return world;
    }
    let mut scan_texts: Vec<String> = Vec::new();
    let mut scan_is_user: Vec<bool> = Vec::new();
    for m in history {
        if m.role == "user" {
            scan_texts.push(m.content.clone());
            scan_is_user.push(true);
        } else if m.role == "assistant" {
            scan_texts.push(m.content.clone());
            scan_is_user.push(false);
        }
    }
    let msg_count = scan_texts.len();
    if let Some(timing) = opts.timing.as_deref_mut() {
        // 历史回滚/重生成/清空时自动清理未来消息数的残留粘性/冷却记录
        timing.retain(|_, st| st.triggered_at <= msg_count);
    }

    let needs_lowered = entries
        .iter()
        .any(|e| e.enabled && !e.constant && crate::parsing::world_book::entry_needs_lowered(e));
    let scan_pool = WorldScanPool::new(&scan_texts, &scan_is_user);
    let scan_pool = if needs_lowered {
        scan_pool.with_lowered()
    } else {
        scan_pool
    };

    let mut constant_parts: Vec<WorldInjection> = Vec::new();
    let mut allowed = vec![false; entries.len()];
    let mut activated: Vec<Option<String>> = vec![None; entries.len()];
    let mut activated_is_sticky = vec![false; entries.len()];
    let mut activated_is_constant = vec![false; entries.len()];
    let mut activated_raw_for_buckets: Vec<(usize, String)> = Vec::new();
    let mut recursion_sources: Vec<String> = Vec::new();
    let mut already_activated_groups: std::collections::HashSet<String> =
        std::collections::HashSet::new();

    // 辅助:组装期对世界书正文应用 placement=5(WORLD_INFO)正则(注入会话/全局作用域宏视图)
    let wi_regex = opts.prompt_regex;
    let wi_macros = opts.regex_macros;
    let wi_session_vars = opts.session_vars;
    let apply_wi_regex =
        |raw: &str, depth: u32, scopes: Option<&crate::parsing::scopes::ScopeVars>| -> String {
            if wi_regex.is_empty() {
                return raw.to_string();
            }
            let macros = match wi_macros {
                Some(mut m) => {
                    if m.session_vars.is_none() {
                        m.session_vars = wi_session_vars;
                    }
                    if m.scopes.is_none() {
                        m.scopes = scopes;
                    }
                    Some(m)
                }
                None if wi_session_vars.is_some() || scopes.is_some() => {
                    Some(crate::parsing::regex_script::RegexMacroCtx {
                        session_vars: wi_session_vars,
                        scopes,
                        ..Default::default()
                    })
                }
                None => None,
            };
            crate::parsing::regex_script::apply_regex_scripts_with_options(
                raw,
                wi_regex,
                crate::parsing::regex_script::RegexApplyOptions::for_prompt(
                    crate::parsing::regex_script::PLACEMENT_WORLD_INFO,
                    Some(depth),
                    macros,
                ),
            )
        };
    let key_macro_user = opts.regex_macros.map(|m| m.user_name).unwrap_or("");
    let key_macro_char = opts.regex_macros.map(|m| m.char_name).unwrap_or("");
    let has_any_macro_key = entries
        .iter()
        .any(crate::parsing::world_book_match::entry_keys_have_macros);
    let mut local_session_vars = if has_any_macro_key {
        opts.session_vars.cloned().unwrap_or_default()
    } else {
        HashMap::new()
    };

    // 第 0 轮:按原顺序执行 @@ 装饰器(保留 var/set 副作用顺序),同步处理核心装饰器/常驻与首轮候选
    let mut round0_candidates: Vec<super::worldbook_group::GroupCandidate> = Vec::new();
    for (idx, e) in entries.iter().enumerate() {
        if !e.enabled {
            continue;
        }
        // MVU 阶段条目过滤(对齐 MagVarUpdate filter_entries.ts):
        // 常规剧情装配排除 `[mvu_update]` 专用条目,额外变量分析排除 `[mvu_plot]` 专用条目
        if should_exclude_mvu_stage_entry(&e.comment, opts.is_extra_analysis) {
            continue;
        }
        // Phase 5:生成类型 triggers 过滤与 characterFilter 角色/标签过滤(对齐 ST world-info.js:4807-4843)
        if !entry_passes_triggers(e, opts.generation_type) {
            continue;
        }
        if !entry_passes_character_filter(e, &opts.character_filter_ctx, ctx) {
            continue;
        }
        // ST 核心装饰器(第 11/12 关,优先于第 14 关 constant!):
        // @@activate 压住 @@dont_activate 与无关键词;@@dont_activate 压住 constant!
        let dec = crate::parsing::world_book::parse_entry_decorators(e);
        let force_activate = dec.has("@@activate");
        if !force_activate && dec.has("@@dont_activate") {
            continue;
        }
        if !apply_entry_decorators(e, ctx) {
            continue;
        }
        // 初始延迟(ST delay):消息条数未到时跳过(除非 @@activate 强制激活)
        if !force_activate && e.st.delay > 0 && msg_count < (e.st.delay as usize) {
            continue;
        }
        allowed[idx] = true;
        if force_activate || e.constant {
            // Phase 5:constant 条目在显式 use_probability=true 且 probability < 100 时遵守概率闸
            if !force_activate
                && e.use_probability
                && e.probability < 100
                && !entry_probability_pass(e, world_entry_roll())
            {
                continue;
            }
            let rendered = render_assistant_content_with(&e.content, ctx);
            let after_re =
                apply_wi_regex(&rendered, e.depth.max(0) as u32, ctx.data.scopes.as_deref());
            if !after_re.trim().is_empty() {
                if !e.st.prevent_recursion {
                    recursion_sources.push(after_re.clone());
                }
                insert_activated_groups(&mut already_activated_groups, &e.st.group);
                activated_is_constant[idx] = true;
                activated_raw_for_buckets.push((idx, after_re.clone()));
                let formatted = world_entry_text(&e.comment, &after_re, true);
                let inj = if e.position == 4 {
                    if opts.stabilize_at_depth && !world_entry_has_dynamic_content(&e.content) {
                        WorldInjection::entry(WorldInjection::from_entry(e, "system"), formatted)
                    } else {
                        let eff_depth = if opts.stabilize_at_depth && e.depth >= 2 {
                            0
                        } else {
                            e.depth
                        };
                        WorldInjection::entry_at_depth(
                            WorldInjection::from_entry(e, "system"),
                            formatted,
                            eff_depth,
                        )
                    }
                } else {
                    WorldInjection::entry(WorldInjection::from_entry(e, "system"), formatted)
                };
                constant_parts.push(inj);
            }
            continue;
        }

        // 检查会话级粘性/冷却状态(按消息条数计数,仅在有消息时生效)
        let mut sticky_hit = false;
        let mut cooldown_hit = false;
        if msg_count > 0 {
            if let Some(st) = opts.timing.as_deref().and_then(|t| t.get(&e.id)) {
                if e.sticky > 0 && msg_count > st.triggered_at && msg_count <= st.sticky_until {
                    sticky_hit = true;
                } else if e.cooldown > 0
                    && msg_count > st.triggered_at
                    && msg_count <= st.cooldown_until
                {
                    cooldown_hit = true;
                }
            }
        }
        if cooldown_hit {
            allowed[idx] = false;
            continue;
        }
        if !sticky_hit && e.st.delay_until_recursion {
            continue;
        }
        let window_fallback = if e.position == 4 { 4 } else { e.depth };
        let resolved = expand_world_entry_keys(
            e,
            ctx,
            key_macro_user,
            key_macro_char,
            &mut local_session_vars,
        );
        let extra_texts = collect_extra_scan_texts(e, &opts.extra_scan, ctx);
        // 先判关键词命中(不含概率:ST 契约要求包含组竞争在摇概率之前!)
        let matched = sticky_hit
            || scan_pool.triggered_hits_with_extras(&resolved, window_fallback, 0, &extra_texts);
        if !matched {
            continue;
        }
        let score = if sticky_hit {
            resolved.keys.len().max(1)
        } else if extra_texts.is_empty() {
            count_matched_keys(&resolved, &scan_texts)
        } else {
            let mut combined = scan_texts.clone();
            combined.extend(extra_texts);
            count_matched_keys(&resolved, &combined)
        };
        round0_candidates.push(super::worldbook_group::GroupCandidate {
            idx,
            sticky_active: sticky_hit,
            cooldown_active: false,
            delay_active: false,
            match_score: score,
        });
    }

    // 第 0 轮包含组竞争(在摇概率/扣预算之前!)
    let round0_winners = super::worldbook_group::resolve_inclusion_groups(
        entries,
        &round0_candidates,
        &already_activated_groups,
        opts.global_group_scoring,
        |total| (world_entry_roll() as f64 / 100.0) * total,
    );
    for cand in &round0_candidates {
        if !round0_winners.contains(&cand.idx) {
            continue;
        }
        let e = &entries[cand.idx];
        // 非粘性条目在组胜出后再摇概率
        if !cand.sticky_active && !entry_probability_pass(e, world_entry_roll()) {
            continue;
        }
        if !e.content.trim().is_empty() {
            let rendered = render_assistant_content_with(&e.content, ctx);
            let after_re =
                apply_wi_regex(&rendered, e.depth.max(0) as u32, ctx.data.scopes.as_deref());
            if !after_re.trim().is_empty() {
                if !e.st.prevent_recursion {
                    recursion_sources.push(after_re.clone());
                }
                insert_activated_groups(&mut already_activated_groups, &e.st.group);
                if !cand.sticky_active && msg_count > 0 && (e.sticky > 0 || e.cooldown > 0) {
                    if let Some(timing) = opts.timing.as_deref_mut() {
                        let s = e.sticky.max(0) as usize;
                        let c = e.cooldown.max(0) as usize;
                        timing.insert(
                            e.id,
                            WorldTimingState {
                                triggered_at: msg_count,
                                sticky_until: msg_count + s,
                                cooldown_until: msg_count + s + c,
                            },
                        );
                    }
                }
                activated_is_sticky[cand.idx] = cand.sticky_active;
                activated[cand.idx] = Some(after_re);
            }
        }
    }

    // 有界递归扫描(深度 1..=max_recursion_depth,同样支持包含组竞争与 placement=5 正则)
    if (msg_count > 0 || !recursion_sources.is_empty()) && opts.max_recursion_depth > 0 {
        for _step in 0..opts.max_recursion_depth {
            if recursion_sources.is_empty() {
                break;
            }
            let mut rec_cands: Vec<super::worldbook_group::GroupCandidate> = Vec::new();
            for (idx, e) in entries.iter().enumerate() {
                if !allowed[idx]
                    || activated_is_constant[idx]
                    || activated[idx].is_some()
                    || e.st.exclude_recursion
                {
                    continue;
                }
                let resolved = expand_world_entry_keys(
                    e,
                    ctx,
                    key_macro_user,
                    key_macro_char,
                    &mut local_session_vars,
                );
                if !entry_matches_texts(&resolved, &recursion_sources) {
                    continue;
                }
                rec_cands.push(super::worldbook_group::GroupCandidate {
                    idx,
                    sticky_active: false,
                    cooldown_active: false,
                    delay_active: false,
                    match_score: count_matched_keys(&resolved, &recursion_sources),
                });
            }
            let rec_winners = super::worldbook_group::resolve_inclusion_groups(
                entries,
                &rec_cands,
                &already_activated_groups,
                opts.global_group_scoring,
                |total| (world_entry_roll() as f64 / 100.0) * total,
            );
            let mut next_sources: Vec<String> = Vec::new();
            for cand in &rec_cands {
                if !rec_winners.contains(&cand.idx) {
                    continue;
                }
                let e = &entries[cand.idx];
                if !entry_probability_pass(e, world_entry_roll()) {
                    continue;
                }
                if !e.content.trim().is_empty() {
                    let rendered = render_assistant_content_with(&e.content, ctx);
                    let after_re = apply_wi_regex(
                        &rendered,
                        e.depth.max(0) as u32,
                        ctx.data.scopes.as_deref(),
                    );
                    if !after_re.trim().is_empty() {
                        if !e.st.prevent_recursion {
                            next_sources.push(after_re.clone());
                        }
                        insert_activated_groups(&mut already_activated_groups, &e.st.group);
                        if msg_count > 0 && (e.sticky > 0 || e.cooldown > 0) {
                            if let Some(timing) = opts.timing.as_deref_mut() {
                                let s = e.sticky.max(0) as usize;
                                let c = e.cooldown.max(0) as usize;
                                timing.insert(
                                    e.id,
                                    WorldTimingState {
                                        triggered_at: msg_count,
                                        sticky_until: msg_count + s,
                                        cooldown_until: msg_count + s + c,
                                    },
                                );
                            }
                        }
                        activated[cand.idx] = Some(after_re);
                    }
                }
            }
            recursion_sources = next_sources;
        }
    }

    // Token/字符预算裁剪:ignore_budget 与粘性条目绕过预算上限,其余按 (order, id) 保留高优条目
    let keep_mask: Vec<bool> = if let Some(budget) = opts.max_triggered_chars {
        let mut mask = vec![false; entries.len()];
        let mut candidates: Vec<(i64, i64, usize, usize)> = Vec::new();
        for (idx, r) in activated.iter().enumerate() {
            let Some(text) = r.as_ref() else { continue };
            if entries[idx].st.ignore_budget || activated_is_sticky[idx] {
                mask[idx] = true;
            } else {
                candidates.push((
                    entries[idx].order,
                    entries[idx].id,
                    idx,
                    text.chars().count(),
                ));
            }
        }
        candidates.sort_by_key(|(order, id, _, _)| (*order, *id));
        let mut used = 0usize;
        for (_, _, idx, len) in candidates {
            if used == 0 || used + len <= budget {
                used += len;
                mask[idx] = true;
            }
        }
        mask
    } else {
        activated.iter().map(|r| r.is_some()).collect()
    };

    let mut triggered_parts: Vec<WorldInjection> = Vec::new();
    for (idx, rendered_opt) in activated.into_iter().enumerate() {
        if !keep_mask[idx] {
            continue;
        }
        let Some(rendered) = rendered_opt else {
            continue;
        };
        activated_raw_for_buckets.push((idx, rendered.clone()));
        let e = &entries[idx];
        let formatted = world_entry_text(&e.comment, &rendered, true);
        let inj = if e.position == 4 {
            let eff_depth = if opts.stabilize_at_depth && e.depth >= 2 {
                0
            } else {
                e.depth
            };
            WorldInjection::entry_at_depth(
                WorldInjection::from_entry(e, "system"),
                formatted,
                eff_depth,
            )
        } else {
            WorldInjection::entry(WorldInjection::from_entry(e, "user"), formatted)
        };
        triggered_parts.push(inj);
    }

    // ===== ST 八档位置落桶(worldinfo.position.slots) =====
    // 先按 order 降序排序:0..=6 档用 insert(0)(最终升序),7(outlet) 用 push(最终降序)!
    let mut bucket_items = activated_raw_for_buckets;
    bucket_items.sort_by(|(a, _), (b, _)| {
        entries[*b]
            .order
            .cmp(&entries[*a].order)
            .then_with(|| entries[*a].id.cmp(&entries[*b].id))
    });
    let mut buckets = StWorldBuckets::default();
    let mut outlet_lists: HashMap<String, Vec<String>> = HashMap::new();
    for (idx, text) in bucket_items {
        let e = &entries[idx];
        // 缓存护盾：动态触发型（非常驻）条目若原位在角色前/后，改挂到最新用户消息前尾部（@D1），
        // 避免关键词每轮闪断冲毁整个 chatHistory 前缀缓存；常驻条目仍严格留在原位！
        if opts.route_triggered_wb_to_tail && !e.constant && matches!(e.position, 0 | 1) {
            buckets.at_depth.insert(
                0,
                super::messages::st_assemble::DepthInjectItem {
                    source_id: format!("wi-tail-{}", e.id),
                    source_name: if e.comment.trim().is_empty() {
                        format!("世界书 #{}", e.id)
                    } else {
                        e.comment.clone()
                    },
                    role: WorldInjection::from_entry(e, "system"),
                    content: text,
                    depth: 1,
                    order: e.order.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                    kind: "absolute",
                },
            );
            continue;
        }
        // 缓存护盾（@D / ANTop / ANBottom 稳态化）：
        // 1) 纯静态蓝灯常驻条目（不含动态宏/EJS）若原本挂在 ANTop(2)/ANBottom(3)/@D(4)，
        //    自动提到 after_char 静态系统前缀，彻底杜绝每轮随历史滑动炸穿 Prompt Cache；
        // 2) 动态或绿灯触发的 @D >= 2 条目压到历史末尾 @D0（位于 historyEnd/破限之前）。
        if opts.stabilize_at_depth
            && e.constant
            && matches!(e.position, 2..=4)
            && !world_entry_has_dynamic_content(&e.content)
        {
            buckets.after_char.insert(0, text);
            continue;
        }
        match e.position {
            0 => buckets.before_char.insert(0, text),
            1 => buckets.after_char.insert(0, text),
            2 => buckets.an_top.insert(0, text),
            3 => buckets.an_bottom.insert(0, text),
            4 => {
                let eff_depth = if opts.stabilize_at_depth && e.depth >= 2 {
                    0
                } else {
                    e.depth.max(0) as u32
                };
                buckets.at_depth.insert(
                    0,
                    super::messages::st_assemble::DepthInjectItem {
                        source_id: format!("wi-{}", e.id),
                        source_name: if e.comment.trim().is_empty() {
                            format!("世界书 #{}", e.id)
                        } else {
                            e.comment.clone()
                        },
                        role: WorldInjection::from_entry(e, "system"),
                        content: text,
                        depth: eff_depth,
                        order: e.order.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                        kind: "absolute",
                    },
                );
            }
            5 => buckets.em_top.insert(0, text),
            6 => buckets.em_bottom.insert(0, text),
            7 => {
                let name = e.st.outlet_name.trim();
                if !name.is_empty() {
                    // 7 档唯一用 push(order 降序保留)
                    outlet_lists.entry(name.to_string()).or_default().push(text);
                }
            }
            _ => buckets.after_char.insert(0, text),
        }
    }
    for (k, v) in outlet_lists {
        buckets.outlets.insert(k, v.join("\n"));
    }

    world.constant = constant_parts;
    world.triggered = triggered_parts;
    world.st_buckets = buckets;
    world
}

/// 对世界书条目 key / keysecondary / regex 做只读宏展开(对齐 ST world-info.js:4914)
fn expand_world_entry_keys<'a>(
    e: &'a crate::parsing::world_book::WorldEntry,
    ctx: &mut crate::parsing::assistant::RenderCtx<'_>,
    user_name: &str,
    char_name: &str,
    session_vars: &mut HashMap<String, String>,
) -> std::borrow::Cow<'a, crate::parsing::world_book::WorldEntry> {
    if !crate::parsing::world_book_match::entry_keys_have_macros(e) {
        return std::borrow::Cow::Borrowed(e);
    }
    let eff_char = if !char_name.is_empty() {
        char_name
    } else {
        ctx.data.character.map(|c| c.name.as_str()).unwrap_or("")
    };
    let char_desc = ctx
        .data
        .character
        .map(|c| c.description.as_str())
        .unwrap_or("");
    let mut mctx = crate::parsing::macros::MacroCtx {
        character_name: eff_char,
        character_description: char_desc,
        user_name,
        user_description: "",
        personality: "",
        scenario: "",
        mes_example: "",
        user_input: "",
        history: &[],
        vars: session_vars,
        assistant_vars: Some(&mut *ctx.vars),
        scopes: ctx.data.scopes.as_deref_mut(),
        user_avatar_path: "",
        char_avatar_path: ctx
            .data
            .character
            .and_then(|c| c.avatar_url.as_deref())
            .unwrap_or(""),
        last_swipe_id: None,
        current_swipe_id: None,
    };
    crate::parsing::world_book_match::expand_entry_keys_with_macros(e, &mut mctx)
}

/// 计算单条世界书在文本池中命中的关键词条数(供阶段二组评分使用)
fn count_matched_keys(e: &crate::parsing::world_book::WorldEntry, texts: &[String]) -> usize {
    let mut score = 0usize;
    let joined = texts.join("\n");
    let joined_lower = joined.to_lowercase();
    for k in e.keys.iter().chain(e.keys_secondary.iter()) {
        let kw = k.trim();
        if kw.is_empty() {
            continue;
        }
        let hit = if e.case_sensitive {
            joined.contains(kw)
        } else {
            joined_lower.contains(&kw.to_lowercase())
        };
        if hit {
            score += 1;
        }
    }
    score
}

/// 兼容合并视图(旧行为:常态与激发混为一段文本;运行时请用 collect_world_text_grouped
/// 分组注入,本函数仅测试用)
#[cfg(test)]
fn collect_world_text(
    entries: &[crate::parsing::world_book::WorldEntry],
    history: &[crate::models::types::MessageRecord],
    assistant_vars: &mut AssistantVars,
) -> Option<String> {
    let g = collect_world_text_grouped(entries, history, assistant_vars);
    let mut parts: Vec<String> = Vec::new();
    if !g.constant.is_empty() {
        parts.push(
            g.constant
                .iter()
                .map(|i| i.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
        );
    }
    if !g.triggered.is_empty() {
        parts.push(
            g.triggered
                .iter()
                .map(|i| i.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
        );
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("世界书设定:\n{}", parts.join("\n\n")))
    }
}

/// 变量树状态块文本(供 make_state_block_with_contract / 测试使用)
fn state_block_text(vars: &AssistantVars) -> String {
    format!(
        "[当前状态]\n{}\n\n[状态更新协议]\n状态变化时必须在本轮输出 <UpdateVariable> 块\
         (JSONPatch 数组,支持 replace / delta / addvar / remove,路径对应当前状态的键);\
         无变化则不要输出。示例:\n\
         <UpdateVariable><JSONPatch>[{{\"op\":\"replace\",\"path\":\"/hp\",\"value\":88}}]</JSONPatch></UpdateVariable>\n\
         除该块外不要输出任何自定义标签。",
        vars.to_json()
    )
}

/// 契约驱动的状态块注入(P5):契约存在时状态文本经 build_state_prompt 裁剪
/// (dueFields + observe,只暴露到期字段与依赖,替代整树 to_json —— G4 增量裁剪),
/// 且本轮无到期字段时不再注入状态块(变量本轮不更新,正文也不承载状态)。
/// 无契约(存量卡)走整树兼容路径(文档 D-2)。
pub(super) fn make_state_block_with_contract(
    vars: &AssistantVars,
    role: &str,
    contract: Option<&crate::contracts::Contract>,
    turn_id: u64,
) -> Option<WorldInjection> {
    if vars.is_empty() {
        return None;
    }
    let text = match contract {
        Some(c) => {
            let (state_text, _due) =
                crate::contracts::build_state_prompt(Some(c), vars.tree(), turn_id);
            if state_text.is_empty() {
                // 本轮无到期字段:变量不更新,正文也不注入状态块
                return None;
            }
            format!(
                "[当前状态]\n{state_text}\n\n[状态更新协议]\n状态变化时必须在本轮输出 <UpdateVariable> 块\
                 (JSONPatch 数组,支持 replace / delta / addvar / remove,路径对应当前状态的键);\
                 无变化则不要输出。示例:\n\
                 <UpdateVariable><JSONPatch>[{{\"op\":\"replace\",\"path\":\"/hp\",\"value\":88}}]</JSONPatch></UpdateVariable>\n\
                 除该块外不要输出任何自定义标签。"
            )
        }
        // 无契约(存量卡):整树兼容路径,与历史 make_state_block 行为逐字一致
        None => state_block_text(vars),
    };
    Some(WorldInjection::state_block(role, text))
}

/// 兼容视图(测试用):状态块并入既有世界书文本末尾
#[cfg(test)]
fn append_state_block(world_text: Option<String>, vars: &AssistantVars) -> Option<String> {
    if vars.is_empty() {
        return world_text;
    }
    let state_block = state_block_text(vars);
    Some(match world_text {
        Some(existing) => format!("{existing}\n\n{state_block}"),
        None => state_block,
    })
}

/// 注:本文件原有的 `simple_roll()` 已于 2026-09-14 移除——激发概率的 roll 来源统一收敛到
/// `crate::services::prompt_kit::world_entry_roll()`(此前与 generate-raw 侧各自实现,
/// 来源不同导致同轮行为不可复现地分叉)。若需随机 roll,请调用该单点函数,勿再写一份。
#[cfg(test)]
#[path = "worldbook_tests.rs"]
mod tests;
