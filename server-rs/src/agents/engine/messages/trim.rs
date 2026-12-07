// 上下文裁剪:trim_to_context、protected_head_len 与 R3b trim_tool_history。
use crate::models::types::LlmMessage;

/// R3b:已摘要 tool 消息的幂等标记前缀(替换内容以此开头;
/// 再次扫描时凭此前缀跳过,不重复摘要、不占 keep_rounds 名额)。
/// 集成测试(tasks.rs 工具循环回灌用例)按「已省略」子串断言,改动需同步。
pub(in crate::agents::engine) const TOOL_HISTORY_SUMMARY_PREFIX: &str = "(较早工具结果已省略:";

/// 2026-09-14:被回收的工具参数占位前缀(后接 `"chars":N}` 构成合法 JSON,防止严格后端 400)。
pub(in crate::agents::engine) const TOOL_ARGUMENTS_TRIMMED_PREFIX: &str = r#"{"_trimmed":true,"#;

/// trim_tool_history 的执行结果(供调用方观测「未能收敛」并留痕)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::agents::engine) struct ToolHistoryTrimOutcome {
    /// 本轮被摘要化的轮数(只计本次实际改动的轮)
    pub summarized_rounds: usize,
    /// 回收参数空间的轮数(保底轮也能回收)
    pub reclaimed_argument_rounds: usize,
    /// 裁剪后的估算 token 总量
    pub total_tokens: i64,
    /// 生效的预算(0 = 预算闸门禁用)
    pub budget_tokens: u32,
    /// 预算闸门是否达标;预算禁用时恒 true。
    /// false = 已尽力压缩仍超预算(单轮体量本身过大),调用方应告警并使该状态可见。
    pub converged: bool,
}

/// Phase 3 Continue 续写指令常量(追加在待续写 assistant 之后,兼容不支持 assistant prefill 的模型)。
pub(in crate::agents::engine) const CONTINUE_USER_PROMPT: &str =
    "请紧接你上一条回复的末尾自然续写，不要重复已经写过的内容，保持人称、口吻与格式一致。";

/// 按上下文窗口上限裁剪:始终保留 system 与摘要槽,从最旧消息丢弃至不超预算;
/// 极端情况下截断 system 并优先保留 protected_tail;返回 `(total_tokens, chars)`。
pub(in crate::agents::engine) fn trim_to_context(
    messages: &mut Vec<LlmMessage>,
    max_context: Option<u32>,
    token_service: &mut crate::services::token_service::TokenService,
    model: &str,
    protected_tail: usize,
) -> (i64, usize) {
    let Some(budget) = max_context else {
        return token_service.count_message_tokens_and_chars(messages, model);
    };
    if budget == 0 || messages.len() <= 1 {
        return token_service.count_message_tokens_and_chars(messages, model);
    }
    // 受保护头部:首条 system + 摘要槽(存在时)——裁剪从其后开始
    let head = protected_head_len(messages);
    let (mut total, mut chars): (i64, usize) =
        token_service.count_message_tokens_and_chars(messages, model);
    // 从最旧消息(head 起)丢弃,始终保留最新一条 user(续写时同时保其紧邻的待续写 assistant)。
    let mut keep_from = messages
        .iter()
        .rposition(|m| m.role == "user")
        .filter(|&idx| idx >= head)
        .unwrap_or_else(|| messages.len().saturating_sub(1));
    if keep_from > head
        && messages[keep_from].content == CONTINUE_USER_PROMPT
        && messages[keep_from - 1].role == "assistant"
    {
        keep_from -= 1;
    }
    let mut end = head;
    while total > budget as i64 && end < keep_from && end + 1 < messages.len() {
        total -= token_service.count_single_message_tokens(&messages[end], model);
        chars -= messages[end].content.chars().count();
        end += 1;
    }
    if end > head {
        messages.drain(head..end);
    }
    // 仍超预算(极长角色设定):按预算截断 system,保留尾部注入块
    if total > budget as i64 && head > 0 {
        let sys = &mut messages[0];
        let text = sys.content.clone();
        // 按「1 token ≈ 2 字符」起步估算并用真实 tokenizer 复测一次(避免把 token 当字符过度截断)
        let mut n: usize = ((budget as usize).saturating_mul(2)).max(200);
        let probe: String = text.chars().take(n).collect();
        let measured = token_service.count_tokens(&probe, model);
        if measured > budget as i64 {
            let ratio = (budget as f64 / measured as f64).clamp(0.1, 0.95);
            n = ((n as f64 * ratio) as usize).max(200);
        }
        drop(probe);
        let total_chars = text.chars().count();
        let keep_tail = protected_tail.min(total_chars);
        if keep_tail > 0 {
            // 核心运行时契约位于 system 开头，注入/步骤约束位于末尾；两端都必须保留。
            // 即使 protected_tail 大于估算字符预算，也至少保留一段头部契约，宁可少裁一点，
            // 不得生成“只剩不可信素材/尾部要求、系统权限规则消失”的提示词。
            let min_head = (n / 3)
                .clamp(80, 800)
                .min(total_chars.saturating_sub(keep_tail));
            let max_head = n.saturating_sub(keep_tail).max(min_head);
            let head: String = text.chars().take(max_head).collect();
            let tail: String = text.chars().skip(total_chars - keep_tail).collect();
            sys.content = format!("{head}\n\n[上下文裁剪：中间非核心内容已省略]\n\n{tail}");
            tracing::warn!(
                budget = budget,
                protected_chars = keep_tail,
                "上下文超限:系统提示词被截断(保留尾部注入块)"
            );
        } else {
            sys.content = text.chars().take(n).collect();
            tracing::warn!(budget = budget, "上下文超限:系统提示词被截断");
        }
        // 截断后内容变了,返回的 total/chars 必须按新内容重算(仅极端分支付这一次)。
        let (new_total, new_chars) = token_service.count_message_tokens_and_chars(messages, model);
        total = new_total;
        chars = new_chars;
    }
    (total, chars)
}

/// 消息数组中受裁剪保护的头部条数:首条 system(恒保护)+ 开头连续的
/// 槽位 system 消息(摘要槽/记忆槽,存在则保护)。
/// trim_to_context 从其后开始丢弃旧消息,摘要槽与记忆槽不会被裁掉。
pub(super) fn protected_head_len(messages: &[LlmMessage]) -> usize {
    let mut n = usize::from(!messages.is_empty());
    for m in messages.iter().skip(1) {
        if m.role == "system" {
            n += 1;
        } else {
            break;
        }
    }
    n
}

/// R3b:工具循环历史回灌上限(2026-09-02 实测修复:run_tool_loop 每轮全量回灌
/// assistant/tool 交替历史,3 步任务 prompt 3,119→26,679 token 无界膨胀)。
///
/// 机制(keep-recent + 预算双闸门,均在「轮」粒度操作):
/// - 轮分组:assistant(tool_calls 非空)起一轮,其后连续 role="tool" 消息归属该轮;
/// - keep-recent:完整轮数超过 keep_rounds 时,最老轮的 tool 结果原地替换为短摘要
///   (TOOL_HISTORY_SUMMARY_PREFIX 前缀,含工具名与原输出长度);
/// - 预算(budget_tokens > 0):估算总 token 超预算时继续摘要更老完整轮,直到达标;
///   0 = 禁用预算闸门(仅 keep-recent);
/// - 保底:最近 1 轮始终完整(模型必须看到最新工具结果才能续推)。
///
/// 不误伤纪律:只改 tool 消息内容与旧轮 assistant 的 reasoning_content;
/// system/首条 user/非工具循环消息不动;tool_calls 与 tool_call_id 全部保留
/// (OpenAI assistant(tool_calls)↔tool 配对不破坏,严格后端不报 400);
/// 已摘要消息凭前缀标记跳过(幂等,重复调用不再改动)。
/// 与聊天主链路 compaction(compaction.rs)不同层:本函数只作用于工具循环的
/// 消息数组,不动摘要槽/记忆槽/protected_tail 注入语义。
pub(in crate::agents::engine) fn trim_tool_history(
    messages: &mut [LlmMessage],
    keep_rounds: usize,
    budget_tokens: u32,
    token_service: &mut crate::services::token_service::TokenService,
    model: &str,
) -> ToolHistoryTrimOutcome {
    let mut outcome = ToolHistoryTrimOutcome {
        summarized_rounds: 0,
        reclaimed_argument_rounds: 0,
        total_tokens: 0,
        budget_tokens,
        converged: true,
    };
    if messages.len() <= 2 {
        outcome.total_tokens = token_service.count_message_tokens(messages, model);
        return outcome;
    }
    // 1) 轮分组(按出现顺序):assistant 带非空 tool_calls = 一轮起点
    let mut rounds: Vec<(usize, Vec<usize>)> = Vec::new();
    for (i, m) in messages.iter().enumerate() {
        if m.role == "assistant" && m.tool_calls.as_ref().is_some_and(|cs| !cs.is_empty()) {
            rounds.push((i, Vec::new()));
        } else if m.role == "tool" {
            if let Some(last) = rounds.last_mut() {
                last.1.push(i);
            }
        }
    }
    if rounds.is_empty() {
        outcome.total_tokens = token_service.count_message_tokens(messages, model);
        return outcome;
    }
    // 2) 完整轮 = 尚有 tool 消息未带摘要前缀的轮(无 tool 消息的轮视为完整,
    //    摘要对它无意义,keep 计数时占位——实际 run_tool_loop 每轮恒有 tool 消息)
    let full: Vec<usize> = (0..rounds.len())
        .filter(|&i| {
            let (_, tools) = &rounds[i];
            tools.is_empty()
                || tools
                    .iter()
                    .any(|&t| !messages[t].content.starts_with(TOOL_HISTORY_SUMMARY_PREFIX))
        })
        .collect();
    if full.len() <= 1 {
        outcome.total_tokens = token_service.count_message_tokens(messages, model);
        return outcome;
    }
    // 3) keep-recent 闸门:从最老完整轮起摘要,直到完整轮数 <= keep_rounds
    //    (full 下标游标 cursor 指向下一轮待摘要;full 末位 = 最近完整轮,保底不摘)
    let keep = keep_rounds.max(1);
    let mut cursor = 0usize;
    let mut excess = full.len().saturating_sub(keep);
    while excess > 0 && cursor + 1 < full.len() {
        summarize_round(messages, &rounds[full[cursor]]);
        cursor += 1;
        excess -= 1;
        outcome.summarized_rounds += 1;
    }
    // 4) 预算闸门(0 = 禁用):超预算继续摘要更老完整轮;保底最近 1 轮完整。
    //    (预算判定用含 tool_calls 参数的口径——见 count_message_tokens 的 2026-09-14 修复)
    if budget_tokens > 0 {
        let mut total = token_service.count_message_tokens(messages, model);
        while total > budget_tokens as i64 && cursor + 1 < full.len() {
            // 只重算被摘要的那一轮:旧实现每轮全量重扫全部历史(长工具循环 O(M·N))。
            let round = &rounds[full[cursor]];
            let before = round_cost(messages, round, token_service, model);
            summarize_round(messages, round);
            let after = round_cost(messages, round, token_service, model);
            total += after - before;
            debug_assert_eq!(
                total,
                token_service.count_message_tokens(messages, model),
                "增量计数与全量口径分叉(摘要轮)"
            );
            cursor += 1;
            outcome.summarized_rounds += 1;
        }
        // 5) 参数回收兜底(2026-09-14):仍超预算说明体量集中在「保底轮」本身
        //    (保底轮不能整轮摘要,否则模型失去最新工具结果的上下文)。
        //    但对保底轮回收**工具参数**是安全的:参数是历史调用记录,
        //    模型不需要凭旧参数复现调用;tool_calls[].id 保留 → 配对不破坏。
        //    这一步是防「单轮参数即超预算导致闸门永不达标」的关键兜底。
        if total > budget_tokens as i64 {
            for &ri in full.iter().skip(cursor) {
                let a_idx = rounds[ri].0;
                let before = token_service.count_single_message_tokens(&messages[a_idx], model);
                if reclaim_round_arguments(messages, a_idx) {
                    outcome.reclaimed_argument_rounds += 1;
                    let after = token_service.count_single_message_tokens(&messages[a_idx], model);
                    total += after - before;
                    debug_assert_eq!(
                        total,
                        token_service.count_message_tokens(messages, model),
                        "增量计数与全量口径分叉(参数回收)"
                    );
                    if total <= budget_tokens as i64 {
                        break;
                    }
                }
            }
        }
        outcome.converged = total <= budget_tokens as i64;
        outcome.total_tokens = total;
    } else {
        outcome.total_tokens = token_service.count_message_tokens(messages, model);
    }
    outcome
}

/// 一轮消息的 token 成本(assistant 起头 + 该轮全部 tool 消息),与
/// `count_message_tokens` 同口径(含 reasoning_content 与 tool_calls 参数)。
/// 预算闸门用它只重算被改动的一轮,避免每摘要一轮就全量重扫历史。
fn round_cost(
    messages: &[LlmMessage],
    round: &(usize, Vec<usize>),
    token_service: &mut crate::services::token_service::TokenService,
    model: &str,
) -> i64 {
    let (a_idx, tool_idxs) = round;
    let mut total = token_service.count_single_message_tokens(&messages[*a_idx], model);
    for &ti in tool_idxs {
        total += token_service.count_single_message_tokens(&messages[ti], model);
    }
    total
}

/// 从工具参数 JSON 里取「工作状态锚点」摘要(批次 3)。
///
/// - 只取**首行**并按字符截断(命令可能是多行长串,路径不会长),避免占位被撑大;
/// - 解析失败(非 JSON / 该键非字符串)返回空串——宁可不带锚点,也不得让摘要化本身报错;
/// - 已被回收过的参数占位里同样带着锚点,所以重复调用取到的值一致(幂等)。
fn anchor_excerpt(arguments: &str, key: &str) -> String {
    const MAX_ANCHOR_CHARS: usize = 80;
    let raw = serde_json::from_str::<serde_json::Value>(arguments)
        .ok()
        .and_then(|v| v.get(key).and_then(|x| x.as_str()).map(|s| s.to_string()))
        .unwrap_or_default();
    let one_line = raw.lines().next().unwrap_or("").trim();
    if one_line.is_empty() {
        return String::new();
    }
    if one_line.chars().count() > MAX_ANCHOR_CHARS {
        let cut: String = one_line.chars().take(MAX_ANCHOR_CHARS).collect();
        format!("{cut}…")
    } else {
        one_line.to_string()
    }
}

/// 工作状态锚点取值(批次 3;**2026-10-01 Q6 扩展为值制分派**)——摘要句与参数回收
/// 两处消费的统一入口:
/// - `fs_patch` 是结构化补丁,首行(「*** Begin Patch」)无信息量——锚点取**补丁目标
///   路径清单**(提取在 `agent_tools_fs_patch::patch_anchor`,与执行解析共用头部前缀
///   常量,单一出处);
/// - 其余写类/命令类按 `state_anchor_arg` 的键取参数值首行(截断与判空在原路径)。
///
/// 返回 (标签, 值):标签进占位 JSON 的键名与摘要句的 `{key}=` 前缀。
pub(crate) fn anchor_of(name: &str, arguments: &str) -> Option<(String, String)> {
    if let Some(v) = crate::tools::agent_tools_fs_patch::patch_anchor(name, arguments) {
        return Some(("files".to_string(), v));
    }
    crate::tools::tool_sets::state_anchor_arg(name)
        .map(|key| (key.to_string(), anchor_excerpt(arguments, key)))
        .filter(|(_, value)| !value.is_empty())
}

/// 回收一轮的工具参数空间(2026-09-14):把该轮 assistant 的 `tool_calls[].arguments`
/// 替换为合法 JSON 占位,保留 `id`/`name` → OpenAI 的 assistant(tool_calls)↔tool
/// 配对不破坏,严格后端不会 400。
/// 返回是否实际发生改动(已回收过则 false,保证幂等)。
fn reclaim_round_arguments(messages: &mut [LlmMessage], a_idx: usize) -> bool {
    let Some(calls) = messages[a_idx].tool_calls.as_mut() else {
        return false;
    };
    let mut changed = false;
    for c in calls.iter_mut() {
        if c.arguments.starts_with(TOOL_ARGUMENTS_TRIMMED_PREFIX) {
            continue;
        }
        let chars = c.arguments.chars().count();
        // 参数被回收,但**工作状态锚点留在占位里**(批次 3):模型跨压缩后仍要知道
        // 自己改过哪个文件 / 跑过什么命令,否则会重复读、重复改。占位仍是合法 JSON。
        let anchor = anchor_of(&c.name, &c.arguments);
        c.arguments = match &anchor {
            Some((key, value)) => format!(
                "{TOOL_ARGUMENTS_TRIMMED_PREFIX}\"{key}\":{},\"chars\":{chars}}}",
                serde_json::Value::String(value.clone())
            ),
            None => format!("{TOOL_ARGUMENTS_TRIMMED_PREFIX}\"chars\":{chars}}}"),
        };
        changed = true;
    }
    changed
}

/// 摘要一轮:该轮每条未摘要的 tool 消息内容替换为短摘要(含工具名与原输出长度),
/// 该轮 assistant 的 reasoning_content 清空(推理对后续轮无用且占预算),
/// **并回收该轮工具参数空间**(2026-09-14:参数体量常远超工具结果);
/// tool_calls 的 id/name 与 tool_call_id 不动(配对完整)。已摘要消息跳过(幂等)。
fn summarize_round(messages: &mut [LlmMessage], round: &(usize, Vec<usize>)) {
    let (a_idx, tool_idxs) = round;
    for &ti in tool_idxs {
        if messages[ti]
            .content
            .starts_with(TOOL_HISTORY_SUMMARY_PREFIX)
        {
            continue;
        }
        // 工具名:按 tool_call_id 从该轮 assistant 的 tool_calls 反查;查不到用 id 兜底
        let call_id = messages[ti].tool_call_id.clone().unwrap_or_default();
        let matched = messages[*a_idx]
            .tool_calls
            .as_ref()
            .and_then(|cs| cs.iter().find(|c| c.id == call_id));
        let name = matched
            .map(|c| c.name.clone())
            .unwrap_or_else(|| call_id.clone());
        // 工作状态锚点(批次 3):写类/命令类工具在占位里保留「改了哪个文件 / 跑了什么命令」。
        // 只补这一句坐标,不豁免摘要——整轮结果与参数照旧回收,
        // 否则会重新打开「历史回灌无界膨胀」这条已被 R3b 关掉的口子(实测单任务 150 万 token)。
        let anchor = matched.and_then(|c| anchor_of(&c.name, &c.arguments));
        let chars = messages[ti].content.chars().count();
        messages[ti].content = match &anchor {
            Some((key, value)) => format!(
                "{TOOL_HISTORY_SUMMARY_PREFIX}工具 \"{name}\" {key}={value},原输出约 {chars} 字符)"
            ),
            None => {
                format!("{TOOL_HISTORY_SUMMARY_PREFIX}工具 \"{name}\" 原输出约 {chars} 字符)")
            }
        };
    }
    messages[*a_idx].reasoning_content = None;
    // 参数与工具结果同属「历史调用记录」,模型无需凭旧参数复现调用 → 一并回收
    reclaim_round_arguments(messages, *a_idx);
}

#[cfg(test)]
#[path = "trim_tests.rs"]
mod tests;
