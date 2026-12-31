// 生成执行：计算器启发式工具触发、单次流式生成与 AGENT 模式工具循环。
// C-2C：工具循环已拆到 `engine::tool_loop`（编排 / 单轮执行 / 守卫判定）。
// C-2F-2：生产代码按职责分区（generation / heal / guard）；本文件保留
// 执行结果类型与 `generate_text`，并再导出既有路径；测试在同目录 tests.rs。
use super::*;

use super::tool_loop::LoopStop;
pub(crate) use super::tool_loop::{run_tool_loop, ToolLoopRequest};

mod generation;
mod guard;
mod heal;

// 再导出保持既有调用路径 `engine::executor::…` 不变（纯代码移动，不改调用方）。
pub(crate) use generation::{execute_generation, execute_generation_with_overrides};
pub(super) use generation::{generate_round, maybe_run_tool, tool_origin_str, trim_round_history};
// 仅测试直接消费的内部小函数（生产侧在 generation 内自用）。
#[cfg(test)]
pub(super) use generation::process_chunk;
pub(crate) use guard::ToolGate;
pub(super) use guard::{budget_reached, budget_stop_content, resolve_max_rounds};
// 自愈纯函数的唯一消费方是 generation 与测试（测试经 super::* 取用）。
#[cfg(test)]
pub(super) use heal::{
    doubled_heal_budget, heal_budget_for, is_truncated_tool_call_error, truncation_heal_cause,
    TRUNCATION_HEAL_MAX_TOKENS_CAP,
};

/// 执行结果(executor 输出);content/usage/interrupted 由父模块 run() 主流程读取
pub(crate) struct ExecutorResult {
    pub(crate) content: String,
    pub(crate) usage: TokenUsage,
    pub(crate) interrupted: bool,
    /// 模型本轮请求的工具调用(AGENT 模式由 run_tool_loop 执行)
    pub(crate) tool_calls: Vec<ToolCallArgs>,
    /// 本轮思考模式推理内容(回传用)
    pub(crate) reasoning: String,
    pub(crate) finish_reason: Option<String>,
    pub(crate) budget_stopped: bool,
    pub(crate) stop: Option<LoopStop>,
    /// 本轮流式响应的路由体检报告（仅主聊天开启 diagnostics 时填充）
    pub(crate) route_health: Option<super::route_health::RouteHealthReport>,
}

impl ExecutorResult {
    /// 所有「提前停止」出口的唯一构造点(C-2C):保证 kind/message/事件三者同源,
    /// 并让 `budget_stopped` 由 kind 派生,避免两处各写一份映射。
    ///
    /// 停止时本轮工具已全部执行完(轮末闸门),因此 `usage` 归零——整轮用量已由
    /// 调用方累进 `total_usage`;`tool_calls`/`reasoning` 也已在事件与消息中收尾。
    pub(crate) fn stopped(content: String, finish_reason: Option<String>, stop: LoopStop) -> Self {
        Self {
            content,
            usage: TokenUsage::default(),
            interrupted: false,
            tool_calls: Vec::new(),
            reasoning: String::new(),
            finish_reason,
            budget_stopped: stop.kind.is_budget(),
            stop: Some(stop),
            route_health: None,
        }
    }

    /// 守卫类截断的短原因;预算/轮次上限返回 None。
    pub(crate) fn guard_stopped(&self) -> Option<&str> {
        self.stop
            .as_ref()
            .filter(|s| s.kind.is_guard())
            .map(|s| s.message.as_str())
    }
}

// ===== 非流式静默生成(自 engine/mod.rs 拆分迁入,纯代码移动,逻辑不变)=====
impl AgentEngine {
    /// 阶段六 6g-1:非流式静默生成(复刻 generate_reflect_advice 模式)。
    /// 供后端脚本 TavernHelper.generate 与外部调用;不入聊天记录、不推 SSE。
    pub async fn generate_text(
        &self,
        messages: &[LlmMessage],
        params: GenerationParams,
        abort: watch::Receiver<bool>,
    ) -> Result<(String, TokenUsage), String> {
        if *abort.borrow() {
            return Err("生成已中断".into());
        }
        let connector = self.connector.read().await.clone();
        // 该公开接口(脚本 TavernHelper.generate)以 String 报错,分类在此落回文案
        let chunks = connector
            .generate(messages, params, abort)
            .await
            .map_err(|e| e.message().to_string())?;
        drop(connector);
        let mut out = String::new();
        let mut usage = TokenUsage::default();
        for chunk in chunks {
            match chunk {
                LlmStreamChunk::Token(t) => out.push_str(&t),
                LlmStreamChunk::Usage {
                    prompt_tokens,
                    completion_tokens,
                    total_tokens,
                    prompt_cache_hit_tokens,
                    prompt_cache_miss_tokens,
                    ..
                } => {
                    usage.prompt_tokens += prompt_tokens;
                    usage.completion_tokens += completion_tokens;
                    usage.total_tokens += total_tokens;
                    usage.prompt_cache_hit_tokens += prompt_cache_hit_tokens;
                    usage.prompt_cache_miss_tokens += prompt_cache_miss_tokens;
                }
                _ => {}
            }
        }
        if out.trim().is_empty() {
            Err("生成返回空内容".into())
        } else {
            Ok((out, usage))
        }
    }
}

#[cfg(test)]
mod tests;
