// 阶段 2 消息构建收尾（finalize_messages）：自 messages/context.rs 拆分，纯代码移动，逻辑不变。
use crate::agents::engine::{AgentEngine, AgentRunRequest, RunContext};
use crate::parsing::macros::{expand_macros_with_ext, MacroCtx, MacroExt};
use crate::services::prompt_kit::untrusted_boundary;

use super::context::CollectedCtx;
use super::{
    append_memory_notice, apply_inject_insertions, build_llm_messages_with_card,
    insert_memory_slot_at, insert_recall_slot_at, insert_summary_slot_at, trim_to_context,
    CardTexts, InjectInsertion, LiteraryTexts, PersonaTexts,
};

impl AgentEngine {
    /// 阶段 2「消息构建收尾」:基于收集的上下文组装 LLM 消息(系统提示 + 历史)、
    /// 注入运行时主提示词与 GENERATE/@INJECT 条目、按上下文窗口裁剪并统计发送侧
    /// 用量,最后把发送统计写入会话宏变量。结果写入 rctx.llm_messages。
    /// 对应 run_body 内「构建 LLM 消息」段的构建部分;L2 中层定位:上下文 → 可下发消息的转换。
    /// 返回本轮注入记忆槽的条目 id(供响应后 touch 衰减回写;未注入为空)。
    pub(in crate::agents::engine) fn finalize_messages(
        &self,
        req: &AgentRunRequest,
        session_id: &str,
        ctx: &CollectedCtx,
        rctx: &mut RunContext<'_>,
        recall_query_vec: Option<&[f32]>,
    ) -> Vec<i64> {
        self.finalize_messages_inner(req, session_id, ctx, rctx, recall_query_vec, false)
    }

    pub(in crate::agents::engine) fn finalize_messages_inner(
        &self,
        req: &AgentRunRequest,
        session_id: &str,
        ctx: &CollectedCtx,
        rctx: &mut RunContext<'_>,
        recall_query_vec: Option<&[f32]>,
        read_only: bool,
    ) -> Vec<i64> {
        // 反思失败建议(位置0):本轮初始构建时恒为空(未失败/未生成),后续失败才注入
        let is_st_preset_mode = ctx.inject_snapshot.mode
            == crate::services::prompt_inject_service::InjectMode::StPreset
            && ctx.inject_snapshot.st_preset.is_some();
        let mut scopes_guard = rctx.scopes.lock().unwrap_or_else(|e| e.into_inner());
        let (messages, mut protected_tail, mut st_history_start, mut post_history_start) =
            if let Some(doc) = ctx
                .inject_snapshot
                .st_preset
                .as_ref()
                .filter(|_| is_st_preset_mode)
            {
                let cg = crate::services::cache_guard::load(&self.compaction_data_dir());
                super::st_assemble::assemble_for_engine(
                    doc,
                    ctx,
                    &req.user_input,
                    session_id,
                    &self.model(),
                    rctx.session_vars,
                    rctx.assistant_vars,
                    &mut scopes_guard,
                    cg.enabled && cg.hoist_static_post_rules,
                    cg.enabled && cg.stabilize_at_depth,
                )
            } else {
                let (m, pt) = build_llm_messages_with_card(
                    &ctx.chara_name,
                    CardTexts {
                        description: &ctx.chara_desc,
                        personality: &ctx.personality,
                        scenario: &ctx.scenario,
                        mes_example: &ctx.mes_example,
                    },
                    PersonaTexts {
                        user_name: &ctx.user_name,
                        user_description: &ctx.user_description,
                        block: ctx.user_persona_block.as_deref(),
                    },
                    &req.user_input,
                    &ctx.world_constant,
                    &ctx.world_triggered,
                    &ctx.history_tuples,
                    &ctx.history_images,
                    ctx.custom_prompt.as_deref(),
                    Some(&ctx.inject_snapshot),
                    ctx.preset_tail.as_deref(),
                    &ctx.preset_tail_role,
                    None,
                    &ctx.reflect_advice_role,
                    rctx.session_vars,
                    rctx.assistant_vars,
                    Some(&mut *scopes_guard),
                    // 文学能力包(LIT-2/LIT-3/LIT-6):四段文本(全 None 时行为与加参数前一致)
                    LiteraryTexts {
                        default_suffix: ctx.literary_default_suffix,
                        tail: ctx.literary_tail,
                        note: ctx.literary_note,
                        style: ctx.literary_style,
                    },
                );
                (m, pt, None, None)
            };
        drop(scopes_guard);
        // 会话变量(session_vars 表):宏 {{setvar}}/{{addvar}} 写入、{{getvar}} 读取;
        // 展开过程中可能产生新变量,构建完成后写回持久化
        //
        // 同步落库让出 async worker(2026-09-16 性能批次 P-7):本函数由 async 的
        // `run` 直接调用,而 run 经 `tokio::spawn` 跑在 worker 上(api/chat.rs:329)。
        // 在此直接发同步 SQLite 写会卡住整个 worker(唯一写连接 + busy_timeout 最长 5s
        // + fsync),连带该 worker 上排队的其他请求停摆——这正是 `collect_context`
        // 早已用 spawn_blocking 规避、而此处漏掉的一处,属纪律不统一。
        // 用 `park_worker`:让出调度核心,语义与 spawn_blocking 等价而调用点保持同步
        // (顺序不变是本函数的硬要求:变量必须在本轮消息构建之后、下发之前落库)。
        if !read_only {
            crate::utils::blocking::park_worker(|| {
                self.sessions
                    .save_session_vars(session_id, rctx.session_vars);
            });
        }
        let mut llm_messages = messages;
        // 运行时主 Agent 提示词(AGENTS_RUNTIME.md)：仅在非 ST 预设或工具模式（AGENT/CUSTOM）下注入 system 开头；
        // 纯净 ST 预设角色扮演（FAST/DEEP，无工具）跳过注入以保持 100% 原生 ST 预设。
        let has_tools = matches!(req.mode.as_str(), "agent" | "custom");
        if !is_st_preset_mode || has_tools {
            let runtime_prompt = crate::utils::blocking::park_worker(|| {
                self.runtime_prompt.read_optional_for(has_tools)
            });
            match runtime_prompt {
                Ok(Some(rt)) => {
                    // 替换角色/用户宏为实际值(其余宏已在 build 阶段对 system 展开,此处仅做角色替换)
                    let rt = rt
                        .replace("{{char}}", &ctx.chara_name)
                        .replace("{{character_name}}", &ctx.chara_name)
                        .replace("{{user}}", &ctx.user_name)
                        .replace("{{user_name}}", &ctx.user_name);
                    if let Some(s0) = llm_messages.first_mut() {
                        if s0.role == "system" {
                            s0.content = format!("{}\n\n{}", rt.trim(), s0.content);
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(
                    error = error,
                    "运行时主 Agent 提示词读取失败，已回退其余提示词层"
                ),
            }
        }
        // 视觉验证纪律(视觉能力包 D4;修复批次改判据并收敛为共享实现):本轮工具面
        // 含任一图像工具(视觉三件 ∪ 截图,判据单一出处 `tool_sets::is_image_tool`)
        // 时追加到 system 末尾——要求模型「先描述看到的图像内容,再据此判断」。
        // 条件段:无图像工具时不出现(避免恒在文本干扰前缀缓存与 prompt 语义);
        // 判据与文案单一出处见 prompt_kit 实现,与 custom 工具节点共用。
        if let Some(s0) = llm_messages.first_mut() {
            if s0.role == "system" {
                crate::services::prompt_kit::append_vision_discipline_if_needed(
                    &mut s0.content,
                    &req.params.tools,
                );
            }
        }
        // 历史压缩摘要:独立 system 消息槽(缓存感知管线·改造 A)。
        // ST 预设模式下插在 `st_history_start`（静态系统头 + 前置规则之后、历史起始包裹之前），
        // 避免劈开 ST 预设头并完整保留静态前缀缓存；非 ST 模式沿用下标 1。
        if let Some(summary) = &ctx.history_summary {
            if insert_summary_slot_at(&mut llm_messages, summary, st_history_start) {
                if let Some(h) = st_history_start.as_mut() {
                    *h += 1;
                }
                if let Some(p) = post_history_start.as_mut() {
                    *p += 1;
                }
            }
        }
        // 跨会话记忆槽(落地项 2 + 升级工作流 B2):摘要槽之后、历史之前注入精选记忆。
        // inject_limit=0 等价关闭;character_id 为空或无选中记忆不插槽(与现状一致)。
        // 记忆集合未变时槽内容逐字节稳定(select_for_injection 排序键确定性),
        // touch 衰减回写延迟到响应主体生成之后,不影响本轮已构建内容。
        // B2 通道 2:按当前用户输入检索召回,作为尾部独立 system 消息追加(条数上限
        // RECALL_LIMIT,且只注入通道 1 未包含的条目);字符预算超限时截断并在槽内
        // 加一行显式提示(不静默丢弃)。
        let mut memory_touched: Vec<i64> = Vec::new();
        let settings = self.settings_snapshot();
        let inject_limit = settings.memory_inject_limit as usize;
        let char_budget = settings.memory_inject_char_budget as usize;
        if inject_limit > 0 && !req.character_id.trim().is_empty() {
            // 记忆读取(全量 list + 按 id 批量取向量)是同步 SQLite 读,同样让出 worker
            // (2026-09-16 性能批次 P-7:与上方 save_session_vars 同因)。
            let (entries, entry_vecs) = crate::utils::blocking::park_worker(|| {
                let entries = self.memory.list(&req.character_id);
                let entry_vecs: std::collections::HashMap<i64, Vec<f32>> = match recall_query_vec {
                    Some(_) => {
                        let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
                        self.memory.get_vectors(&ids)
                    }
                    None => std::collections::HashMap::new(),
                };
                (entries, entry_vecs)
            });
            let picked =
                crate::services::memory_service::select_for_injection(&entries, inject_limit);
            let picked_ids: Vec<i64> = picked.iter().map(|e| e.id).collect();
            // 通道 1+2 合计字符预算:先按序收通道 1,再收通道 2,超预算截断
            let mut used = 0usize;
            let mut truncated = false;
            let mut contents: Vec<String> = Vec::new();
            for e in &picked {
                if char_budget > 0 && used + e.content.chars().count() > char_budget {
                    truncated = true;
                    break;
                }
                used += e.content.chars().count();
                contents.push(e.content.clone());
            }
            // 通道 2:预算剩余时召回(预算 0 = 不限制;截断后即停止,避免槽无限增长)
            // Phase 3:查询向量由调用方(async 上下文)预先算好传入;
            // 有向量则「向量×0.7 + Jaccard×0.3」混合打分,无则纯 Jaccard。
            let mut recall_contents: Vec<String> = Vec::new();
            let mut recall_ids: Vec<i64> = Vec::new();
            if !truncated {
                // entry_vecs 已在上方与 entries 同批取出(P-7:避免在 worker 上同步读库)
                let recalled = crate::services::memory_service::select_recall_hybrid(
                    &entries,
                    &req.user_input,
                    crate::services::memory_service::RECALL_LIMIT,
                    &picked_ids,
                    recall_query_vec,
                    &entry_vecs,
                );
                for e in recalled {
                    if char_budget > 0 && used + e.content.chars().count() > char_budget {
                        truncated = true;
                        break;
                    }
                    used += e.content.chars().count();
                    recall_contents.push(e.content.clone());
                    recall_ids.push(e.id);
                }
            }
            let notice = truncated.then_some("(记忆条目因字符预算超限被截断,未全部注入)");
            let mut memory_slot_inserted = false;
            if insert_memory_slot_at(&mut llm_messages, &contents, st_history_start) {
                memory_slot_inserted = true;
                memory_touched = picked.iter().take(contents.len()).map(|e| e.id).collect();
                if let Some(p) = post_history_start.as_mut() {
                    *p += 1;
                }
            }
            // 通道 2 尾部追加:ST 预设模式下插在 `post_history_start`（历史末尾、破限/预填之前），
            // 避免压过预设尾部破限与预填；非 ST 模式沿用数组末尾。
            if insert_recall_slot_at(
                &mut llm_messages,
                &recall_contents,
                notice,
                post_history_start,
            ) {
                memory_touched.extend(recall_ids);
                if let Some(p) = post_history_start.as_mut() {
                    *p += 1;
                }
            } else if truncated && memory_slot_inserted {
                // 通道 2 无可注入条目但通道 1 被截断:提示兜底写入记忆槽,不静默丢弃
                append_memory_notice(&mut llm_messages, notice.unwrap_or_default());
            }
        }
        // 结构化记忆表格注入(Phase 3.1):插在最新用户消息之前的尾部 system 槽，兼顾前缀缓存与近因注意力；
        // ST 预设模式下限定在 `..post_history_start` 范围内定位最新历史用户消息，不越界落到破限/续写之后。
        if let Some(mt_block) = &ctx.memory_table_block {
            let search_end = post_history_start
                .map(|p| p.min(llm_messages.len()))
                .unwrap_or(llm_messages.len());
            let at = llm_messages[..search_end]
                .iter()
                .rposition(|m| m.role == "user")
                .unwrap_or(search_end);
            llm_messages.insert(
                at,
                crate::models::types::LlmMessage::plain("system", mt_block),
            );
            if let Some(p) = post_history_start.as_mut() {
                if at <= *p {
                    *p += 1;
                }
            }
        }
        // GENERATE 注入(ST-Prompt-Template 兼容):BEFORE 拼到 system 开头(角色内容之前,
        // 运行时主提示词之后,保持系统契约首位);AFTER 拼到 system 末尾(计入 protected_tail,
        // 防上下文裁剪先于注入被切掉)。
        if !ctx.generate_before.is_empty() || !ctx.generate_after.is_empty() {
            if let Some(s0) = llm_messages.first_mut() {
                if s0.role == "system" {
                    if !ctx.generate_after.is_empty() {
                        let tail = ctx.generate_after.join("\n\n");
                        protected_tail += tail.chars().count();
                        s0.content.push_str(&format!("\n\n{tail}"));
                    }
                    if !ctx.generate_before.is_empty() {
                        let head = ctx.generate_before.join("\n\n");
                        s0.content = format!("{head}\n\n{}", s0.content);
                    }
                }
            }
        }
        // @INJECT / GENERATE:idx / GENERATE:REGEX 与 C7 世界书 @D(position=4) 精确消息插入:
        // 在上下文裁剪之前应用(位置以构建期消息数组为准;裁剪后再插入会被切掉或定位漂移)。
        let mut all_insertions = ctx.inject_insertions.clone();
        if !is_st_preset_mode {
            let need_depth_macro = !ctx.world_at_depth.is_empty()
                || !ctx.card_post_history.trim().is_empty()
                || ctx.author_note.as_ref().is_some_and(|an| {
                    an.enabled && !an.content.trim().is_empty() && an.interval > 0
                });
            if need_depth_macro {
                let mut scopes_guard = rctx.scopes.lock().unwrap_or_else(|e| e.into_inner());
                let mut depth_mctx = MacroCtx {
                    character_name: &ctx.chara_name,
                    character_description: &ctx.chara_desc,
                    user_name: &ctx.user_name,
                    user_description: &ctx.user_description,
                    user_input: &req.user_input,
                    personality: &ctx.personality,
                    scenario: &ctx.scenario,
                    mes_example: &ctx.mes_example,
                    history: &ctx.history_tuples,
                    vars: rctx.session_vars,
                    assistant_vars: Some(rctx.assistant_vars),
                    scopes: Some(&mut *scopes_guard),
                    user_avatar_path: &ctx.macro_meta.user_avatar_path,
                    char_avatar_path: &ctx.macro_meta.char_avatar_path,
                    last_swipe_id: ctx.macro_meta.last_swipe_id,
                    current_swipe_id: ctx.macro_meta.current_swipe_id,
                };
                let mut depth_ext = MacroExt::default();
                ctx.macro_meta.apply_to_ext(&mut depth_ext);
                for inj in &ctx.world_at_depth {
                    let Some(d) = inj.at_depth else { continue };
                    let expanded =
                        expand_macros_with_ext(&inj.text, &mut depth_mctx, &depth_ext, false);
                    if expanded.trim().is_empty() {
                        continue;
                    }
                    all_insertions.push((
                        InjectInsertion::Depth {
                            depth: d.max(0) as usize,
                            role: inj.role.clone(),
                        },
                        untrusted_boundary("world_book", &expanded),
                    ));
                }
                if !ctx.card_post_history.trim().is_empty() {
                    let expanded_phi = expand_macros_with_ext(
                        &ctx.card_post_history,
                        &mut depth_mctx,
                        &depth_ext,
                        false,
                    );
                    if !expanded_phi.trim().is_empty() {
                        all_insertions.push((
                            InjectInsertion::Depth {
                                depth: 0,
                                role: "system".to_string(),
                            },
                            expanded_phi,
                        ));
                    }
                }
                if let Some(an) = ctx.author_note.as_ref() {
                    let turn = ctx
                        .history_tuples
                        .iter()
                        .filter(|(r, _)| r == "user")
                        .count() as u32;
                    if an.enabled
                        && !an.content.trim().is_empty()
                        && an.interval > 0
                        && (an.interval == 1 || turn.is_multiple_of(an.interval))
                    {
                        let expanded =
                            expand_macros_with_ext(&an.content, &mut depth_mctx, &depth_ext, false);
                        if !expanded.trim().is_empty() {
                            let cg =
                                crate::services::cache_guard::load(&self.compaction_data_dir());
                            let eff_depth = if cg.enabled && cg.stabilize_at_depth && an.depth >= 2
                            {
                                0
                            } else {
                                an.depth as usize
                            };
                            all_insertions.push((
                                InjectInsertion::Depth {
                                    depth: eff_depth,
                                    role: an.role.clone(),
                                },
                                expanded,
                            ));
                        }
                    }
                }
            }
        }
        if !all_insertions.is_empty() {
            apply_inject_insertions(&mut llm_messages, &all_insertions);
        }
        // Phase 3 Continue:在待续写 assistant 后追加轻量 user 续写指令,避免不支持 assistant
        // prefill 的上游模型(Claude thinking/DeepSeek-R1/Responses)拒单或复读。
        if req.continue_assistant_id.is_some() {
            llm_messages.push(crate::models::types::LlmMessage::plain(
                "user",
                super::trim::CONTINUE_USER_PROMPT,
            ));
        }
        // 按上下文窗口裁剪历史(始终保留角色系统提示;从最旧消息起丢弃;
        // system 超限时优先保留尾部注入块 protected_tail)
        let send_chars = {
            let mut ts = self.token_service.lock().unwrap_or_else(|e| e.into_inner());
            // 裁剪内部已算过最终 total 与 chars,直接复用,避免裁完再全量重扫。
            let (context_tokens, send_chars) = trim_to_context(
                &mut llm_messages,
                req.max_context_tokens,
                &mut ts,
                &self.model(),
                protected_tail,
            );
            rctx.total_usage.context_tokens = context_tokens;
            send_chars
        };
        // 发送统计(ST-Prompt-Template 兼容):LAST_SEND_TOKENS / LAST_SEND_CHARS 记入
        // 会话宏变量,供模板 `{{getvar::LAST_SEND_TOKENS}}` 读取。写入宏表而非变量树,
        // 避免污染 {{format_message_variable}} 的状态输出(原版即「不参与树渲染的特殊变量」)。
        self.record_send_stats(
            rctx.session_vars,
            rctx.total_usage.context_tokens,
            send_chars,
            session_id,
        );
        crate::services::cache_guard::record_sent_messages_with_boundary(
            session_id,
            &llm_messages,
            post_history_start,
        );
        *rctx.llm_messages = llm_messages;
        memory_touched
    }
}
