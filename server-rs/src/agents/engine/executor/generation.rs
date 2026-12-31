// 生成执行：计算器启发式工具触发、单次流式生成与 AGENT 模式工具循环
// （C-2F-2 自 executor.rs 纯搬运，逻辑不变）。
use super::super::*;
use super::heal::{
    doubled_heal_budget, heal_budget_for, is_truncated_tool_call_error, truncation_heal_cause,
};
use super::ExecutorResult;
use std::sync::atomic::{AtomicI64, Ordering};

/// 进程级 LLM 请求快照序号(单调递增;第四点·主题 A 的 llm_requests.seq 用,
/// 跨 run 也单调,比「run 内自增」更强,prune 按 id 删除不受影响)。
static LLM_REQUEST_SEQ: AtomicI64 = AtomicI64::new(0);

/// 工具来源串(`builtin`/`plugin`/`mcp`;PLGM 3.3 的 SSE 工具事件 origin 字段填充)。
/// 未注册/未知工具返回 None(字段随 `skip_serializing_if` 省略,旧客户端零变化)。
pub(crate) fn tool_origin_str(
    registry: &crate::tools::registry::ToolRegistry,
    name: &str,
) -> Option<String> {
    registry.get(name).map(|_| "builtin".to_string())
}

/// 工具触发(每个生成周期最多一次;失败不致命)
#[allow(clippy::too_many_arguments)]
pub(crate) async fn maybe_run_tool(
    engine: &AgentEngine,
    state_machine: &mut StateMachine,
    tool_triggered: &mut bool,
    agent_session_id: &str,
    session_id: &str,
    user_input: &str,
    tool_ctx: &ToolContext,
    llm_messages: &mut Vec<LlmMessage>,
    tx: &mpsc::Sender<SseEvent>,
    abort: &watch::Receiver<bool>,
    flag: &AbortFlag,
) -> Result<(), String> {
    if *tool_triggered || !looks_like_calculation(user_input) {
        return Ok(());
    }
    *tool_triggered = true;
    state_machine.transition_best_effort(AgentState::ToolCall, session_id);
    let _ = engine
        .agent_sessions
        .update(agent_session_id, Some("tool_call"), None, None, None);
    let expression = extract_expression(user_input);
    send_event(
        SseEvent::ToolCall {
            name: "calculator".into(),
            input: json!({ "expression": expression }),
            call_id: None,
            render_kind: Some("generic".into()),
            origin: tool_origin_str(&engine.tool_registry, "calculator"),
        },
        tx,
        abort,
        flag,
    )
    .await?;

    let start = std::time::Instant::now();
    let output: Value = match engine
        .tool_registry
        .execute(
            "calculator",
            &json!({ "expression": expression }).to_string(),
            tool_ctx.clone(),
        )
        .await
    {
        Ok(r) => serde_json::from_str(&r).unwrap_or(Value::Null),
        Err(e) => {
            let _ = send_event(
                step_evt("工具调用失败,改用直接生成", Some(e.clone()), None, None),
                tx,
                abort,
                flag,
            )
            .await;
            json!({ "error": e })
        }
    };
    let _ = engine.agent_sessions.add_tool_call(
        agent_session_id,
        "calculator",
        json!({ "expression": expression }),
        output.clone(),
        start.elapsed().as_millis() as i64,
        // 直算路径无回退快照(calculator 非写工具)
        None,
    );
    send_event(
        SseEvent::ToolResult {
            name: "calculator".into(),
            output: output.clone(),
            call_id: None,
            render_kind: Some("generic".into()),
            origin: tool_origin_str(&engine.tool_registry, "calculator"),
            snapshot_id: None,
        },
        tx,
        abort,
        flag,
    )
    .await?;
    // 计算结果回填到 LLM 消息(否则模型看不到结果,只能瞎猜答案,工具对提示无实际作用)。
    // 以 user 角色的中性旁白注入,让模型当作「外部提供的事实」而非自己的发言,
    // 避免「[计算器结果]」元文本污染正文、破坏角色扮演沉浸感。
    if let Some(result) = output.get("result") {
        llm_messages.push(LlmMessage {
            role: "user".into(),
            content: format!("(旁白:计算结果为 {result})"),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
            images: Vec::new(),
        });
    }
    state_machine.transition_best_effort(AgentState::Executing, session_id);
    let _ = engine
        .agent_sessions
        .update(agent_session_id, Some("executing"), None, None, None);
    Ok(())
}

/// 流式执行 LLM 生成(与 Node 版 executor.ts executeGeneration 对齐)
/// pub(crate):任务引擎 custom 模式(批次 4.3b)按步骤直调;聊天路径行为不变。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_generation(
    engine: &AgentEngine,
    session_id: &str,
    run_id: &str,
    messages: &[LlmMessage],
    params: &GenerationParams,
    tx: &mpsc::Sender<SseEvent>,
    abort: &watch::Receiver<bool>,
    flag: &AbortFlag,
    emit_tokens: bool,
    emit_reasoning: bool,
    live_usage: Option<&mut TokenUsage>,
) -> Result<ExecutorResult, EngineError> {
    execute_generation_with_overrides(
        engine,
        session_id,
        run_id,
        messages,
        params,
        tx,
        abort,
        flag,
        emit_tokens,
        emit_reasoning,
        live_usage,
        crate::agents::engine::types::GenerationExecutionOverrides::default(),
    )
    .await
}

/// 流式执行 LLM 生成（支持外部零密钥发包钩子桥的执行期覆写：跳过内置防路由二次叠加 / 省略 stream_options）。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_generation_with_overrides(
    engine: &AgentEngine,
    session_id: &str,
    run_id: &str,
    messages: &[LlmMessage],
    params: &GenerationParams,
    tx: &mpsc::Sender<SseEvent>,
    abort: &watch::Receiver<bool>,
    flag: &AbortFlag,
    // 是否把正文增量透出为 Token 事件(RPFLOW-1):草稿步/归档步等隐藏步骤传 false,
    // 产物不进消息气泡;工具调用/重试等其余事件照常透出。
    emit_tokens: bool,
    // 是否把思考正文增量透出为 Reasoning 事件(TMSHOW-1):仅任务侧 true。
    // 聊天侧恒 false —— 推理链的渲染契约由 Step 事件承担,本批不动角色扮演观感。
    emit_reasoning: bool,
    // 流中断时保留已经上报的用量。
    mut live_usage: Option<&mut TokenUsage>,
    exec_overrides: crate::agents::engine::types::GenerationExecutionOverrides,
) -> Result<ExecutorResult, EngineError> {
    // LLM 请求快照(第四点·主题 A):开关开启时,把真正下发的完整消息数组落盘,
    // 供回放/调试「模型到底看到了什么」。失败仅告警,不阻塞生成。
    // seq 总是分配:缓存观测(usage 落库)不依赖快照开关。
    let seq = LLM_REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);

    // 连接器按本次调用的 connection_id 解析(二维批次 5b):None = 默认连接(5b 之前
    // 的读锁快照口径不变);节点级连接由 `resolve_connector` 单点解析,两条执行路径共用。
    // (先于快照与拆分解析:大图拆分要以目标连接的 image_auto_split 能力位为准。)
    let (connector, resolved_model) = engine
        .resolve_connector(params.connection_id.as_deref())
        .await?;

    let rg_cfg = engine.route_guard_snapshot();
    // 严格副请求隔离：保缓存微扰与体检仅作用于角色扮演主聊天正文流（跳过任务与草稿/归档/反思）
    let is_main_rp_reply = emit_tokens;

    // 大图自动拆分(视觉能力包 D3):目标连接勾了 `image_auto_split` 且本轮带图时,
    // 把超阈值图像替换为「总览 + 行/列块」(派生块走磁盘缓存)。图像解码/重编码是
    // CPU 重活,park_worker 让出 async worker;未勾选/无图时零拷贝走原引用。
    let mut prepared: Option<Vec<LlmMessage>> = if connector.capabilities().image_auto_split
        && messages.iter().any(|m| !m.images.is_empty())
    {
        let mut v = messages.to_vec();
        crate::utils::blocking::park_worker(|| engine.images.expand_for_auto_split(&mut v));
        Some(v)
    } else {
        None
    };
    let native_effort = crate::connectors::openai_compatible::route_probe::NativeEffortGuide::parse(
        &rg_cfg.native_effort_guide,
    );
    let context_armor = crate::connectors::openai_compatible::route_probe::ContextArmorMode::parse(
        &rg_cfg.context_armor,
    );
    let apply_builtin_guard = is_main_rp_reply && !exec_overrides.skip_builtin_route_guard;
    if apply_builtin_guard {
        let guard_opts = crate::connectors::openai_compatible::route_probe::OutgoingGuardOptions {
            session_id,
            session_salt_mode:
                crate::connectors::openai_compatible::route_probe::SessionSaltMode::parse(
                    &rg_cfg.session_salt_mode,
                ),
            native_effort_guide: native_effort,
            context_armor,
            strip_untrusted_shells: params.tools.is_empty(),
            system_demote: rg_cfg.system_demote,
            perturb_mode: crate::connectors::openai_compatible::route_probe::PerturbMode::parse(
                &rg_cfg.perturb_mode,
            ),
        };
        let base_slice = prepared.as_deref().unwrap_or(messages);
        if let Some(guarded) =
            crate::connectors::openai_compatible::route_probe::apply_outgoing_route_guard(
                base_slice,
                &guard_opts,
            )
        {
            prepared = Some(guarded);
        }
    }
    let messages: &[LlmMessage] = prepared.as_deref().unwrap_or(messages);

    {
        // 设置快照:不留锁跨 await(锁在 settings_snapshot 内即释放)
        let log_enabled = engine.settings_snapshot().llm_request_log;
        if log_enabled {
            // 图像 data URL 可达数十 MB(视觉能力包 D2):快照只留文字与图像引用元数据,
            // 清空 data_url 再序列化——排查「模型看到了什么文字/哪张图」不需要重复存像素
            // (像素真身在 DATA_DIR/images/,按引用可复现;拆分标注 label 保留,便于诊断)。
            let mut log_messages = messages.to_vec();
            for m in &mut log_messages {
                for img in &mut m.images {
                    img.data_url.clear();
                }
            }
            if let Ok(payload) = serde_json::to_string(&log_messages) {
                if let Err(e) = engine.sessions.save_llm_request(
                    session_id,
                    run_id,
                    seq,
                    &payload,
                    &engine.model(),
                ) {
                    tracing::warn!(error = e, "LLM 请求快照落库失败");
                }
            }
        }
    }
    let mut content = String::new();
    let mut usage = TokenUsage::default();
    // 按 index 聚合后的完整工具调用(由连接器在流结束时输出)
    let mut tool_calls: Vec<ToolCallArgs> = Vec::new();
    // 思考模式推理内容(多轮工具调用需随 assistant 消息回传)
    let mut reasoning = String::new();
    // 上游 finish_reason(stop/length 等;可观测性问题①):聚合到 ExecutorResult,
    let mut finish_reason: Option<String> = None;
    let mut route_tracker = if is_main_rp_reply && rg_cfg.diagnostics_enabled {
        Some(super::super::route_health::RouteHealthTracker::new(
            resolved_model.clone(),
        ))
    } else {
        None
    };

    let mut run_params = params.clone();
    // 洁净线协议对齐：不再在底栏留「默认」时静默强塞 `reasoning_effort: "high"`（会与顶行
    // `EFFORT LEVEL: 0.20` 互相打架；实测 ST 对自定义端点默认不下发 `reasoning_effort`）。
    // 用户在聊天底栏显式选择 低/中/高 时仍严格按用户选择下发。
    let pg_guard_active = apply_builtin_guard
        && (context_armor
            != crate::connectors::openai_compatible::route_probe::ContextArmorMode::Off
            || native_effort
                != crate::connectors::openai_compatible::route_probe::NativeEffortGuide::Off);
    if pg_guard_active {
        if let Some(min_max) =
            crate::connectors::openai_compatible::route_probe::gemini_anti_route_min_max_tokens(
                &resolved_model,
            )
        {
            if run_params.max_tokens < min_max {
                run_params.max_tokens = min_max;
            }
        }
    }
    if apply_builtin_guard && rg_cfg.stream_tool_carrier && run_params.tools.is_empty() {
        run_params
            .tools
            .push(crate::connectors::openai_compatible::route_probe::stream_carrier_tool());
        run_params.tool_choice = crate::models::types::ToolChoice::None;
    }
    let wire_escape = apply_builtin_guard && rg_cfg.wire_json_escape;
    let omit_stream_options = pg_guard_active || exec_overrides.force_omit_stream_options;

    let (chunk_tx, mut chunk_rx) = mpsc::unbounded_channel();
    let generate = crate::connectors::openai_compatible::route_probe::with_wire_options(
        wire_escape,
        omit_stream_options,
        connector.generate_stream(messages, run_params, abort.clone(), chunk_tx),
    );
    tokio::pin!(generate);
    let mut generation_result = None;

    loop {
        tokio::select! {
            result = &mut generate, if generation_result.is_none() => {
                generation_result = Some(result);
            }
            chunk = chunk_rx.recv() => match chunk {
                Some(chunk) => {
                    if let Some(tr) = route_tracker.as_mut() {
                        observe_route_chunk(tr, &chunk);
                    }
                    if process_chunk(chunk, &mut content, &mut reasoning, &mut tool_calls, &mut usage, live_usage.as_deref_mut(), &mut finish_reason, &engine.tool_registry, tx, abort, flag, emit_tokens, emit_reasoning).await? {
                        return Ok(ExecutorResult { content, usage, interrupted: true, tool_calls, reasoning, finish_reason, budget_stopped: false, stop: None, route_health: None });
                    }
                }
                None => {
                    if generation_result.is_none() {
                        generation_result = Some((&mut generate).await);
                    }
                    break;
                }
            }
        }
        if generation_result.is_some() && chunk_rx.is_empty() {
            break;
        }
    }
    if let Some(Err(e)) = generation_result {
        if *abort.borrow() {
            return Ok(ExecutorResult {
                content,
                usage,
                interrupted: true,
                tool_calls,
                reasoning,
                finish_reason,
                budget_stopped: false,
                stop: None,
                route_health: None,
            });
        }
        // 连接器失败:分类原样带出(不丢分类信息)
        return Err(EngineError::Llm(e));
    }

    // 缓存观测落库(缓存感知管线):每轮请求的命中/未命中 token 记入 llm_requests,
    // 与快照开关解耦;失败仅告警,不影响生成结果。
    if let Err(e) = engine.sessions.save_llm_cache_usage(
        session_id,
        run_id,
        seq,
        &engine.model(),
        usage.prompt_tokens,
        usage.completion_tokens,
        usage.prompt_cache_hit_tokens,
        usage.prompt_cache_miss_tokens,
    ) {
        tracing::warn!(error = e, "LLM 缓存统计落库失败");
    }

    let route_health = route_tracker.map(|tr| tr.finalize());
    Ok(ExecutorResult {
        content,
        usage,
        interrupted: *abort.borrow(),
        tool_calls,
        reasoning,
        finish_reason,
        budget_stopped: false,
        stop: None,
        route_health,
    })
}

fn observe_route_chunk(
    tr: &mut super::super::route_health::RouteHealthTracker,
    chunk: &LlmStreamChunk,
) {
    match chunk {
        LlmStreamChunk::ResponseMeta {
            response_model,
            response_id,
            system_fingerprint,
            has_thought_signature,
        } => tr.on_meta(
            response_model.clone(),
            response_id.clone(),
            system_fingerprint.clone(),
            *has_thought_signature,
        ),
        LlmStreamChunk::Token(t) => tr.on_token(t),
        LlmStreamChunk::Reasoning(r) => tr.on_reasoning(r),
        LlmStreamChunk::Usage {
            completion_tokens,
            reasoning_tokens,
            ..
        } => tr.on_usage(*completion_tokens, *reasoning_tokens),
        LlmStreamChunk::Finish { reason } => tr.on_finish(reason),
        LlmStreamChunk::ToolCall(_) | LlmStreamChunk::Retry { .. } => {}
    }
}

/// 把一段用量并入累计(TMR3-L1 的单一累加实现:返回体入账、失败尝试补记、
/// 外部实时累加器三处共用,避免字段遗漏)。
pub(crate) fn add_usage(dst: &mut TokenUsage, src: &TokenUsage) {
    dst.prompt_tokens += src.prompt_tokens;
    dst.completion_tokens += src.completion_tokens;
    dst.total_tokens += src.total_tokens;
    dst.context_tokens += src.context_tokens;
    dst.prompt_cache_hit_tokens += src.prompt_cache_hit_tokens;
    dst.prompt_cache_miss_tokens += src.prompt_cache_miss_tokens;
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn process_chunk(
    chunk: LlmStreamChunk,
    content: &mut String,
    reasoning: &mut String,
    tool_calls: &mut Vec<ToolCallArgs>,
    usage: &mut TokenUsage,
    // 外部实时累加器(TMR3-L1):说明见 execute_generation 的同名参数。
    live_usage: Option<&mut TokenUsage>,
    finish_reason: &mut Option<String>,
    registry: &crate::tools::registry::ToolRegistry,
    tx: &mpsc::Sender<SseEvent>,
    abort: &watch::Receiver<bool>,
    flag: &AbortFlag,
    // 是否透出 Token 事件(RPFLOW-1;草稿/归档等隐藏步骤传 false)
    emit_tokens: bool,
    // 是否透出思考正文增量(TMSHOW-1;仅任务侧传 true)
    emit_reasoning: bool,
) -> Result<bool, String> {
    if *abort.borrow() {
        return Ok(true);
    }
    match chunk {
        LlmStreamChunk::Token(text) => {
            content.push_str(&text);
            if emit_tokens {
                send_event(SseEvent::Token { text }, tx, abort, flag).await?;
            }
        }
        LlmStreamChunk::Reasoning(rc) => {
            reasoning.push_str(&rc);
            // TMSHOW-1:思考正文此前在此丢弃(只留局部变量供回灌与截断自愈判断)。
            // 任务侧需要它落轨迹表供前端渲染;聊天侧透传关闭,推理链渲染契约不变。
            if emit_reasoning {
                send_event(SseEvent::Reasoning { text: rc }, tx, abort, flag).await?;
            }
        }
        LlmStreamChunk::ToolCall(call) => {
            if !call.id.is_empty() && !call.name.is_empty() {
                tool_calls.push(call.clone());
            }
            send_event(
                SseEvent::ToolCall {
                    name: if call.name.is_empty() {
                        "unknown".into()
                    } else {
                        call.name.clone()
                    },
                    input: Value::String(call.arguments),
                    call_id: (!call.id.is_empty()).then_some(call.id),
                    render_kind: crate::tools::registry::render_kind_for(&call.name)
                        .map(|s| s.to_string()),
                    origin: tool_origin_str(registry, &call.name),
                },
                tx,
                abort,
                flag,
            )
            .await?;
        }
        LlmStreamChunk::Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens,
            prompt_cache_hit_tokens,
            prompt_cache_miss_tokens,
            ..
        } => {
            let delta = TokenUsage {
                prompt_tokens,
                completion_tokens,
                total_tokens,
                context_tokens: 0,
                prompt_cache_hit_tokens,
                prompt_cache_miss_tokens,
            };
            add_usage(usage, &delta);
            if let Some(live) = live_usage {
                add_usage(live, &delta);
            }
        }
        // 区分「正常收尾(stop)」与「max_tokens 截断(length)」;聊天引擎不据此动作
        LlmStreamChunk::Finish { reason } => *finish_reason = Some(reason),
        // 连接器重试提示(HB-4,2026-09-18):透出为顶层 Retry 事件,界面显示
        // 「正在重试 (n/m)…」。此前重试只写 tracing,用户看到的是「停几十秒
        // 然后报错」的无解释等待。非终态事件,落到这里即视为可继续的普通块。
        LlmStreamChunk::Retry {
            attempt,
            max,
            reason,
        } => {
            send_event(
                SseEvent::Retry {
                    attempt,
                    max,
                    reason,
                },
                tx,
                abort,
                flag,
            )
            .await?;
        }
        LlmStreamChunk::ResponseMeta { .. } => {}
    }
    Ok(false)
}

pub(crate) fn trim_round_history(
    engine: &AgentEngine,
    session_id: &str,
    round: usize,
    llm_messages: &mut [LlmMessage],
) {
    if !llm_messages.iter().any(|m| m.role == "tool") {
        return;
    }
    let (keep_rounds, budget_tokens) = {
        // 设置快照:不留锁跨 await
        let s = engine.settings_snapshot();
        (
            s.tool_history_keep_rounds as usize,
            s.tool_history_budget_tokens,
        )
    };
    let summarized_count = |msgs: &[LlmMessage]| {
        msgs.iter()
            .filter(|m| m.content.starts_with(TOOL_HISTORY_SUMMARY_PREFIX))
            .count()
    };
    let before = summarized_count(llm_messages);
    let model = engine.model();
    let outcome = {
        let mut ts = engine
            .token_service
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if budget_tokens == 0
            || ts.count_message_tokens(llm_messages, &model) <= i64::from(budget_tokens)
        {
            return;
        }
        super::super::messages::trim_tool_history(
            llm_messages,
            keep_rounds,
            budget_tokens,
            &mut ts,
            &model,
        )
    };
    let after = summarized_count(llm_messages);
    if after > before || outcome.reclaimed_argument_rounds > 0 {
        tracing::info!(
            session_id = session_id.to_string(),
            newly_summarized = after.saturating_sub(before),
            reclaimed_argument_rounds = outcome.reclaimed_argument_rounds,
            keep_rounds = keep_rounds,
            budget_tokens = budget_tokens,
            total_tokens = outcome.total_tokens,
            "工具循环历史回灌截断(旧轮 tool 结果/参数已摘要化)"
        );
    }
    // 未能收敛必须可诊断,不能静默(2026-09-14):体量超过预算闸门可压缩范围
    // 时继续跑下去会持续放大 prompt,最终表现为任务长时间不收敛、token 失控。
    if !outcome.converged {
        tracing::warn!(
            session_id = session_id.to_string(),
            round = round,
            budget_tokens = budget_tokens,
            total_tokens = outcome.total_tokens,
            "工具历史压缩后仍超预算:单轮体量过大,上下文可能持续膨胀"
        );
    }
}

/// 只在明确收到不可用的截断结果时调整预算一次。网络错误不自动重发。
/// 最后一轮由调用方累计，先前尝试和中途失败的实际消耗在这里记录。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn generate_round(
    engine: &AgentEngine,
    session_id: &str,
    run_id: &str,
    llm_messages: &[LlmMessage],
    params: &GenerationParams,
    tx: &mpsc::Sender<SseEvent>,
    abort: &watch::Receiver<bool>,
    flag: &AbortFlag,
    emit_tokens: bool,
    emit_reasoning: bool,
    total_usage: &mut TokenUsage,
) -> Result<ExecutorResult, EngineError> {
    let mut attempt_params = params.clone();
    let mut healed: Option<String> = None;
    let result = loop {
        let mut attempt_usage = TokenUsage::default();
        let one = execute_generation(
            engine,
            session_id,
            run_id,
            llm_messages,
            &attempt_params,
            tx,
            abort,
            flag,
            emit_tokens,
            emit_reasoning,
            Some(&mut attempt_usage),
        )
        .await;
        if one.is_err() {
            add_usage(total_usage, &attempt_usage);
        }
        if healed.is_some() || *abort.borrow() {
            break one;
        }
        match one {
            Ok(res) => {
                let Some(cause) = truncation_heal_cause(&res) else {
                    break Ok(res);
                };
                // 中断轮不自愈(用户停止语义优先;interrupted 时 finish_reason
                // 也可能残留 length,不得误判)
                if res.interrupted {
                    break Ok(res);
                }
                let (next_budget, detail) = {
                    let Some(budget) = heal_budget_for(&res, attempt_params.max_tokens) else {
                        break Ok(res);
                    };
                    (
                        budget,
                        format!(
                            "{cause},输出上限 {}→{budget} 重发",
                            attempt_params.max_tokens
                        ),
                    )
                };
                tracing::info!(
                    session_id = session_id.to_string(),
                    cause = cause.clone(),
                    max_tokens = attempt_params.max_tokens,
                    retry_max_tokens = next_budget,
                    "工具循环单轮截断,执行单次重试(截断自愈)"
                );
                let _ = send_event(
                    step_evt("截断自愈", Some(detail), None, None),
                    tx,
                    abort,
                    flag,
                )
                .await;
                add_usage(total_usage, &res.usage);
                if *abort.borrow() {
                    return Err(EngineError::Interrupted);
                }
                healed = Some(cause);
                attempt_params.max_tokens = next_budget;
                continue;
            }
            Err(e) => {
                if !is_truncated_tool_call_error(e.message()) {
                    break Err(e);
                }
                // Err 形态拿不到本轮结果(连接器流尾校验失败),
                // 只能沿用「翻倍 + 封顶」;None = 已封顶 → 透出原错误
                let Some(next_budget) = doubled_heal_budget(attempt_params.max_tokens) else {
                    break Err(e);
                };
                tracing::info!(
                    session_id = session_id.to_string(),
                    max_tokens = attempt_params.max_tokens,
                    retry_max_tokens = next_budget,
                    "工具调用参数 JSON 截断,提高输出上限原样重发(截断自愈)"
                );
                let _ = send_event(
                    step_evt(
                        "截断自愈",
                        Some(format!(
                            "工具参数 JSON 截断,输出上限 {}→{next_budget} 重发",
                            attempt_params.max_tokens
                        )),
                        None,
                        None,
                    ),
                    tx,
                    abort,
                    flag,
                )
                .await;
                if *abort.borrow() {
                    return Err(EngineError::Interrupted);
                }
                healed = Some("工具参数 JSON 截断".into());
                attempt_params.max_tokens = next_budget;
                continue;
            }
        }
    };
    // Err 传播前包装截断错误文案(问题③):自愈重发仍失败时,错误带「截断」定性,
    match result {
        Ok(r) => Ok(r),
        Err(e) => {
            if let Some(h) = healed {
                let detail = format!("{h}，重试仍失败：{e}");
                // 包装截断定性文案:分类保持原错误分类(截断不是新的失败类型)
                return Err(match e {
                    EngineError::Llm(e) => {
                        EngineError::Llm(crate::models::llm_error::LlmError::new(e.kind(), detail))
                    }
                    EngineError::Interrupted => EngineError::Interrupted,
                    _ => EngineError::Internal(detail),
                });
            }
            Err(e)
        }
    }
}
