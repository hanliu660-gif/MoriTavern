// executor 测试：自 executor.rs 搬出（C-2F-2 第一笔，纯搬运）。
// 首行 #![cfg(test)] 是 check-arch productionLineCount 的生产区切分标记，勿移。
#![cfg(test)]

use super::*;
use tokio::sync::mpsc;

use super::generation::add_usage;
#[test]
fn chat_and_archive_only_accept_advertised_tools() {
    let defs: Vec<_> = [
        "memory_write",
        "read",
        "worldbook_update",
        "not_a_tavern_tool",
    ]
    .into_iter()
    .map(|name| ToolDefinition {
        name: name.into(),
        description: String::new(),
        parameters: serde_json::json!({}),
    })
    .collect();
    let chat = ToolGate::chat(&defs);
    let archive = ToolGate::archive(&defs);
    assert!(!chat.excludes("read") && !archive.excludes("read"));
    assert!(!chat.excludes("memory_write") && archive.excludes("memory_write"));
    assert!(chat.excludes("worldbook_update") && !archive.excludes("worldbook_update"));
    for gate in [chat, archive] {
        assert!(gate.excludes("not_a_tavern_tool"));
        assert!(gate.excludes("role"));
    }
    for gate in [ToolGate::chat(&[]), ToolGate::archive(&[])] {
        assert!(gate.excludes("read"));
    }
}

#[test]
fn stopped_result_derives_flags_from_kind() {
    use super::super::tool_loop::LoopStopKind;

    let cases = [
        (LoopStopKind::TokenBudget, true, false),
        (LoopStopKind::RoundLimit, false, false),
        (LoopStopKind::Semantic, false, true),
        (LoopStopKind::RepeatedCall, false, true),
    ];
    for (kind, budget_stopped, guard_stopped) in cases {
        let result = ExecutorResult::stopped(
            "已有正文".into(),
            Some("stop".into()),
            LoopStop {
                kind,
                message: format!("{kind:?} 原因"),
                event_title: "事件",
                event_detail: String::new(),
            },
        );
        assert_eq!(result.budget_stopped, budget_stopped, "{kind:?}");
        assert_eq!(result.guard_stopped().is_some(), guard_stopped, "{kind:?}");
        assert_eq!(result.usage.total_tokens, 0, "停止处 usage 归零防双计");
        assert!(result.tool_calls.is_empty(), "停止处不再遗留待执行调用");
        assert_eq!(result.content, "已有正文", "停止处必须保留已有产出");
    }
}

// ===== 截断自愈(问题①)判定纯函数 =====

fn mk_result(content: &str, finish: Option<&str>, tool_calls: Vec<(&str, &str)>) -> ExecutorResult {
    ExecutorResult {
        content: content.into(),
        usage: TokenUsage::default(),
        interrupted: false,
        tool_calls: tool_calls
            .into_iter()
            .map(|(name, arguments)| ToolCallArgs {
                id: "c1".into(),
                name: name.into(),
                arguments: arguments.into(),
            })
            .collect(),
        reasoning: String::new(),
        finish_reason: finish.map(|s| s.into()),
        budget_stopped: false,
        stop: None,
        route_health: None,
    }
}

/// 半截 tool_call JSON + finish=length → 触发,成因指向工具参数截断
#[test]
fn heal_cause_detects_truncated_tool_call() {
    let r = mk_result(
        "",
        Some("length"),
        vec![("calculator", "{\"expression\": \"12*3")],
    );
    let cause = truncation_heal_cause(&r).expect("半截 tool_call 应触发自愈");
    assert!(cause.contains("工具参数 JSON 截断"), "{cause}");
    assert!(cause.contains("calculator"), "{cause}");
    // 正文非空但 tool_call 半截:同样触发(工具调用不可执行)
    let r2 = mk_result(
        "思考残余",
        Some("length"),
        vec![("agentgo", "{\"tasks\": [")],
    );
    assert!(truncation_heal_cause(&r2).is_some());
}

/// 空正文 + finish=length(推理烧光预算)→ 触发,成因为空内容
#[test]
fn heal_cause_detects_empty_content_length() {
    let r = mk_result("", Some("length"), vec![]);
    let cause = truncation_heal_cause(&r).unwrap();
    assert!(cause.contains("空内容"), "{cause}");
}

/// 不自愈的形态:普通文本截断(半截文本也是产出,既有语义)、正常收尾、
/// 合法 tool_call、无 finish_reason
#[test]
fn heal_cause_ignores_healthy_results() {
    // 半截文本截断:不触发(维持「截断仍 done」语义)
    assert!(
        truncation_heal_cause(&mk_result("这段成果被截断,后半", Some("length"), vec![])).is_none()
    );
    // 正常 stop:不触发
    assert!(truncation_heal_cause(&mk_result("", Some("stop"), vec![])).is_none());
    // length 但 tool_call 参数完整:正常执行,不触发
    assert!(truncation_heal_cause(&mk_result(
        "",
        Some("length"),
        vec![("calculator", "{\"expression\":\"1+1\"}")],
    ))
    .is_none());
    // 无 finish_reason:不触发
    assert!(truncation_heal_cause(&mk_result("", None, vec![])).is_none());
}

/// P2-1(2026-09-14):思考模型「推理耗尽预算」的成因必须被识别出来,
/// 与「输出预算本身不足」区分——前者需要一次给足预算,后者翻倍即可。
#[test]
fn heal_cause_identifies_reasoning_exhausted_budget() {
    let mut r = mk_result("", Some("length"), vec![]);
    r.reasoning = "推理内容很长".repeat(100);
    let cause = truncation_heal_cause(&r).unwrap();
    assert!(
        cause.contains("推理耗尽输出预算"),
        "应识别为推理挤占: {cause}"
    );
    assert!(cause.contains("字符"), "应带上推理长度便于诊断: {cause}");
}

/// 推理挤占时预算一次给足(而非仅翻倍),减少一次完整 LLM 往返;
/// 且严格受 CAP 封顶、不超上限。
#[test]
fn heal_budget_gives_enough_for_reasoning_exhaustion() {
    let mut r = mk_result("", Some("length"), vec![]);
    r.reasoning = "思考".repeat(200);
    // 已消耗 6000(推理占满),原预算 4000 → 翻倍仅 8000;
    // 推理感知应给 6000+4000=10000(新 CAP 131072 之下一路放行)
    r.usage.completion_tokens = 6000;
    let next = heal_budget_for(&r, 4000).unwrap();
    assert_eq!(next, 10000, "推理挤占时按已消耗+原预算给足");
    assert!(next > 8000, "应比单纯翻倍给得更多: {next}");
    // 封顶仍生效:给足值超过 CAP 时收敛到 CAP
    r.usage.completion_tokens = 200_000;
    assert_eq!(
        heal_budget_for(&r, 4000),
        Some(TRUNCATION_HEAL_MAX_TOKENS_CAP),
        "推理感知结果同样受 CAP 约束"
    );
}

/// 非推理形态维持既有「翻倍」语义(不改变原有行为)
#[test]
fn heal_budget_keeps_doubling_for_plain_truncation() {
    let r = mk_result("", Some("length"), vec![]);
    assert_eq!(heal_budget_for(&r, 1000), Some(2000), "无推理时仅翻倍");
    // 已封顶 → None(重发无意义)
    assert_eq!(heal_budget_for(&r, TRUNCATION_HEAL_MAX_TOKENS_CAP), None);
    assert_eq!(
        heal_budget_for(&r, 100_000),
        Some(TRUNCATION_HEAL_MAX_TOKENS_CAP),
        "翻倍后受 CAP 收敛"
    );
}

/// Err 形态判定:仅匹配连接器半截 tool_call flush 的专属文案
#[test]
fn heal_err_matches_connector_truncation_wording() {
    assert!(is_truncated_tool_call_error(
        "工具 \"agentgo\" 的 arguments 不是合法 JSON: {\"tasks\": ["
    ));
    assert!(!is_truncated_tool_call_error("上游连接超时"));
    assert!(!is_truncated_tool_call_error("生成已中断"));
}

/// 预算翻倍+封顶:1024→2048;8192→16384;封顶值 131072 之上不再重发(None)
#[test]
fn heal_budget_doubles_with_cap() {
    assert_eq!(doubled_heal_budget(1024), Some(2048));
    assert_eq!(doubled_heal_budget(4096), Some(8192));
    assert_eq!(doubled_heal_budget(8192), Some(16384));
    assert_eq!(doubled_heal_budget(131_072), None, "已封顶不重发");
    assert_eq!(doubled_heal_budget(u32::MAX), None, "饱和相乘不得溢出");
}

/// 仍能翻倍重发;旧封顶 8192 会让 16384 判定「重发无意义」而静默放弃自愈。
#[test]
fn heal_budget_still_grows_above_new_subagent_floor() {
    assert_eq!(
        doubled_heal_budget(16_384),
        Some(32_768),
        "下限之上的截断必须仍可自愈(旧封顶 8192 会返回 None)"
    );
    assert_eq!(doubled_heal_budget(65_536), Some(131_072));
}

/// token 预算判定边界(HB-1):预算 0 恒不触发;「达到」即算超限(与轮次上限同口径)
#[test]
fn budget_reached_boundaries() {
    assert!(!budget_reached(0, 0), "预算 0 = 关闭");
    assert!(!budget_reached(9_999, 0), "预算 0 时与用量无关");
    assert!(!budget_reached(1023, 1024), "低于预算不触发");
    assert!(budget_reached(1024, 1024), "等于预算即触发(达到即算超限)");
    assert!(budget_reached(1025, 1024), "超过预算触发");
    assert!(budget_reached(i64::MAX, 1), "极值不溢出");
}

/// 预算收尾的正文选择(D3):本轮有正文用本轮;只有工具调用则回退最近一次非空;
/// 两者皆空如实返回空(不伪造)
#[test]
fn budget_stop_content_prefers_current_then_falls_back() {
    assert_eq!(
        budget_stop_content("本轮正文".into(), "更早的正文"),
        "本轮正文",
        "本轮非空即用本轮"
    );
    assert_eq!(
        budget_stop_content(String::new(), "更早的正文"),
        "更早的正文",
        "本轮只有工具调用时回退最近非空正文(否则会被判「返回空内容」)"
    );
    assert_eq!(
        budget_stop_content("   \n".into(), "更早的正文"),
        "更早的正文",
        "纯空白等同空"
    );
    assert_eq!(
        budget_stop_content(String::new(), ""),
        "",
        "两者皆空如实返回空:不伪造正文"
    );
}

/// 旧调用方/聊天路径:缺省仍是 32 轮。
#[test]
fn missing_limit_keeps_default_32() {
    assert_eq!(resolve_max_rounds(None), Some(32));
}

#[test]
fn legacy_zero_cannot_disable_round_limit() {
    assert_eq!(resolve_max_rounds(Some(0)), Some(32));
}

/// 显式上限仍照常生效(聊天设置 / custom 节点级预算)。
#[test]
fn explicit_positive_limit_is_honored() {
    assert_eq!(resolve_max_rounds(Some(1)), Some(1));
    assert_eq!(resolve_max_rounds(Some(200)), Some(200));
}

/// Usage 分块同时写入局部结果与外部实时累加器;成功路径由返回值入账,
/// 外部累加器只服务失败/超时补偿(此处只锁「都收到了」)。
#[tokio::test]
async fn usage_chunk_feeds_both_local_and_live_accumulator() {
    let (tx, _rx) = mpsc::channel::<SseEvent>(4);
    let (flag, abort) = AbortFlag::new();
    let registry = crate::tools::registry::ToolRegistry::new();
    let mut local = TokenUsage::default();
    let mut live = TokenUsage::default();
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut calls = Vec::new();
    let mut finish_reason = None;
    let stopped = process_chunk(
        LlmStreamChunk::Usage {
            prompt_tokens: 10,
            completion_tokens: 4,
            total_tokens: 14,
            prompt_cache_hit_tokens: 2,
            prompt_cache_miss_tokens: 8,
            reasoning_tokens: 1,
        },
        &mut content,
        &mut reasoning,
        &mut calls,
        &mut local,
        Some(&mut live),
        &mut finish_reason,
        &registry,
        &tx,
        &abort,
        &flag,
        false,
        // 本用例只验证 usage 聚合,不验证思考透出(TMSHOW-1):保持 false(聊天路径口径)
        false,
    )
    .await
    .expect("Usage 分块不应失败");
    assert!(!stopped);
    for usage in [&local, &live] {
        assert_eq!(usage.prompt_tokens, 10);
        assert_eq!(usage.completion_tokens, 4);
        assert_eq!(usage.total_tokens, 14);
        assert_eq!(usage.prompt_cache_hit_tokens, 2);
        assert_eq!(usage.prompt_cache_miss_tokens, 8);
    }
}

/// 失败尝试补记走同一累加实现,不能漏字段。
#[test]
fn add_usage_accumulates_every_field() {
    let mut total = TokenUsage::default();
    let delta = TokenUsage {
        prompt_tokens: 1,
        completion_tokens: 2,
        total_tokens: 3,
        context_tokens: 4,
        prompt_cache_hit_tokens: 5,
        prompt_cache_miss_tokens: 6,
    };
    add_usage(&mut total, &delta);
    assert_eq!(total.prompt_tokens, 1);
    assert_eq!(total.completion_tokens, 2);
    assert_eq!(total.total_tokens, 3);
    assert_eq!(total.context_tokens, 4);
    assert_eq!(total.prompt_cache_hit_tokens, 5);
    assert_eq!(total.prompt_cache_miss_tokens, 6);
}

#[test]
fn interrupted_or_non_length_results_have_no_healing_request() {
    let mut result = ExecutorResult {
        content: String::new(),
        usage: TokenUsage::default(),
        interrupted: false,
        tool_calls: vec![],
        reasoning: String::new(),
        finish_reason: Some("stop".into()),
        budget_stopped: false,
        stop: None,
        route_health: None,
    };
    assert!(truncation_heal_cause(&result).is_none());
    for msg in [
        "连接中断",
        "鉴权失败",
        "超时",
        "网络连接失败",
        "请求频率过高",
    ] {
        assert!(!is_truncated_tool_call_error(msg));
    }
    result.finish_reason = Some("length".into());
    assert!(truncation_heal_cause(&result).is_some());
    result.interrupted = true;
    assert!(heal_budget_for(&result, 1024).is_none());
}
