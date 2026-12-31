mod guard;
mod round;

pub(crate) use guard::{LoopStop, LoopStopKind};

use super::executor::{
    budget_stop_content, generate_round, resolve_max_rounds, trim_round_history, ExecutorResult,
    ToolGate,
};
use super::util::{send_event, step_evt};
use super::{AbortFlag, AgentEngine, EngineError};
use crate::agents::state_machine::StateMachine;
use crate::models::types::{
    AgentSessionRecord, GenerationParams, LlmMessage, SseEvent, TokenUsage, ToolContext,
};
use crate::utils::loop_guard::{LoopGuard, SemanticGuard};

use guard::{GuardConfig, GuardNotice, GuardState, RoundFacts};
use round::RoundContext;

/// 工具循环的输入聚合(C-2C 第 5 步:把 16 个位置参数收成一个结构体)。
///
/// 可变引用也收在本结构体内:调用方一次构造、函数内解构为独立局部变量,
pub(crate) struct ToolLoopRequest<'a> {
    pub(crate) engine: &'a AgentEngine,
    pub(crate) state_machine: &'a mut StateMachine,
    pub(crate) agent_session: &'a AgentSessionRecord,
    pub(crate) session_id: &'a str,
    pub(crate) llm_messages: &'a mut Vec<LlmMessage>,
    pub(crate) params: &'a GenerationParams,
    pub(crate) tool_ctx: &'a ToolContext,
    pub(crate) tx: &'a tokio::sync::mpsc::Sender<SseEvent>,
    pub(crate) abort: &'a tokio::sync::watch::Receiver<bool>,
    pub(crate) flag: &'a AbortFlag,
    pub(crate) total_usage: &'a mut TokenUsage,
    pub(crate) run_id: &'a str,
    pub(crate) gate: ToolGate<'a>,
    /// 是否透出正文增量(RPFLOW-1):隐藏步骤传 false,工具事件照常透出。
    pub(crate) emit_tokens: bool,
    /// 与 `emit_tokens` 是**两个独立开关**:隐藏草稿步可以既不要正文也不要思考;
    pub(crate) emit_reasoning: bool,
}

/// 循环开始前解析一次的限制与守卫快照(循环内不再读设置锁,不留锁跨 await)。
struct LoopLimits {
    guards: GuardState,
    semantic_guard: SemanticGuard,
}

fn resolve_loop_limits(engine: &AgentEngine, params: &GenerationParams) -> LoopLimits {
    // token 预算(HB-1)与语义熔断默认值:循环前取一次设置快照。
    let (token_budget, budget_action, sem_window, sem_min_calls, sem_max_distinct) = {
        let s = engine.settings_snapshot();
        (
            s.session_token_budget,
            s.session_budget_action,
            s.loop_guard_semantic_window as usize,
            s.loop_guard_semantic_min_calls as usize,
            s.loop_guard_semantic_max_distinct as usize,
        )
    };
    let (semantic_window, semantic_min_calls, semantic_max_distinct) =
        (sem_window, sem_min_calls, sem_max_distinct);
    let max_rounds = resolve_max_rounds(params.max_tool_rounds);
    LoopLimits {
        guards: GuardState::new(GuardConfig {
            max_rounds,
            token_budget,
            stop_on_budget: budget_action == "stop",
            semantic_window,
        }),
        semantic_guard: SemanticGuard::new(
            semantic_window,
            semantic_min_calls,
            semantic_max_distinct,
        ),
    }
}

/// AGENT 模式工具循环:生成 → 有 tool_calls 则逐个执行并回填消息 → 重新生成。
///
/// 无 tool_calls 时返回最终正文;每轮 usage 累加进 `total_usage`。
/// 停止条件与顺序见 `guard.rs` 模块头。
pub(crate) fn run_tool_loop<'a>(
    req: ToolLoopRequest<'a>,
) -> futures::future::BoxFuture<'a, Result<ExecutorResult, EngineError>> {
    // 递归 custom/run_flow 会嵌套本循环；把含生成与浏览器等待的状态放堆上，避免 Windows 栈溢出。
    Box::pin(async move {
        let ToolLoopRequest {
            engine,
            state_machine,
            agent_session,
            session_id,
            llm_messages,
            params,
            tool_ctx,
            tx,
            abort,
            flag,
            total_usage,
            run_id,
            gate,
            emit_tokens,
            emit_reasoning,
        } = req;

        let LoopLimits {
            mut guards,
            mut semantic_guard,
        } = resolve_loop_limits(engine, params);
        let mut round = 0usize;
        // 重复调用熔断(P0-2):窗口内同一「工具名+参数」指纹 ≥3 次即中止。
        let mut loop_guard = LoopGuard::with_defaults();
        // 轮级滚动:最近一次非空正文与各轮累积思考。
        let mut last_non_empty_content = String::new();
        let mut combined_reasoning = String::new();
        loop {
            trim_round_history(engine, session_id, round, llm_messages);
            let result = generate_round(
                engine,
                session_id,
                run_id,
                llm_messages,
                params,
                tx,
                abort,
                flag,
                emit_tokens,
                emit_reasoning,
                total_usage,
            )
            .await;
            let result = result?;

            total_usage.prompt_tokens += result.usage.prompt_tokens;
            total_usage.completion_tokens += result.usage.completion_tokens;
            total_usage.total_tokens += result.usage.total_tokens;
            total_usage.prompt_cache_hit_tokens += result.usage.prompt_cache_hit_tokens;
            total_usage.prompt_cache_miss_tokens += result.usage.prompt_cache_miss_tokens;
            if !result.reasoning.trim().is_empty() {
                if !combined_reasoning.is_empty() {
                    combined_reasoning.push_str("\n\n");
                }
                combined_reasoning.push_str(result.reasoning.trim());
            }
            if result.interrupted {
                // 本轮 usage 已累进 total_usage;返回体归零,避免调用方重复计数。
                return Ok(ExecutorResult {
                    usage: TokenUsage::default(),
                    reasoning: combined_reasoning,
                    ..result
                });
            }
            if result.tool_calls.is_empty() {
                return Ok(ExecutorResult {
                    content: result.content,
                    usage: TokenUsage::default(),
                    interrupted: false,
                    tool_calls: Vec::new(),
                    reasoning: combined_reasoning,
                    finish_reason: result.finish_reason,
                    budget_stopped: false,
                    stop: None,
                    route_health: result.route_health,
                });
            }
            round += 1;
            // 最近一次**非空**正文:工具型模型常见「只发工具调用、不带正文」的轮,
            // 预算类收尾若停在这样一轮,回退到这里避免返回空串。
            if !result.content.trim().is_empty() {
                last_non_empty_content = result.content.clone();
            }
            // ===== 回填 assistant 消息(完整 tool_calls[] + reasoning_content)=====
            // 旧实现为每个 call 单独追加一条 assistant,违反 OpenAI 多工具调用格式。
            let reasoning = (!result.reasoning.is_empty()).then_some(result.reasoning.clone());
            llm_messages.push(LlmMessage {
                role: "assistant".into(),
                content: result.content.clone(),
                reasoning_content: reasoning,
                tool_calls: Some(result.tool_calls.clone()),
                tool_call_id: None,
                images: Vec::new(),
            });

            // ===== 本轮工具执行(裁决/并发分组/状态机/SSE/tool 消息)=====
            let outcome = round::execute_round(
                RoundContext {
                    engine,
                    state_machine,
                    agent_session,
                    session_id,
                    llm_messages,
                    tool_ctx,
                    tx,
                    abort,
                    flag,
                    run_id,
                    gate,
                },
                &result.tool_calls,
            )
            .await?;
            if outcome.interrupted {
                return Ok(ExecutorResult {
                    content: String::new(),
                    usage: TokenUsage::default(),
                    interrupted: true,
                    tool_calls: Vec::new(),
                    reasoning: combined_reasoning,
                    // 工具执行期中断:生成未完成,finish_reason 不适用
                    finish_reason: None,
                    budget_stopped: false,
                    stop: None,
                    route_health: None,
                });
            }

            let mut repeated = None;
            let mut semantic_break = None;
            for e in &outcome.outputs {
                let repeat_fp =
                    crate::utils::loop_guard::fnv1a_hash(&[&e.call.name, &e.call.arguments]);
                if loop_guard.record(repeat_fp) && repeated.is_none() {
                    repeated = Some((e.call.name.clone(), loop_guard.count_of(repeat_fp)));
                }
                let fp = crate::utils::loop_guard::semantic_fingerprint(
                    &e.call.name,
                    &e.output.to_string(),
                    &e.call.arguments,
                );
                let hit = semantic_guard.record_classified(&e.call.name, fp, false);
                if semantic_break.is_none() {
                    semantic_break = hit;
                }
            }

            // ===== 轮末判定(7 类停止条件;顺序见 guard.rs)=====
            let mut evaluation = guards.evaluate_token(
                session_id,
                total_usage.prompt_tokens + total_usage.completion_tokens,
                round,
            );
            emit_notices(&mut evaluation.notices, llm_messages, tx, abort, flag).await?;
            if evaluation.stop.is_none() {
                evaluation = guards.evaluate_rest(
                    session_id,
                    RoundFacts {
                        round,
                        used_tokens: total_usage.prompt_tokens + total_usage.completion_tokens,
                        semantic_break: semantic_break.take(),
                        repeated,
                    },
                );
                emit_notices(&mut evaluation.notices, llm_messages, tx, abort, flag).await?;
            }
            if let Some(stop) = evaluation.stop {
                let (title, detail) = stop.event();
                send_event(
                    step_evt(title, Some(detail.to_string()), None, None),
                    tx,
                    abort,
                    flag,
                )
                .await?;
                // 最后一轮仅含工具时，保留最近一次非空正文。
                let content = match stop.kind {
                    LoopStopKind::TokenBudget | LoopStopKind::RoundLimit => {
                        budget_stop_content(result.content, &last_non_empty_content)
                    }
                    LoopStopKind::Semantic | LoopStopKind::RepeatedCall => result.content,
                };
                let mut stopped = ExecutorResult::stopped(content, result.finish_reason, stop);
                stopped.reasoning = combined_reasoning;
                return Ok(stopped);
            }
        }
    })
}
async fn emit_notice(
    notice: GuardNotice,
    _llm_messages: &mut Vec<LlmMessage>,
    tx: &tokio::sync::mpsc::Sender<SseEvent>,
    abort: &tokio::sync::watch::Receiver<bool>,
    flag: &AbortFlag,
) -> Result<(), EngineError> {
    let (title, detail) = notice.event();
    send_event(step_evt(title, Some(detail), None, None), tx, abort, flag).await?;
    Ok(())
}

/// 按顺序发出阶段内的全部提醒(两阶段判定共用;drain 避免调用方再管所有权)。
async fn emit_notices(
    notices: &mut Vec<GuardNotice>,
    llm_messages: &mut Vec<LlmMessage>,
    tx: &tokio::sync::mpsc::Sender<SseEvent>,
    abort: &tokio::sync::watch::Receiver<bool>,
    flag: &AbortFlag,
) -> Result<(), EngineError> {
    for notice in notices.drain(..) {
        emit_notice(notice, llm_messages, tx, abort, flag).await?;
    }
    Ok(())
}
