use crate::models::llm_error::LlmErrorKind;
use crate::models::types::{GenerationParams, LlmMessage, LlmStreamChunk};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// 带工具调用轮次的 Finish 块(F6,2026-09-10):与真实连接器行为对齐——
/// sse_parser 在 finish_reason=tool_calls 时也产出 Finish{tool_calls},
/// 使任务模式调用面板的 finish 列不再为空。
pub(super) fn tool_calls_finish() -> LlmStreamChunk {
    LlmStreamChunk::Finish {
        reason: "tool_calls".into(),
    }
}

/// 文本回复 chunk 序列(Token + 按字符估算的 Usage + Finish{stop});
/// [[reply:]]/[[reply_if:]] 原位置与 has_tool_result 分支内的回复钩子守卫共用。
pub(super) fn text_reply_chunks(reply: String, messages: &[LlmMessage]) -> Vec<LlmStreamChunk> {
    let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
    let prompt_tokens = (prompt_chars as f64 / 4.0).ceil() as i64;
    let completion_tokens = (reply.chars().count() as f64 / 4.0).ceil() as i64;
    vec![
        LlmStreamChunk::Token(reply),
        LlmStreamChunk::Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
            prompt_cache_hit_tokens: 0,
            prompt_cache_miss_tokens: 0,
            reasoning_tokens: 0,
        },
        LlmStreamChunk::Finish {
            reason: "stop".into(),
        },
    ]
}

/// 提取 [[reply:内容...]] 标记;内容取到首个 "]]"(无 "]]" 则取到行尾)。
pub(super) fn extract_reply_marker(input: &str) -> Option<String> {
    let marker_end = input.find("[[reply:")?;
    let rest = &input[marker_end + 8..];
    Some(
        rest.find("]]")
            .map(|end| &rest[..end])
            .unwrap_or(rest)
            .to_string(),
    )
}

/// 提取 [[reply_stream:内容...]] 标记(批次 R4 逐字流式钩子);截断语义同 [[reply:]]。
pub(super) fn extract_reply_stream_marker(input: &str) -> Option<String> {
    let marker_end = input.find("[[reply_stream:")?;
    let rest = &input[marker_end + "[[reply_stream:".len()..];
    Some(
        rest.find("]]")
            .map(|end| &rest[..end])
            .unwrap_or(rest)
            .to_string(),
    )
}

/// 提取 [[retry:attempt,max@原因]] 标记(HB-4 重试提示注入)。
/// 用逗号而非斜杠分隔次数:`a/b` 会被引擎的 looks_like_calculation 启发式当成算式,
/// 自动插入一次 calculator 调用(并改写最后一条 user 消息),钩子将收不到原消息。
/// attempt/max 解析失败按 1/3 兜底;原因可为空(缺省给「模拟重试」)。
pub(super) fn extract_retry_marker(input: &str) -> Option<(usize, usize, String)> {
    let rest = &input[input.find("[[retry:")? + "[[retry:".len()..];
    let body = rest.find("]]").map(|end| &rest[..end]).unwrap_or(rest);
    let (counts, reason) = match body.split_once('@') {
        Some((c, r)) => (c, r.trim()),
        None => (body, ""),
    };
    let (attempt, max) = match counts.trim().split_once(',') {
        Some((a, m)) => (
            a.trim().parse::<usize>().unwrap_or(1),
            m.trim().parse::<usize>().unwrap_or(3),
        ),
        None => (1, 3),
    };
    let reason = if reason.is_empty() {
        "模拟重试".to_string()
    } else {
        reason.to_string()
    };
    Some((attempt.max(1), max.max(attempt.max(1)), reason))
}

/// 提取 [[tool_raw:name {"json"}]] 标记(问题①截断 tool_call 模拟);返回 (name, 完整 args)。
/// args 取到首个 "]]"(与 [[tool:]] 同截断语义,args 内不得含 "]]")。
pub(super) fn extract_tool_raw_marker(input: &str) -> Option<(String, String)> {
    let start = input.find("[[tool_raw:")?;
    let rest = &input[start + "[[tool_raw:".len()..];
    let end = rest.find("]]")?;
    let inner = &rest[..end];
    let (name, args) = inner.split_once(' ')?;
    Some((name.trim().to_string(), args.trim().to_string()))
}

/// 提取 [[tool_raw_fail:name {"json"}]] 标记(TMR3-2);返回 (name, 完整 args)。
/// 与 [[tool_raw:]] 同解析,只是重发轮返回 Err 而非完整 ToolCall。
pub(super) fn extract_tool_raw_fail_marker(input: &str) -> Option<(String, String)> {
    let start = input.find("[[tool_raw_fail:")?;
    let rest = &input[start + "[[tool_raw_fail:".len()..];
    let end = rest.find("]]")?;
    let inner = &rest[..end];
    let (name, args) = inner.split_once(' ')?;
    Some((name.trim().to_string(), args.trim().to_string()))
}

/// 提取 [[finish:原因|内容]] 标记(可观测性问题①截断模拟);返回 (reason, 内容)。
/// 原因取到 '|' 或首个 "]]"(空白/空串视为未命中);内容取到首个 "]]"
///(与 [[reply:]] 同截断语义:内容内含 "]]" 须用 \u005d 转义),省略时给固定半截文本。
pub(super) fn extract_finish_marker(input: &str) -> Option<(String, String)> {
    let start = input.find("[[finish:")?;
    let rest = &input[start + "[[finish:".len()..];
    let end = rest.find("]]").unwrap_or(rest.len());
    let inner = &rest[..end];
    let (reason, content) = match inner.split_once('|') {
        Some((r, c)) => (r.trim(), c.to_string()),
        None => (
            inner.trim(),
            "（模拟回复）输出在 max_tokens 处被截断,后半句".to_string(),
        ),
    };
    if reason.is_empty() {
        return None;
    }
    Some((reason.to_string(), content))
}

/// 提取 [[marker:左|右]] 形式的双段标记(取到首个 "]]";两段分别 trim,任一段为空视为未命中)。
/// 供 [[trunc_text:]] 等「首轮/重发轮」双值钩子共用;约定内容不含 "]]" 与额外 "|"。
pub(super) fn extract_marker_pair(input: &str, marker: &str) -> Option<(String, String)> {
    let start = input.find(marker)?;
    let rest = &input[start + marker.len()..];
    let end = rest.find("]]")?;
    let (a, b) = rest[..end].split_once('|')?;
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() || b.is_empty() {
        return None;
    }
    Some((a.to_string(), b.to_string()))
}

/// 提取 [[empty_below:阈值|内容]] 标记;返回 (阈值, 内容)。阈值非数字/内容为空视为未命中。
/// 「双段 + 首段是数字」故直接复用 [`extract_marker_pair`] 的解析,不另写一份截断逻辑。
pub(super) fn extract_empty_below_marker(input: &str) -> Option<(u32, String)> {
    let (threshold, text) = extract_marker_pair(input, "[[empty_below:")?;
    Some((threshold.parse().ok()?, text))
}

/// 提取 [[marker:内容]] 形式的单段标记(取到首个 "]]";空内容视为未命中)。
pub(super) fn extract_marker_single(input: &str, marker: &str) -> Option<String> {
    let start = input.find(marker)?;
    let rest = &input[start + marker.len()..];
    let end = rest.find("]]").unwrap_or(rest.len());
    let text = rest[..end].trim();
    if text.is_empty() {
        return None;
    }
    Some(text.to_string())
}

/// 提取 [[mvu_tool:name|args]] 标记;返回 (name, arguments_json)。
/// args 取到首个换行或 "]]"(测试约定 args 为单行 JSON;与 [[reply:]] 截断配合时无 "]]")。
pub(super) fn extract_mvu_tool_marker(input: &str) -> Option<(String, String)> {
    let start = input.find("[[mvu_tool:")?;
    let rest = &input[start + "[[mvu_tool:".len()..];
    let end = rest.find('\n').unwrap_or(rest.len());
    let end = rest[..end].find("]]").unwrap_or(end);
    let inner = &rest[..end];
    let (name, args) = inner.split_once('|')?;
    Some((name.trim().to_string(), args.trim().to_string()))
}

/// 提取 [[mvu_text:内容]] 标记;内容取到首个换行或 "]]"(约定单行)。
/// 测试约定:SB{内容} 展开为 <StatusBar>内容</StatusBar> —— 避免第一轮正文携带
/// 完整协议块被收尾剥离,第二轮才还原为真实标签(两步生成文本协议回退测试用)。
pub(super) fn extract_mvu_text_marker(input: &str) -> Option<String> {
    let start = input.find("[[mvu_text:")?;
    let rest = &input[start + "[[mvu_text:".len()..];
    let end = rest.find('\n').unwrap_or(rest.len());
    let end = rest[..end].find("]]").unwrap_or(end);
    let text = rest[..end].trim().to_string();
    if text.is_empty() {
        return None;
    }
    if let Some(inner) = text.strip_prefix("SB{").and_then(|t| t.strip_suffix('}')) {
        return Some(format!("<StatusBar>{inner}</StatusBar>"));
    }
    Some(text)
}

/// 本轮是否下发了该工具(tools 白名单语义)。
///
/// 真实模型只能调用调用方提供的工具;mock 的 `[[tool:...]]` 钩子此前无视该约束,
/// 导致「工具白名单被收窄」的轮次(如反射轮仅 censor_text/revise_passage/read)
/// 仍会重复产出同一写工具调用,凭空多出副作用与快照——那是 mock 不忠实,而非真实行为。
/// tools 为空表示本轮未启用工具(不靠白名单限制,保留旧行为,兼容既有用例)。
/// 非主线步骤的 system 判据(RPFLOW):草稿/归档/反思步的 system 各带一个固定段。
/// 见 `generate` 内 `non_mainline_step` 的说明(主线工具钩子在这些步骤不产出)。
pub(super) const NON_MAINLINE_STEP_NEEDLES: &[&str] = &[
    "【本步指令·草稿】",
    "【本步指令·归档与同步】",
    "【反思纪律(本轮强制)】",
];

/// 工具钩子总闸(RPFLOW-1):非主线步骤(草稿/归档/反思,见 `NON_MAINLINE_STEP_NEEDLES`)
/// 时主线工具钩子一律不产出——这些步骤复跑同一条 user 消息,不放闸会与主线重复产出
/// 工具流量(实测:9 轮用例被反思/归档步翻倍)。
/// **不要改回按 `tool_choice` 闸**:`tool_choice=None` 在严格档自定义步骤上同样成立,
/// 而既有覆盖(`custom_strict_step_does_not_dispatch_tools`)依赖 mock 仍产出 ToolCall
/// 来证明「引擎拒绝派发工具」——按 tool_choice 闸会直接压垮该用例。
pub(super) fn gate_tool<T>(on: bool, v: Option<T>) -> Option<T> {
    if on {
        v
    } else {
        None
    }
}

pub(super) fn tool_offered(params: &GenerationParams, name: &str) -> bool {
    params.tools.is_empty() || params.tools.iter().any(|t| t.name == name)
}

/// 提取 [[tool:name {"json"}]] 标记;返回 (name, arguments_json)
pub(super) fn extract_tool_marker(input: &str) -> Option<(String, String)> {
    let start = input.find("[[tool:")?;
    let rest = &input[start + 7..];
    let end = rest.find("]]")?;
    let inner = &rest[..end];
    let (name, args) = inner.split_once(' ')?;
    Some((name.trim().to_string(), args.trim().to_string()))
}

/// 提取 [[tool_echo:name {"json"}]] 标记(并行工具调用回显钩子);返回 (name, arguments_json)
pub(super) fn extract_tool_echo_marker(input: &str) -> Option<(String, String)> {
    let start = input.find("[[tool_echo:")?;
    let rest = &input[start + "[[tool_echo:".len()..];
    let end = rest.find("]]")?;
    let inner = &rest[..end];
    let (name, args) = inner.split_once(' ')?;
    Some((name.trim().to_string(), args.trim().to_string()))
}

/// 解析已定位的 tool_loop 标记(前缀长度/变体位由调用方给出)。
pub(super) fn parse_tool_loop_marker(
    input: &str,
    start: usize,
    prefix_len: usize,
    repeat: bool,
    text: bool,
) -> Option<(String, usize, String, bool, bool)> {
    let rest = &input[start + prefix_len..];
    let end = rest.find("]]")?;
    let inner = &rest[..end];
    let (name, tail) = inner.split_once('|')?;
    let (n_str, args) = tail.split_once(' ')?;
    let n: usize = n_str.trim().parse().ok()?;
    Some((
        name.trim().to_string(),
        n,
        args.trim().to_string(),
        repeat,
        text,
    ))
}

/// 提取 [[tool_loop:name|N args...]](参数逐轮递变)或
/// [[tool_loop_repeat:name|N args...]](参数逐字相同,模拟死循环)标记。
/// 返回 (name, 轮数, arguments_json, repeat)。
/// N 为工具循环持续轮数(含首轮);args 为调用回传的 arguments(单行 JSON)。
pub(super) fn extract_tool_loop_marker(input: &str) -> Option<(String, usize, String, bool, bool)> {
    const MARK: &str = "[[tool_loop:";
    const MARK_REPEAT: &str = "[[tool_loop_repeat:";
    const MARK_TEXT: &str = "[[tool_loop_text:";
    // 先匹配更长的前缀,避免被 plain 前缀误吞;text 变体 = 工具轮里同时带一句短正文
    // (真实模型常这样输出;也是「工具循环被预算/轮次上限收掉时仍有正文可落库」的
    //  唯一可观测构造,HB-1 的 extra.budget_exceeded 用例依赖它)
    let (start, prefix_len, repeat, text) = if let Some(p) = input.find(MARK_REPEAT) {
        (p, MARK_REPEAT.len(), true, false)
    } else if let Some(p) = input.find(MARK_TEXT) {
        (p, MARK_TEXT.len(), false, true)
    } else {
        let p = input.find(MARK)?;
        (p, MARK.len(), false, false)
    };
    parse_tool_loop_marker(input, start, prefix_len, repeat, text)
}

/// 提取 [[tool_loop_fail:name|N args...]] 标记(前 N 轮正常、随后上游失败)。
pub(super) fn extract_tool_loop_fail_marker(
    input: &str,
) -> Option<(String, usize, String, bool, bool)> {
    const MARK: &str = "[[tool_loop_fail:";
    let p = input.find(MARK)?;
    parse_tool_loop_marker(input, p, MARK.len(), false, false)
}

/// 提取**跨提醒轮持久**的 [[tool_loop_any:...]] / [[tool_loop_any_text:...]] 标记。
///
/// TMR-5 的连续只读提醒会在工具轮之间追加一条 user 消息;普通 [[tool_loop:]]
/// 标记只认末条 user,提醒后即失效(这是 planner 侦察提醒用例的有意语义,不要改)。
/// 只读守卫用例需要「提醒后继续跑工具循环」,故单独提供 any 变体:标记从全量 user
/// 消息中查找,且只认 `tool_loop_any` 前缀,不影响普通标记的既有失活行为。
pub(super) fn extract_tool_loop_any_marker(
    input: &str,
) -> Option<(String, usize, String, bool, bool)> {
    const MARK_ANY_TEXT: &str = "[[tool_loop_any_text:";
    const MARK_ANY: &str = "[[tool_loop_any:";
    if let Some(p) = input.find(MARK_ANY_TEXT) {
        return parse_tool_loop_marker(input, p, MARK_ANY_TEXT.len(), false, true);
    }
    let p = input.find(MARK_ANY)?;
    parse_tool_loop_marker(input, p, MARK_ANY.len(), false, false)
}

/// TMR-5:工具循环的驱动标记优先看末条 user;末条 user 已被系统提醒(如连续只读
/// 「先落盘」提醒)替换时,仅对显式的 `tool_loop_any` 变体回退到全量 user 消息。
/// 普通 `tool_loop` 保持「末条 user 决定」的既有语义(planner 侦察提醒用例依赖它
/// 在提醒轮失效)。
pub(super) fn extract_tool_loop_marker_from_messages(
    messages: &[LlmMessage],
    last_user: &str,
) -> Option<(String, usize, String, bool, bool)> {
    extract_tool_loop_marker(last_user).or_else(|| {
        messages
            .iter()
            .rev()
            .filter(|m| m.role == "user")
            .find_map(|m| extract_tool_loop_any_marker(&m.content))
    })
}

/// 给每轮的工具参数注入判别字段 `"_mock_round": k`,使各轮指纹互不相同
/// (模拟真实 agent 逐轮携带新信息)。参数非 JSON 对象时原样返回
/// (此类用例不涉及重复调用熔断,保持兼容)。
pub(super) fn vary_tool_args(args: &str, round: usize) -> String {
    match serde_json::from_str::<serde_json::Value>(args) {
        Ok(serde_json::Value::Object(mut map)) => {
            map.insert("_mock_round".into(), serde_json::json!(round));
            serde_json::Value::Object(map).to_string()
        }
        _ => args.to_string(),
    }
}

/// 提取 [[empty_if:子串]] 标记;子串取到首个 "]]"(空白视为未命中)。
/// 命中后由调用方判定 system 消息是否含该子串,决定是否返回空内容。
pub(super) fn extract_empty_if_marker(input: &str) -> Option<String> {
    let start = input.find("[[empty_if:")?;
    let rest = &input[start + "[[empty_if:".len()..];
    let end = rest.find("]]")?;
    let needle = rest[..end].trim().to_string();
    if needle.is_empty() {
        None
    } else {
        Some(needle)
    }
}

/// 提取 [[reply_if:子串|内容]] 标记(可多条):按出现顺序返回首个「子串命中任一
/// system 消息」的钩子内容;子串为空或全部未命中返回 None。
/// 内容取到首个 "]]"(与 [[reply:]] 同截断语义;内容内含 "]]" 须用 \u005d 转义)。
/// 命中判定排除「钩子语法自身」的出现:任务目标文本常携带本钩子并被各阶段包进
/// system(如 custom 的任务目标上下文),其中的子串是数据不是指令,不视为命中。
pub(super) fn extract_reply_if_marker(input: &str, messages: &[LlmMessage]) -> Option<String> {
    const MARK: &str = "[[reply_if:";
    let mut search_from = 0usize;
    while let Some(rel) = input[search_from..].find(MARK) {
        let start = search_from + rel;
        let rest = &input[start + MARK.len()..];
        let end = rest.find("]]")?;
        let inner = &rest[..end];
        if let Some((needle, content)) = inner.split_once('|') {
            let needle = needle.trim();
            if !needle.is_empty() && system_contains_needle(messages, needle) {
                return Some(content.to_string());
            }
        }
        search_from = start + MARK.len();
    }
    None
}

/// 子串命中判定:任一 system 消息含该子串,且出现位置不是紧跟在 "[[reply_if:"
/// 之后(钩子语法自身的出现是数据,不算命中——否则携带钩子的目标文本被包进
/// system 后会在每个阶段自命中)。
pub(super) fn system_contains_needle(messages: &[LlmMessage], needle: &str) -> bool {
    messages.iter().filter(|m| m.role == "system").any(|m| {
        m.content
            .match_indices(needle)
            .any(|(idx, _)| !m.content[..idx].ends_with("[[reply_if:"))
    })
}

/// 提取 [[tool_if:子串|name {json}]] 标记(RPFLOW):标记从**末条 user** 提取,
/// 仅当任一 system 消息含「子串」时返回 (工具名, 参数 JSON)。
/// 与 [[tool:]] 的唯一差异 = **系统门控**:deep 模式的草稿/正文步在 mock 的
/// `tool_offered`「空列表 = 全放行」语义下同样会命中 [[tool:]],无法只让反思步触发;
/// 本钩子按 system 内容精确定位步骤(命中口径与 reply_if 完全一致)。
pub(super) fn extract_tool_if_marker(
    input: &str,
    messages: &[LlmMessage],
) -> Option<(String, String)> {
    const MARK: &str = "[[tool_if:";
    let start = input.find(MARK)?;
    let rest = &input[start + MARK.len()..];
    let end = rest.find("]]")?;
    let inner = &rest[..end];
    let (needle, payload) = inner.split_once('|')?;
    let needle = needle.trim();
    if needle.is_empty() || !system_contains_needle(messages, needle) {
        return None;
    }
    let (name, args) = payload.trim().split_once(' ')?;
    Some((name.trim().to_string(), args.trim().to_string()))
}

/// 提取 [[reply_if_any:子串|内容]] 标记:从**全量消息**扫描标记(而非只认末条 user),
/// 子串命中任一 system 消息即返回内容。TM-EMPTY-1:收尾提醒轮追加新 user 消息后,
/// 末条 user 提取的钩子会丢标记,本钩子供「规划器侦察终轮空文本+tool_calls →
/// 提醒轮产出计划 JSON」的端到端用例构造。
/// 截断语义与子串命中口径与 `extract_reply_if_marker` 完全一致(同一 helper),
/// 差异只在标记来源。
pub(super) fn extract_reply_if_any_marker(messages: &[LlmMessage]) -> Option<String> {
    const MARK: &str = "[[reply_if_any:";
    for m in messages {
        let mut search_from = 0usize;
        while let Some(rel) = m.content[search_from..].find(MARK) {
            let start = search_from + rel;
            let rest = &m.content[start + MARK.len()..];
            let end = rest.find("]]")?;
            let inner = &rest[..end];
            if let Some((needle, content)) = inner.split_once('|') {
                let needle = needle.trim();
                if !needle.is_empty() && system_contains_needle(messages, needle) {
                    return Some(content.to_string());
                }
            }
            search_from = start + MARK.len();
        }
    }
    None
}

/// 提取 [[fail:消息]] 标记;返回错误消息(模拟模型请求失败)
pub(super) fn extract_fail_marker(input: &str) -> Option<String> {
    let start = input.find("[[fail:")?;
    let rest = &input[start + "[[fail:".len()..];
    let end = rest.find("]]")?;
    let msg = rest[..end].trim().to_string();
    if msg.is_empty() {
        None
    } else {
        Some(msg)
    }
}

/// 拆分 [[fail:消息@分类]] 的分类后缀,返回 (消息, 分类)。
///
/// mock 没有真实 HTTP 交互,无法从状态码/传输错误映射出分类,故由测试**显式**声明
/// 期望分类(如 `@timeout`),而不是让上层再对文案做子串猜测——后者正是本次要删除的
/// 路径(见 `models/llm_error.rs`)。未声明时归为上游错误(可重试)。
pub(super) fn split_fail_kind(msg: &str) -> (String, LlmErrorKind) {
    for (suffix, kind) in [
        ("@timeout", LlmErrorKind::Timeout),
        ("@rate_limited", LlmErrorKind::RateLimited),
        ("@auth_failed", LlmErrorKind::AuthFailed),
        ("@generation_failed", LlmErrorKind::Generation),
        ("@upstream_error", LlmErrorKind::Upstream),
    ] {
        if let Some(head) = msg.strip_suffix(suffix) {
            return (head.trim().to_string(), kind);
        }
    }
    (msg.to_string(), LlmErrorKind::Upstream)
}

/// [[fail_times:N 消息@分类]] 的进程内剩余次数(TMR3-1 测试钩子)。
///
/// 键用 marker 全文:测试各自写唯一文案即可并行;同一进程内不重置——计数用尽后
/// 该 marker 永久恢复为成功分支,正好符合「前 N 次失败、之后成功」的用例语义。
pub(super) fn fail_times_remaining() -> &'static Mutex<HashMap<String, usize>> {
    static REMAINING: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    REMAINING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 提取 [[fail_times:N 消息@分类]]:返回 (marker 全文, N, 消息)。
/// 首个空白分隔次数与消息;次数非法/为 0/缺消息时不接管(回落其它钩子)。
pub(super) fn extract_fail_times_marker(input: &str) -> Option<(String, usize, String)> {
    const MARK: &str = "[[fail_times:";
    let start = input.find(MARK)?;
    let rest = &input[start + MARK.len()..];
    let end = rest.find("]]")?;
    let body = rest[..end].trim().to_string();
    let split = body.find(char::is_whitespace)?;
    let (count, msg) = body.split_at(split);
    let n = count.trim().parse::<usize>().ok()?;
    let msg = msg.trim().to_string();
    if n == 0 || msg.is_empty() {
        return None;
    }
    Some((body, n, msg))
}
