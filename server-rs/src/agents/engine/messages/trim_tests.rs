use super::*;
use crate::agents::engine::messages::inject::{MEMORY_SLOT_MARKER, SUMMARY_SLOT_MARKER};

/// trim_to_context:超预算时 system 截断必须保留尾部注入块(注入不能先于角色设定被切掉)
#[test]
fn trim_keeps_protected_inject_tail() {
    let mut ts = crate::services::token_service::TokenService::new();
    // 超长角色设定 + 尾部注入文本(简单模式「请将回复控制在 99 字以内。」)
    let long_desc = "长".repeat(2000);
    let inject_text = "\n\n请将回复控制在 99 字以内。".to_string();
    let sys_content = format!(
        "你是角色「测试」的扮演者与文学创作者,与用户进行沉浸式角色扮演 / 文学创作。\n\n角色设定:\n{long_desc}\n\n要求:以\"能否被称为一段好小说\"为最低验收标准。{inject_text}"
    );
    let mut messages = vec![
        LlmMessage::plain("system", &sys_content),
        LlmMessage::plain("user", "你好"),
    ];
    let protected_tail = inject_text.chars().count();
    // 极小预算 → 丢弃历史后仍超 → 截断 system,但尾部注入必须保留
    trim_to_context(
        &mut messages,
        Some(50),
        &mut ts,
        "deepseek-v4-flash",
        protected_tail,
    );
    assert_eq!(messages.len(), 2, "最新 user 消息必须保留");
    assert_eq!(messages[1].role, "user");
    assert!(
        messages[0].content.ends_with(inject_text.as_str()),
        "注入文本应保留在 system 尾部,实际: ...{}",
        messages[0]
            .content
            .chars()
            .rev()
            .take(40)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    );
    assert!(
        messages[0].content.chars().count() < sys_content.chars().count(),
        "system 应被截断压缩:原 {} 字符,截后 {} 字符",
        sys_content.chars().count(),
        messages[0].content.chars().count()
    );
}
/// trim_to_context:无注入时(protected_tail=0)行为与旧逻辑等价——从头部截断
#[test]
fn trim_without_inject_truncates_head() {
    let mut ts = crate::services::token_service::TokenService::new();
    let sys_content = format!(
        "你是角色「测试」,与用户进行沉浸式角色扮演对话。\n\n角色设定:\n{}",
        "长".repeat(2000)
    );
    let mut messages = vec![
        LlmMessage::plain("system", &sys_content),
        LlmMessage::plain("user", "你好"),
    ];
    trim_to_context(&mut messages, Some(50), &mut ts, "deepseek-v4-flash", 0);
    assert_eq!(messages.len(), 2, "最新 user 消息必须保留");
    assert_eq!(messages[1].role, "user");
    assert!(
        messages[0].content.starts_with("你是角色「测试」"),
        "无保护尾部时应从头部截断,保留开头,实际: {}",
        &messages[0].content[..20.min(messages[0].content.len())]
    );
}

/// ALGO-3/ALGO-6:裁剪返回的 (tokens, chars) 与全量口径一致
/// (含头部丢弃与 system 截断两条路径)。
#[test]
fn trim_to_context_returns_final_token_total_and_chars() {
    let model = "deepseek-v4-flash";
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = loop_messages(4, 10);
    let want = ts.count_message_tokens(&messages, model);
    let want_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
    let (got, got_chars) = trim_to_context(&mut messages, Some(10_000), &mut ts, model, 0);
    assert_eq!(got, want, "未裁剪时返回值应等于全量计数");
    assert_eq!(got_chars, want_chars, "未裁剪时字符数应等于全量口径");

    let (got, got_chars) = trim_to_context(&mut messages, Some(5), &mut ts, model, 0);
    let want = ts.count_message_tokens(&messages, model);
    let want_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
    assert_eq!(got, want, "裁剪(含 system 截断)后返回值应等于全量计数");
    assert_eq!(
        got_chars, want_chars,
        "裁剪(含 system 截断)后字符数应等于全量口径"
    );
}

/// 裁剪黄金测试：同时保留系统契约头、步骤/工具指南尾，丢弃中间非核心内容。
#[test]
fn trim_golden_keeps_contract_and_step_tool_tail() {
    let contract = "【核心运行时契约】系统权限规则不可修改。";
    let middle = "角色素材".repeat(3000);
    let tail = "【本步指令】完成当前步骤。\n\n【可用工具】仅按工具定义调用。";
    let mut messages = vec![
        LlmMessage::plain("system", &format!("{contract}\n{middle}\n{tail}")),
        LlmMessage::plain("user", "最新用户消息"),
    ];
    let mut ts = crate::services::token_service::TokenService::new();
    trim_to_context(
        &mut messages,
        Some(80),
        &mut ts,
        "deepseek-v4-flash",
        tail.chars().count(),
    );
    assert!(
        messages[0].content.contains(contract),
        "核心契约必须保留：{}",
        messages[0].content
    );
    assert!(
        messages[0].content.ends_with(tail),
        "步骤与工具指南尾必须保留：{}",
        messages[0].content
    );
    assert!(messages[0].content.contains("中间非核心内容已省略"));
}

/// trim_to_context:预算充足时不截断
#[test]
fn trim_does_nothing_when_within_budget() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain(
            "system",
            "你是角色「测试」,请回复。\n\n请将回复控制在 99 字以内。",
        ),
        LlmMessage::plain("user", "你好"),
    ];
    let original = messages.clone();
    trim_to_context(
        &mut messages,
        Some(100000),
        &mut ts,
        "deepseek-v4-flash",
        12,
    );
    assert_eq!(messages.len(), original.len());
    assert_eq!(messages[0].content, original[0].content);
    assert_eq!(messages[1].content, original[1].content);
}

/// trim_to_context 必须保护摘要槽:裁剪从摘要槽之后开始,不得删掉摘要
#[test]
fn trim_never_removes_summary_slot() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "系统提示"),
        LlmMessage::plain("system", "【早期对话摘要】\n很长的早期剧情摘要。"),
        LlmMessage::plain("user", "较早消息"),
        LlmMessage::plain("assistant", "较早回复"),
        LlmMessage::plain("user", "最新消息"),
    ];
    let head = protected_head_len(&messages);
    assert_eq!(head, 2, "system + 摘要槽都应受保护");
    trim_to_context(&mut messages, Some(30), &mut ts, "deepseek-v4-flash", 0);
    assert!(
        messages.iter().any(|m| m.content.contains("早期剧情摘要")),
        "极小预算下摘要槽也不得被裁掉: {:?}",
        messages
            .iter()
            .map(|m| m.content.chars().take(20).collect::<String>())
            .collect::<Vec<_>>()
    );
}

/// trim_to_context 必须保护记忆槽:极小预算下摘要槽与记忆槽都不得被裁掉
#[test]
fn trim_never_removes_memory_slot() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "系统提示"),
        LlmMessage::plain("system", "【早期对话摘要】\n早期剧情摘要。"),
        LlmMessage::plain("system", "【角色长期记忆】\n- 用户害怕打雷"),
        LlmMessage::plain("user", "较早消息"),
        LlmMessage::plain("user", "最新消息"),
    ];
    assert_eq!(
        protected_head_len(&messages),
        3,
        "system+摘要槽+记忆槽都应受保护"
    );
    trim_to_context(&mut messages, Some(30), &mut ts, "deepseek-v4-flash", 0);
    assert!(
        messages
            .iter()
            .any(|m| m.content.starts_with(MEMORY_SLOT_MARKER)),
        "极小预算下记忆槽也不得被裁掉: {:?}",
        messages
            .iter()
            .map(|m| m.content.chars().take(15).collect::<String>())
            .collect::<Vec<_>>()
    );
    assert!(
        messages
            .iter()
            .any(|m| m.content.starts_with(SUMMARY_SLOT_MARKER)),
        "摘要槽保护不受记忆槽影响"
    );
}

// ===== R3b:trim_tool_history(工具循环历史回灌上限)=====

/// 一轮工具循环消息:assistant(带 tool_calls + reasoning)+ 一条 tool 结果
fn tool_round(name: &str, call_id: &str, output: &str) -> Vec<LlmMessage> {
    tool_round_with_args(name, call_id, output, "{}")
}

/// 同上,但指定工具参数原文(用于验证参数回收)
fn tool_round_with_args(
    name: &str,
    call_id: &str,
    output: &str,
    arguments: &str,
) -> Vec<LlmMessage> {
    vec![
        LlmMessage {
            role: "assistant".into(),
            content: String::new(),
            reasoning_content: Some(format!("第{call_id}轮推理")),
            tool_calls: Some(vec![crate::models::types::ToolCallArgs {
                id: call_id.into(),
                name: name.into(),
                arguments: arguments.into(),
            }]),
            tool_call_id: None,
            images: Vec::new(),
        },
        LlmMessage {
            role: "tool".into(),
            content: output.into(),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: Some(call_id.into()),
            images: Vec::new(),
        },
    ]
}

/// system + user + n 轮工具循环(每轮 tool 输出 output_len 字符)
fn loop_messages(rounds: usize, output_len: usize) -> Vec<LlmMessage> {
    let mut msgs = vec![
        LlmMessage::plain("system", "系统提示"),
        LlmMessage::plain("user", "任务目标"),
    ];
    for i in 0..rounds {
        msgs.extend(tool_round(
            "read",
            &format!("call-{i}"),
            &format!("第{i}轮{}", "果".repeat(output_len)),
        ));
    }
    msgs
}

/// 第 idx 轮是否完整(tool 输出未被摘要)
fn round_intact(messages: &[LlmMessage], idx: usize) -> bool {
    messages.iter().any(|m| {
        m.tool_call_id.as_deref() == Some(format!("call-{idx}").as_str())
            && m.role == "tool"
            && !m.content.starts_with(TOOL_HISTORY_SUMMARY_PREFIX)
    })
}

/// keep-recent:超出 keep_rounds 的最老轮被摘要,最近 K 轮完整;system/user 不动
#[test]
fn tool_history_keeps_recent_k_rounds() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = loop_messages(4, 10);
    trim_tool_history(&mut messages, 2, 0, &mut ts, "deepseek-v4-flash");
    assert!(!round_intact(&messages, 0), "最老轮应被摘要: {messages:?}");
    assert!(!round_intact(&messages, 1), "次老轮应被摘要: {messages:?}");
    assert!(round_intact(&messages, 2), "倒数第二轮应完整保留");
    assert!(round_intact(&messages, 3), "最近一轮应完整保留");
    assert_eq!(messages[0].content, "系统提示", "system 不得被动");
    assert_eq!(messages[1].content, "任务目标", "user 目标不得被动");
    // 摘要文本可读:带工具名与原输出长度
    let summarized = messages
        .iter()
        .find(|m| m.tool_call_id.as_deref() == Some("call-0"))
        .unwrap();
    assert!(
        summarized.content.contains("read"),
        "摘要应含工具名: {}",
        summarized.content
    );
    assert!(
        summarized.content.contains("省略"),
        "摘要应含省略标记: {}",
        summarized.content
    );
}

/// 预算闸门:keep 之内仍超预算时,从最老轮继续摘要,但保底最近 1 轮完整
#[test]
fn tool_history_budget_summarizes_beyond_keep() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = loop_messages(4, 2000);
    // keep=3 本来允许 3 轮完整;极小预算应继续摘要更老轮,只剩最近 1 轮
    trim_tool_history(&mut messages, 3, 60, &mut ts, "deepseek-v4-flash");
    assert!(!round_intact(&messages, 0));
    assert!(!round_intact(&messages, 1));
    assert!(
        !round_intact(&messages, 2),
        "预算超限时 keep 之内的轮也应被摘要"
    );
    assert!(round_intact(&messages, 3), "保底:最近一轮始终完整");
}

/// ALGO-3:预算闸门的增量 total 必须与全量口径一致(含摘要轮与参数回收)。
#[test]
fn tool_history_incremental_total_matches_full_count() {
    let model = "deepseek-v4-flash";
    for &(rounds, keep, budget) in &[(4usize, 3usize, 60u32), (6, 2, 200), (8, 1, 40)] {
        let mut ts = crate::services::token_service::TokenService::new();
        let mut messages = loop_messages(rounds, 2000);
        let out = trim_tool_history(&mut messages, keep, budget, &mut ts, model);
        let full = ts.count_message_tokens(&messages, model);
        assert_eq!(
            out.total_tokens, full,
            "rounds={rounds} keep={keep} budget={budget} 增量计数应与全量一致"
        );
    }
}

/// 幂等 + 配对完整:二次调用结果不变;tool_call_id/tool_calls 配对不破坏;
/// 被摘要轮的 assistant reasoning_content 清空(推理内容对后续轮无用且占预算)
#[test]
fn tool_history_idempotent_and_preserves_pairing() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = loop_messages(4, 10);
    trim_tool_history(&mut messages, 2, 0, &mut ts, "deepseek-v4-flash");
    let once = messages.clone();
    trim_tool_history(&mut messages, 2, 0, &mut ts, "deepseek-v4-flash");
    assert_eq!(
        serde_json::to_string(&messages).unwrap(),
        serde_json::to_string(&once).unwrap(),
        "二次调用不得再改动(幂等)"
    );
    // 配对:每条 tool 消息的 tool_call_id 都能在某条 assistant 的 tool_calls 里找到
    for m in &messages {
        if m.role == "tool" {
            let cid = m.tool_call_id.as_deref().unwrap();
            let paired = messages.iter().any(|a| {
                a.role == "assistant"
                    && a.tool_calls
                        .as_ref()
                        .is_some_and(|cs| cs.iter().any(|c| c.id == cid))
            });
            assert!(paired, "tool 消息 {cid} 的 assistant 配对不得被破坏");
        }
    }
    // 被摘要轮的 assistant:tool_calls 保留(结构配对),reasoning 清空
    let a0 = messages
        .iter()
        .find(|a| {
            a.tool_calls
                .as_ref()
                .is_some_and(|cs| cs.iter().any(|c| c.id == "call-0"))
        })
        .unwrap();
    assert!(a0.tool_calls.is_some(), "被摘要轮的 tool_calls 不得删除");
    assert!(
        a0.reasoning_content.is_none(),
        "被摘要轮的 reasoning_content 应清空(省预算)"
    );
}

/// 关闭语义:轮数未超 keep 且预算禁用(0)时原样不动;无工具循环时无操作;
/// 非工具循环消息(尾部 assistant 文本)不受摘要影响
#[test]
fn tool_history_disabled_or_within_keep_is_noop() {
    let mut ts = crate::services::token_service::TokenService::new();
    // 轮数 2 <= keep 4,预算 0 = 禁用 → 不动
    let mut messages = loop_messages(2, 5000);
    let original = messages.clone();
    trim_tool_history(&mut messages, 4, 0, &mut ts, "deepseek-v4-flash");
    assert_eq!(
        serde_json::to_string(&messages).unwrap(),
        serde_json::to_string(&original).unwrap(),
        "未超 keep 且预算禁用时不得改动"
    );
    // 无工具循环(纯 system+user)→ 无操作
    let mut plain = vec![
        LlmMessage::plain("system", "系统提示"),
        LlmMessage::plain("user", "目标"),
    ];
    trim_tool_history(&mut plain, 1, 1, &mut ts, "deepseek-v4-flash");
    assert_eq!(plain.len(), 2);
    assert_eq!(plain[1].content, "目标");
    // 尾部非工具 assistant 文本(模型最终回复途中)不受摘要影响
    let mut with_tail = loop_messages(4, 10);
    with_tail.push(LlmMessage::plain("assistant", "正在整理最终答案"));
    trim_tool_history(&mut with_tail, 2, 0, &mut ts, "deepseek-v4-flash");
    assert_eq!(
        with_tail.last().unwrap().content,
        "正在整理最终答案",
        "非工具循环的尾部 assistant 消息不得被动"
    );
}

// ===== 2026-09-14:工具参数回收(plan 模式 prompt 失控修复)=====

/// 单轮参数体量即超预算时仍能收敛(此前的核心缺陷:闸门硬编码保底最近一轮,
/// 单轮超预算时永远无法达标 → prompt 无界膨胀,实测 88 万 token)
#[test]
fn tool_history_single_round_oversized_args_still_converges() {
    let mut ts = crate::services::token_service::TokenService::new();
    let model = "gpt-4o-mini";
    // 3 轮,每轮参数巨大(约 4000 字符),tool 输出很小
    let mut messages = vec![
        LlmMessage::plain("system", "系统提示"),
        LlmMessage::plain("user", "任务目标"),
    ];
    for i in 0..3 {
        messages.extend(tool_round_with_args(
            "write",
            &format!("call-{i}"),
            "ok",
            &format!("{{\"content\":\"{}\"}}", "参".repeat(4000)),
        ));
    }
    // 极小预算:即便摘要掉旧轮内容,剩下的大参数也必然超标
    let outcome = trim_tool_history(&mut messages, 4, 200, &mut ts, model);

    assert!(
        outcome.reclaimed_argument_rounds > 0,
        "应发生参数回收: {outcome:?}"
    );
    // 参数已被回收为占位 → 总量应大幅下降且收敛
    let total = ts.count_message_tokens(&messages, model);
    assert!(
        total <= 200,
        "参数回收后必须收敛到预算内,total={total},outcome={outcome:?}"
    );
    assert!(outcome.converged, "必须报告已收敛: {outcome:?}");
}

/// 参数回收保持合法 JSON 与 id(严格后端会解析 arguments,非法即 400)
#[test]
fn tool_history_reclaimed_arguments_stay_valid_json_and_keep_ids() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    for i in 0..3 {
        messages.extend(tool_round_with_args(
            "write",
            &format!("call-{i}"),
            "ok",
            &format!("{{\"content\":\"{}\"}}", "x".repeat(4000)),
        ));
    }
    trim_tool_history(&mut messages, 4, 200, &mut ts, "gpt-4o-mini");

    for m in messages.iter().filter(|m| m.role == "assistant") {
        for c in m.tool_calls.as_ref().unwrap() {
            // 占位必须是合法 JSON 对象
            let parsed: serde_json::Value = serde_json::from_str(&c.arguments)
                .unwrap_or_else(|e| panic!("占位必须是合法 JSON: {} ({e})", c.arguments));
            assert_eq!(parsed["_trimmed"], serde_json::json!(true));
            // id 与 name 保留 → 配对可用
            assert!(c.id.starts_with("call-"), "id 不得改动: {}", c.id);
            assert_eq!(c.name, "write", "name 不得改动");
        }
    }
    // 配对完整:每条 tool 消息仍能反查到 assistant
    for m in messages.iter().filter(|m| m.role == "tool") {
        let cid = m.tool_call_id.as_deref().unwrap();
        assert!(
            messages.iter().any(|a| a
                .tool_calls
                .as_ref()
                .is_some_and(|cs| cs.iter().any(|c| c.id == cid))),
            "tool {cid} 配对不得破坏"
        );
    }
}

/// 参数回收幂等:二次调用不再改动
#[test]
fn tool_history_argument_reclaim_is_idempotent() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    for i in 0..3 {
        messages.extend(tool_round_with_args(
            "write",
            &format!("call-{i}"),
            "ok",
            &format!("{{\"c\":\"{}\"}}", "x".repeat(3000)),
        ));
    }
    trim_tool_history(&mut messages, 4, 200, &mut ts, "gpt-4o-mini");
    let once = serde_json::to_string(&messages).unwrap();
    trim_tool_history(&mut messages, 4, 200, &mut ts, "gpt-4o-mini");
    assert_eq!(
        serde_json::to_string(&messages).unwrap(),
        once,
        "参数回收必须幂等"
    );
}

/// 预算充足时不做多余回收(不误伤)
#[test]
fn tool_history_no_reclaim_when_within_budget() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    for i in 0..3 {
        messages.extend(tool_round_with_args(
            "read",
            &format!("call-{i}"),
            "ok",
            "{\"path\":\"/tmp/a\"}",
        ));
    }
    let outcome = trim_tool_history(&mut messages, 4, 100_000, &mut ts, "gpt-4o-mini");
    assert_eq!(outcome.reclaimed_argument_rounds, 0, "预算充足不得回收参数");
    assert!(outcome.converged);
    assert!(
        messages.iter().any(|m| m
            .tool_calls
            .as_ref()
            .is_some_and(|cs| cs.iter().any(|c| c.arguments.contains("path")))),
        "参数原文应保留"
    );
}

/// 批次 3(HARNESS3-3)的公共构造:写类工具轮,参数含长正文(4000 字符)必然被回收。
fn write_round(call_id: &str, name: &str, args: &str) -> Vec<LlmMessage> {
    tool_round_with_args(name, call_id, &"结果".repeat(600), args)
}

/// **写类工具被摘要后,目标路径仍留在占位里** —— 这是台账那条实测缺陷的正解:
/// 旧占位只剩「工具 "fs_write" 原输出约 N 字符」,模型跨压缩后不知道自己改过哪些文件,
/// 于是重复读、重复改。
#[test]
fn tool_history_summary_keeps_state_anchor_for_write_tools() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    // 四轮:keep_rounds=1 → 前三轮被摘要化,最后一轮**原样保留**(所以断言只看前三条;
    // 早期版本拿最后一轮的 fs_read 断言「不带锚点」是错的——那一轮压根没被摘要)
    messages.extend(write_round(
        "c0",
        "fs_write",
        &format!(
            "{{\"path\":\"src/app/mod.rs\",\"content\":\"{}\"}}",
            "内".repeat(4000)
        ),
    ));
    messages.extend(write_round(
        "c1",
        "fs_edit",
        "{\"path\":\"src/db/repo.rs\",\"old\":\"a\",\"new\":\"b\"}",
    ));
    messages.extend(write_round(
        "c2",
        "fs_read",
        &format!(
            "{{\"path\":\"src/x.rs\",\"content\":\"{}\"}}",
            "y".repeat(4000)
        ),
    ));
    messages.extend(write_round("c3", "todo", "{}"));
    trim_tool_history(&mut messages, 1, 0, &mut ts, "gpt-4o-mini");

    let tool_contents: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == "tool")
        .map(|m| m.content.as_str())
        .collect();
    assert_eq!(tool_contents.len(), 4);
    assert!(
        tool_contents[0].starts_with(TOOL_HISTORY_SUMMARY_PREFIX),
        "前置:第一轮应已被摘要化: {}",
        tool_contents[0]
    );
    assert!(
        tool_contents[0].contains("src/app/mod.rs"),
        "fs_write 的占位应带目标路径,实际: {}",
        tool_contents[0]
    );
    assert!(
        tool_contents[1].contains("src/db/repo.rs"),
        "fs_edit 同理,实际: {}",
        tool_contents[1]
    );
    // 工作区只读工具(fs_read/fs_glob/fs_grep)同样保留路径/模式锚点,防止超 16 轮后重复读同一文件
    assert!(
        tool_contents[2].starts_with(TOOL_HISTORY_SUMMARY_PREFIX)
            && tool_contents[2].contains("src/x.rs"),
        "fs_read 被摘要后仍应保留目标路径锚点,实际: {}",
        tool_contents[2]
    );
    assert!(tool_contents[0].contains("fs_write"), "工具名仍须可见");
}

/// bash 的锚点是**命令首行**:多行命令不得整条塞回历史。
#[test]
fn bash_anchor_keeps_only_first_line() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    let long_cmd =
        "cargo test --all\r\n&& echo 一堆后续输出\r\n".to_string() + &"z".repeat(400);
    let args = format!("{{\"command\":{}}}", serde_json::Value::String(long_cmd));
    messages.extend(write_round("b0", "bash", &args));
    messages.extend(write_round("b1", "bash", "{\"command\":\"echo second\"}"));
    trim_tool_history(&mut messages, 1, 0, &mut ts, "gpt-4o-mini");
    let first = messages
        .iter()
        .find(|m| m.role == "tool")
        .map(|m| m.content.clone())
        .unwrap_or_default();
    assert!(
        first.contains("cargo test --all"),
        "应保留命令首行: {first}"
    );
    assert!(
        !first.contains("一堆后续输出"),
        "只取首行,不得把整条多行命令塞回历史: {first}"
    );
}

/// `fs_patch` 的锚点是**补丁目标路径清单**(值制),不是无信息量的首行
/// 「*** Begin Patch」——跨压缩后模型仍知道这轮补丁动过哪些文件(Q6)。
#[test]
fn patch_tool_anchor_lists_target_files_in_summary() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-x\n+y\n*** Add File: src/b.rs\n+z\n*** End Patch";
    let args = format!(
        "{{\"patch\":{}}}",
        serde_json::Value::String(patch.to_string())
    );
    messages.extend(write_round("p0", "fs_patch", &args));
    messages.extend(write_round("p1", "todo", "{}"));
    messages.extend(write_round("p2", "todo", "{}"));
    messages.extend(write_round("p3", "todo", "{}"));
    trim_tool_history(&mut messages, 1, 0, &mut ts, "gpt-4o-mini");
    let first = messages
        .iter()
        .find(|m| m.role == "tool")
        .map(|m| m.content.clone())
        .unwrap_or_default();
    assert!(
        first.contains("files=src/a.rs, src/b.rs"),
        "锚点应为补丁目标路径清单: {first}"
    );
    assert!(
        !first.contains("*** Begin Patch"),
        "不得把无信息量的补丁首行当锚点: {first}"
    );
}

/// `fs_patch` 的参数回收占位同样是**合法 JSON**,且 `files` 键带同一清单
/// (摘要句与占位两处消费同源,由 anchor_of 统一分派)。
#[test]
fn patch_tool_anchor_survives_argument_reclaim() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    for i in 0..3 {
        let args = format!(
            "{{\"patch\":{},\"pad\":\"{}\"}}",
            serde_json::Value::String("*** Update File: src/a.rs\n@@\n-x\n+y\n".to_string()),
            "x".repeat(4000)
        );
        messages.extend(write_round(&format!("p{i}"), "fs_patch", &args));
    }
    let outcome = trim_tool_history(&mut messages, 4, 200, &mut ts, "gpt-4o-mini");
    assert!(outcome.reclaimed_argument_rounds > 0, "{outcome:?}");
    for m in messages.iter().filter(|m| m.role == "assistant") {
        for c in m.tool_calls.as_ref().unwrap() {
            let parsed: serde_json::Value = serde_json::from_str(&c.arguments)
                .unwrap_or_else(|e| panic!("占位必须是合法 JSON: {} ({e})", c.arguments));
            assert_eq!(parsed["_trimmed"], serde_json::json!(true));
            assert_eq!(
                parsed["files"],
                serde_json::json!("src/a.rs"),
                "回收后应仍留着补丁目标路径: {}",
                c.arguments
            );
        }
    }
}

/// **参数回收后锚点仍在占位 JSON 里,且仍是合法 JSON**
/// (严格后端会解析 `arguments`,非法即 400;而参数恰恰是路径的唯一来源)。
#[test]
fn reclaimed_arguments_keep_anchor_and_stay_valid_json() {
    let mut ts = crate::services::token_service::TokenService::new();
    let mut messages = vec![
        LlmMessage::plain("system", "s"),
        LlmMessage::plain("user", "u"),
    ];
    for i in 0..3 {
        messages.extend(write_round(
            &format!("c{i}"),
            "fs_write",
            &format!(
                "{{\"path\":\"src/f{i}.rs\",\"content\":\"{}\"}}",
                "x".repeat(4000)
            ),
        ));
    }
    // 极小预算:逼出「摘要 + 参数回收」两步都跑
    let outcome = trim_tool_history(&mut messages, 4, 200, &mut ts, "gpt-4o-mini");
    assert!(outcome.reclaimed_argument_rounds > 0, "{outcome:?}");
    for m in messages.iter().filter(|m| m.role == "assistant") {
        for c in m.tool_calls.as_ref().unwrap() {
            let parsed: serde_json::Value = serde_json::from_str(&c.arguments)
                .unwrap_or_else(|e| panic!("占位必须是合法 JSON: {} ({e})", c.arguments));
            assert_eq!(parsed["_trimmed"], serde_json::json!(true));
            assert!(
                parsed["path"]
                    .as_str()
                    .is_some_and(|p| p.starts_with("src/f")),
                "回收后应仍留着目标路径: {}",
                c.arguments
            );
            assert!(
                parsed["chars"].is_number(),
                "原始字符数要保留: {}",
                c.arguments
            );
        }
    }
}

/// **锚点不等于放宽预算**:带锚点的摘要仍须远小于原文,且重复调用幂等
/// (否则本批就成了「为了记状态把历史灌回去」,正是 R3b 关掉的口子)。
#[test]
fn anchor_does_not_defeat_reclamation_and_is_idempotent() {
    let mut ts = crate::services::token_service::TokenService::new();
    let model = "gpt-4o-mini";
    let build = || {
        let mut messages = vec![
            LlmMessage::plain("system", "s"),
            LlmMessage::plain("user", "u"),
        ];
        for i in 0..4 {
            messages.extend(write_round(
                &format!("c{i}"),
                "fs_write",
                &format!(
                    "{{\"path\":\"src/m{}.rs\",\"content\":\"{}\"}}",
                    i,
                    "x".repeat(4000)
                ),
            ));
        }
        messages
    };
    let mut messages = build();
    let before = ts.count_message_tokens(&messages, model);
    trim_tool_history(&mut messages, 1, 0, &mut ts, model);
    let after = ts.count_message_tokens(&messages, model);
    // 回收力度不退化的**可直接核验形态**:每条被摘要化的 tool 消息都必须是有界短句。
    // (不用「总量必须降到 1/N」这类断言:最近一轮按设计整轮保留,比例随轮数浮动,
    //  早期版本据此写 20 倍就是把断言定在了被测性质之外 —— 自己踩到并改正。)
    let summarized: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == "tool")
        .map(|m| m.content.as_str())
        .filter(|c| c.starts_with(TOOL_HISTORY_SUMMARY_PREFIX))
        .collect();
    assert_eq!(summarized.len(), 3, "四轮 keep_rounds=1 → 前三轮应被摘要化");
    for c in &summarized {
        assert!(
            c.chars().count() < 200,
            "带锚点的占位必须仍是有界短句(否则等于没摘),实际 {} 字符: {}",
            c.chars().count(),
            c
        );
    }
    assert!(
        after * 3 < before,
        "总回收量应大幅下降:before={before} after={after}"
    );
    // 幂等:再摘要一轮不应有任何字面变化(锚点也不得重复追加)
    let snapshot: Vec<String> = messages.iter().map(|m| m.content.clone()).collect();
    trim_tool_history(&mut messages, 1, 0, &mut ts, model);
    for (m, old) in messages.iter().zip(snapshot.iter()) {
        assert_eq!(m.content, *old, "重复调用必须幂等");
    }
}
