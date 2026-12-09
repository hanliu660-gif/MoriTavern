#![cfg(test)]
use super::*;
use crate::parsing::world_book::WorldEntry;

fn entry(
    comment: &str,
    keys: Vec<&str>,
    content: &str,
    constant: bool,
    enabled: bool,
) -> WorldEntry {
    WorldEntry {
        id: 0,
        comment: comment.to_string(),
        keys: keys.into_iter().map(|s| s.to_string()).collect(),
        keys_secondary: Vec::new(),
        regex: None,
        use_regex: false,
        content: content.to_string(),
        constant,
        enabled,
        position: 0,
        depth: 4,
        scan_depth: None,
        order: 100,
        case_sensitive: false,
        sticky: 0,
        cooldown: 0,
        probability: 100,
        use_probability: false,
        role: None,
        decorators: Vec::new(),
        st: Default::default(),
    }
}

/// 构造正则条目
fn regex_entry(comment: &str, regex: &str, content: &str, enabled: bool) -> WorldEntry {
    WorldEntry {
        id: 0,
        comment: comment.to_string(),
        keys: Vec::new(),
        keys_secondary: Vec::new(),
        regex: Some(regex.to_string()),
        use_regex: true,
        content: content.to_string(),
        constant: false,
        enabled,
        position: 0,
        depth: 4,
        scan_depth: None,
        order: 100,
        case_sensitive: false,
        sticky: 0,
        cooldown: 0,
        probability: 100,
        use_probability: false,
        role: None,
        decorators: Vec::new(),
        st: Default::default(),
    }
}

fn message(role: &str, content: &str) -> MessageRecord {
    message_with(role, content, json!({}))
}

/// 带自定义 extra 的消息
fn message_with(role: &str, content: &str, extra: Value) -> MessageRecord {
    MessageRecord {
        id: 0,
        session_id: "s".into(),
        role: role.into(),
        content: content.into(),
        extra,
        created_at: "".into(),
    }
}

/// constant=true 始终注入,即使 key 未命中
#[test]
fn constant_entries_always_inject() {
    let entries = vec![entry(
        "世界观",
        vec!["兽人"],
        "这是一个兽人社会。",
        true,
        true,
    )];
    let history = vec![message("user", "你好")];
    let text = collect_world_text(&entries, &history, &mut AssistantVars::new()).unwrap();
    assert!(text.contains("兽人社会"));
    assert!(text.starts_with("世界书设定:"));
}

/// 非 constant 条目按 key 命中注入(大小写不敏感)
#[test]
fn keyword_entries_inject_on_match() {
    let entries = vec![entry("地点", vec!["图书馆"], "图书馆很安静。", false, true)];
    let history = vec![message("user", "我在图 书 馆里看书")];
    // 不含连续子串 → 不命中
    assert!(collect_world_text(&entries, &history, &mut AssistantVars::new()).is_none());
    let history2 = vec![message("user", "我在图书馆里看书")];
    let text = collect_world_text(&entries, &history2, &mut AssistantVars::new()).unwrap();
    assert!(text.contains("图书馆很安静"));
}

/// Phase 5:constant 条目在显式 use_probability=true 且 probability < 100 时遵守概率闸;
/// use_probability=false 或 probability=100 时仍恒定注入。
#[test]
fn constant_entries_honor_explicit_probability_below_100() {
    let mut e = entry("世界观", vec![], "常驻设定", true, true);
    e.use_probability = true;
    e.probability = 0; // 显式 0% → 不注入
    let history = vec![message("user", "你好")];
    assert!(
        collect_world_text(&[e.clone()], &history, &mut AssistantVars::new()).is_none(),
        "constant + use_probability=true + probability=0 应被概率门控拦下"
    );
    // probability=100 → 恒定注入
    e.probability = 100;
    let text = collect_world_text(&[e.clone()], &history, &mut AssistantVars::new())
        .expect("probability=100 的常驻条目必须注入");
    assert!(text.contains("常驻设定"));
    // use_probability=false 即使 probability=0 也恒定注入
    e.use_probability = false;
    e.probability = 0;
    let text2 = collect_world_text(&[e], &history, &mut AssistantVars::new())
        .expect("use_probability=false 的常驻条目必须注入");
    assert!(text2.contains("常驻设定"));
}

/// 触发条目参与概率:probability=0 时命中也不注入(证明门控确实作用于触发条目,
/// 与上一条共同锁定「概率只影响尾部注入、不影响 system 前缀」)
#[test]
fn triggered_entries_respect_probability() {
    let mut e = entry("地点", vec!["图书馆"], "图书馆很安静", false, true);
    e.use_probability = true;
    e.probability = 0;
    let history = vec![message("user", "我在图书馆")];
    assert!(
        collect_world_text(&[e], &history, &mut AssistantVars::new()).is_none(),
        "触发条目 probability=0 应被概率门控拦下"
    );
}

/// 未启用 / 非 constant 且无 key / 命中与否的多种组合
#[test]
fn disabled_and_keyless_entries_skipped() {
    let entries = vec![
        entry("禁用", vec!["图书馆"], "不应出现", false, false),
        entry("无key", vec![], "不应出现", false, true),
        entry("未命中", vec!["火车站"], "不应出现", false, true),
    ];
    let history = vec![message("user", "我在图书馆")];
    assert!(collect_world_text(&entries, &history, &mut AssistantVars::new()).is_none());
}

/// 多条目命中按注释分隔拼接
#[test]
fn multiple_matches_joined() {
    let entries = vec![
        entry("地点", vec!["图书馆"], "图书馆安静。", false, true),
        entry("人物", vec!["芽衣"], "芽衣是兔族少女。", true, true),
    ];
    let history = vec![message("user", "我在图书馆遇见芽衣")];
    let text = collect_world_text(&entries, &history, &mut AssistantVars::new()).unwrap();
    assert!(text.contains("图书馆安静"));
    assert!(text.contains("芽衣是兔族少女"));
    assert!(text.matches("[地点]").count() == 1);
}

/// 正则条目按模式命中注入
#[test]
fn regex_entries_inject_on_match() {
    let entries = vec![regex_entry(
        "日期",
        r"\d{4}-\d{2}-\d{2}",
        "日期相关设定",
        true,
    )];
    // 命中
    let history = vec![message("user", "今天是 2026-08-06,天气不错")];
    let text = collect_world_text(&entries, &history, &mut AssistantVars::new()).unwrap();
    assert!(text.contains("日期相关设定"));
    // 未命中
    let history2 = vec![message("user", "今天没有日期格式内容")];
    assert!(collect_world_text(&entries, &history2, &mut AssistantVars::new()).is_none());
}

/// 无效正则不命中;禁用的正则条目跳过
#[test]
fn invalid_or_disabled_regex_skipped() {
    let entries = vec![
        regex_entry("坏正则", "([", "不应出现", true),
        regex_entry("禁用", r"abc", "不应出现", false),
    ];
    let history = vec![message("user", "abc 内容")];
    assert!(collect_world_text(&entries, &history, &mut AssistantVars::new()).is_none());
}

/// 空 entries → None(不注入)
#[test]
fn empty_entries_none() {
    assert!(collect_world_text(&[], &[], &mut AssistantVars::new()).is_none());
}

/// WB-A(2026-10-11,决策 D1=B2):扫描池 = 窗口跨度内的**全部消息**,窗口仍按
/// 「最近 N 条 user 消息」计。会话尚短、窗口未被 user 消息数撑满时,跨度自起点计,
/// 开场白(首条 assistant 消息)随之入池——旧语义「只扫 user 消息」下本例恒不命中,
/// 实测 6/6 轮零注入(触发词只存在于 assistant 叙述中,条目永不激发)。
#[test]
fn assistant_text_in_window_triggers() {
    let entries = vec![entry("地点", vec!["图书馆"], "图书馆安静。", false, true)];
    let history = vec![
        message("assistant", "这里是图书馆,很安静"),
        message("user", "你好"),
    ];
    assert!(
        collect_world_text(&entries, &history, &mut AssistantVars::new()).is_some(),
        "窗口跨度内的 assistant 文本应参与触发扫描"
    );
}

/// Phase 5:窗口按逐条消息(user + assistant 合计)计数:depth=2 扫描最后 2 条消息。
#[test]
fn scan_window_counts_individual_messages() {
    let mut e = entry("地点", vec!["触发词"], "图书馆安静。", false, true);
    e.depth = 2;
    // 触发词在第 3 条(倒数第 3 条),超出最后 2 条窗口
    let out_of_window = vec![
        message("assistant", "甲触发词甲"),
        message("user", "u1"),
        message("assistant", "乙触发词乙"),
        message("user", "u2"),
        message("user", "u3"),
    ];
    assert!(
        collect_world_text(&[e.clone()], &out_of_window, &mut AssistantVars::new()).is_none(),
        "最后 2 条消息(u2, u3)之前的 assistant 文本应已滑出窗口"
    );
    // 触发词位于倒数第 2 条 assistant 消息内 → 命中
    let in_window = vec![
        message("user", "u1"),
        message("assistant", "甲"),
        message("user", "u2"),
        message("assistant", "乙触发词乙"),
        message("user", "u3"),
    ];
    assert!(
        collect_world_text(&[e], &in_window, &mut AssistantVars::new()).is_some(),
        "最后 2 条窗口内的 assistant 文本应命中"
    );
}

/// WB-A:scan_depth=0(不限制)时全部消息入池,含早已滑出 user 窗口的开场白
#[test]
fn scan_depth_zero_scans_all_messages() {
    let mut e = entry("旧图", vec!["地图"], "地图设定。", false, true);
    e.depth = 1;
    e.scan_depth = Some(0);
    let history = vec![
        message("assistant", "开场白里有地图"),
        message("user", "u1"),
        message("user", "u2"),
    ];
    assert!(collect_world_text(&[e], &history, &mut AssistantVars::new()).is_some());
}

/// Phase 5:仅含开场白的第 0 轮(`user_total == 0`, 1 条 assistant 消息)可正常触发关键词条目;
/// 真正空历史([])才不触发。
#[test]
fn greeting_only_turn_zero_triggers_and_empty_history_does_not() {
    let entries = vec![entry("地点", vec!["图书馆"], "图书馆安静。", false, true)];
    let greeting_only = vec![message("assistant", "这里是图书馆,很安静")];
    let hit = collect_world_text(&entries, &greeting_only, &mut AssistantVars::new());
    assert!(
        hit.as_deref().is_some_and(|t| t.contains("图书馆安静")),
        "开场白第 0 轮应触发关键词条目: {hit:?}"
    );
    assert!(collect_world_text(&entries, &[], &mut AssistantVars::new()).is_none());
}

/// system 角色消息不入扫描池(与消息数组侧「history 中的 system 跳过」同口径)
#[test]
fn system_message_text_does_not_trigger() {
    let entries = vec![entry("地点", vec!["图书馆"], "图书馆安静。", false, true)];
    let history = vec![
        message("system", "系统提示里提到图书馆"),
        message("user", "你好"),
    ];
    assert!(collect_world_text(&entries, &history, &mut AssistantVars::new()).is_none());
}

/// 扫描窗口兜底:条目未声明 scan_depth 时沿用条目 depth 作窗口
/// (存量卡行为不变;ST 语义上 depth 是插入深度,此处为兼容保留,见
/// parsing::world_book::scan_window_len)
#[test]
fn depth_limits_scan_window() {
    let mut e = entry("地点", vec!["图书馆"], "图书馆安静。", false, true);
    e.depth = 1;
    let history = vec![
        message("user", "上次去过图书馆"),
        message("user", "今天在家看书"),
    ];
    // 窗口 1 只扫最近 1 条用户消息("今天在家看书"),图书馆不命中
    assert!(collect_world_text(&[e.clone()], &history, &mut AssistantVars::new()).is_none());
    // 窗口 0 = 全部历史,命中
    e.depth = 0;
    assert!(collect_world_text(&[e], &history, &mut AssistantVars::new()).is_some());
}

/// 回归:角色卡把 depth 写在 extensions 内时,它作为窗口兜底须按该值生效。
/// 赛马娘卡的【开局】/【怪奇IF】条目作者设定 depth=2,而首楼界面替换后选项文案
/// 会继续留在历史里;旧实现把 depth 当缺省 4,使这些条目超出作者窗口后仍命中,
/// 污染提示词(实测:4 条消息窗口下误注入)。
#[test]
fn extensions_depth_limits_scan_window() {
    let raw = serde_json::json!({ "entries": [
        { "uid": 1, "comment": "【开局】野史大学习", "keys": ["野史大学习"],
          "content": "开局正文", "constant": false, "disable": false,
          "extensions": { "depth": 2 } }
    ] });
    let entries = crate::parsing::world_book::collect_entries(&raw);
    assert_eq!(entries[0].depth, 2, "extensions.depth 应被解析");
    assert_eq!(entries[0].scan_depth, None, "该卡未声明 scan_depth");

    // 关键词只在第 1 条,其后 3 条无关 → 共 4 条用户消息
    let history = vec![
        message("user", "【开场场景】野史大学习"),
        message("user", "无关消息一"),
        message("user", "无关消息二"),
        message("user", "无关消息三"),
    ];
    // 兜底窗口 2 只扫最近 2 条,关键词落在窗口外 → 不命中(旧实现缺省 4 会误命中)
    assert!(
        collect_world_text(&entries, &history, &mut AssistantVars::new()).is_none(),
        "extensions.depth=2 兜底窗口不应扫到 4 条窗口外的关键词"
    );
    // 关键词回到窗口内(最后一条)则命中
    let near = vec![
        message("user", "无关消息一"),
        message("user", "无关消息二"),
        message("user", "【开场场景】野史大学习"),
    ];
    assert!(collect_world_text(&entries, &near, &mut AssistantVars::new()).is_some());
}

/// 条目声明 scanDepth 时以它为准,depth 兜底不再参与 —— 吸血鬼卡格式条目
/// extensions.depth=1 但 (ST 语义)扫描窗口应由 scanDepth 决定;
/// 声明 scanDepth=0(全部历史)时必须扫到历史里的触发词。
#[test]
fn scan_depth_wins_over_depth_fallback() {
    let raw = serde_json::json!({ "entries": [
        { "uid": 1, "comment": "格式规范", "keys": ["system log"],
          "content": "仅输出一个 JSON", "constant": false, "disable": false,
          "extensions": { "depth": 1, "scan_depth": 0 } }
    ] });
    let entries = crate::parsing::world_book::collect_entries(&raw);
    let history = vec![
        message("user", "/* system log(IGNORE the line): */ 开场"),
        message("user", "无关消息一"),
        message("user", "无关消息二"),
    ];
    // depth=1 若当窗口会漏掉首条;scanDepth=0 应扫全部 → 命中
    assert!(
        collect_world_text(&entries, &history, &mut AssistantVars::new()).is_some(),
        "scanDepth=0 应覆盖 depth=1 兜底,扫全部历史"
    );
}

/// 副关键词(keysecondary)与主关键词并列命中
#[test]
fn secondary_keys_match() {
    let mut e = entry("地点", vec!["图书馆"], "图书馆安静。", false, true);
    e.keys_secondary = vec!["书库".to_string()];
    let history = vec![message("user", "今天去了书库")];
    assert!(collect_world_text(&[e], &history, &mut AssistantVars::new()).is_some());
}

/// 大小写敏感:case_sensitive=true 时需精确匹配
#[test]
fn case_sensitive_matching() {
    let mut e = entry("地点", vec!["Library"], "图书馆安静。", false, true);
    let history_lower = vec![message("user", "went to library")];
    // 默认不敏感 → 命中
    assert!(collect_world_text(&[e.clone()], &history_lower, &mut AssistantVars::new()).is_some());
    e.case_sensitive = true;
    // 敏感 → 小写 library 不命中大写 Library
    assert!(collect_world_text(&[e.clone()], &history_lower, &mut AssistantVars::new()).is_none());
    let history_cap = vec![message("user", "went to Library")];
    assert!(collect_world_text(&[e], &history_cap, &mut AssistantVars::new()).is_some());
}

/// 概率:use_probability + probability 控制命中后是否注入
#[test]
fn probability_gates_injection() {
    let mut e = entry("地点", vec!["图书馆"], "图书馆安静。", false, true);
    let history = vec![message("user", "我在图书馆")];
    // 未开概率 → 恒注入
    e.use_probability = false;
    assert!(collect_world_text(&[e.clone()], &history, &mut AssistantVars::new()).is_some());
    // 开概率 0% → 永不注入
    e.use_probability = true;
    e.probability = 0;
    assert!(collect_world_text(&[e.clone()], &history, &mut AssistantVars::new()).is_none());
    // 开概率 100% → 恒注入(roll 0-99 < 100 恒真)
    e.probability = 100;
    assert!(collect_world_text(&[e], &history, &mut AssistantVars::new()).is_some());
}

/// 注入顺序:position 升序 → order 升序(同 position 按 order 排序)
#[test]
fn entries_sorted_by_position_then_order() {
    // 通过 collect_entries 从 JSON 构造,验证排序(position→order→id)
    let raw = serde_json::json!({
        "entries": [
            { "uid": 1, "comment": "低序", "keys": ["图书馆"], "content": "低序内容", "constant": false, "disable": false, "position": 0, "order": 300 },
            { "uid": 2, "comment": "高序", "keys": ["图书馆"], "content": "高序内容", "constant": false, "disable": false, "position": 0, "order": 100 },
            { "uid": 3, "comment": "靠后", "keys": ["图书馆"], "content": "靠后内容", "constant": false, "disable": false, "position": 2 }
        ]
    });
    let entries = crate::parsing::world_book::collect_entries(&raw);
    let comments: Vec<&str> = entries.iter().map(|e| e.comment.as_str()).collect();
    assert_eq!(
        comments,
        vec!["高序", "低序", "靠后"],
        "应按 position→order 排序,实际 {comments:?}"
    );
    let history = vec![message("user", "我在图书馆")];
    let text = collect_world_text(&entries, &history, &mut AssistantVars::new()).unwrap();
    assert!(
        text.find("高序内容").unwrap() < text.find("低序内容").unwrap(),
        "同 position 按 order 升序注入"
    );
}

/// append_state_block:空变量树原样返回;有变量树时注入状态 JSON 与更新协议
#[test]
fn append_state_block_injects_state_and_protocol() {
    // 空树 → 不变
    let empty = AssistantVars::new();
    assert!(append_state_block(None, &empty).is_none());
    assert_eq!(
        append_state_block(Some("世界书设定:x".into()), &empty).as_deref(),
        Some("世界书设定:x")
    );

    // 有树 + 原 world_text 为空 → 仅状态块
    let vars = AssistantVars::from_value(serde_json::json!({"hp": 100, "好感": {"值": 50}}));
    let only = append_state_block(None, &vars).unwrap();
    assert!(only.contains("[当前状态]"), "{only}");
    assert!(only.contains("\"hp\":100"), "{only}");
    assert!(
        only.contains("[{\"op\":\"replace\",\"path\":\"/hp\",\"value\":88}]"),
        "应含 UpdateVariable 示例:{only}"
    );
    assert!(
        only.contains("<UpdateVariable>") && only.contains("</UpdateVariable>"),
        "{only}"
    );

    // 有树 + 原 world_text → 状态块追加在末尾
    let both = append_state_block(Some("世界书设定:\n[地点] 图书馆".into()), &vars).unwrap();
    assert!(both.starts_with("世界书设定:"), "{both}");
    assert!(
        both.contains("[当前状态]") && both.contains("</UpdateVariable>"),
        "{both}"
    );
    assert!(
        both.find("[当前状态]").unwrap() > both.find("图书馆").unwrap(),
        "状态块应在世界书之后:{both}"
    );
}

/// C7: 有界递归扫描遵守 exclude_recursion / prevent_recursion / delay_until_recursion
#[test]
fn bounded_recursion_respects_flags() {
    let mut e1 = entry("入口", vec!["车站"], "你来到三山市区。", false, true);
    e1.id = 1;
    let mut e2 = entry("城市", vec!["三山市"], "这里有神秘的星炬塔。", false, true);
    e2.id = 2;
    e2.st.delay_until_recursion = true;
    let mut e3 = entry("被禁止递归", vec!["星炬塔"], "不应被递归命中", false, true);
    e3.id = 3;
    e3.st.exclude_recursion = true;
    let mut e4 = entry("二跳", vec!["星炬塔"], "星炬塔二跳设定", false, true);
    e4.id = 4;
    let history = vec![message("user", "我们去车站吧")];
    let mut vars = AssistantVars::new();
    let grouped = collect_world_text_grouped(&[e1, e2, e3, e4], &history, &mut vars);
    let texts: String = grouped
        .triggered
        .iter()
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(texts.contains("三山市区"), "第0轮应命中入口: {texts}");
    assert!(
        texts.contains("星炬塔"),
        "第1轮递归应激活 delay_until_recursion 条目: {texts}"
    );
    assert!(
        texts.contains("星炬塔二跳设定"),
        "第2轮递归应激活二跳条目: {texts}"
    );
    assert!(
        !texts.contains("不应被递归命中"),
        "exclude_recursion 应禁止被递归触发: {texts}"
    );
}

/// C7: 会话级 sticky / cooldown 跨回合状态与历史回滚自愈
#[test]
fn sticky_and_cooldown_track_turns_and_reset_on_rollback() {
    let mut e = entry("状态事件", vec!["暗号"], "特殊事件正文", false, true);
    e.id = 77;
    e.depth = 1;
    e.sticky = 1;
    e.cooldown = 1;
    let mut timing = HashMap::new();
    let mut vars = AssistantVars::new();
    let mut run = |hist: &[MessageRecord], timing: &mut HashMap<i64, WorldTimingState>| {
        let mut ctx = crate::parsing::assistant::RenderCtx::new(&mut vars);
        collect_world_text_grouped_with_opts(
            std::slice::from_ref(&e),
            hist,
            &mut ctx,
            WorldScanOptions {
                max_recursion_depth: 0,
                timing: Some(timing),
                max_triggered_chars: None,
                ..Default::default()
            },
        )
        .triggered
        .len()
    };
    // 第 1 轮: 命中触发(triggered_at=1, sticky_until=2, cooldown_until=3)
    let h1 = vec![message("user", "暗号")];
    assert_eq!(run(&h1, &mut timing), 1);
    // 第 2 轮: 无关键词但处于 sticky=1 粘性期 → 持续注入
    let h2 = vec![message("user", "暗号"), message("user", "普通对话2")];
    assert_eq!(run(&h2, &mut timing), 1);
    // 第 3 轮: 即使再提暗号也处于 cooldown=1 冷却期 → 不触发
    let h3 = vec![
        message("user", "暗号"),
        message("user", "普通对话2"),
        message("user", "暗号"),
    ];
    assert_eq!(run(&h3, &mut timing), 0);
    // 第 4 轮: 冷却结束 → 再次命中
    let h4 = vec![
        message("user", "暗号"),
        message("user", "普通对话2"),
        message("user", "普通对话3"),
        message("user", "暗号"),
    ];
    assert_eq!(run(&h4, &mut timing), 1);
    // 回滚到第 1 轮: future timing 自动清理,可正常触发
    assert_eq!(run(&h1, &mut timing), 1);
}

/// C7: position=4(@D) 标记 at_depth 且默认角色为 system
#[test]
fn at_depth_position_marks_depth_metadata() {
    let mut e = entry("格式约束", vec!["开始"], "遵循格式", false, true);
    e.position = 4;
    e.depth = 1;
    let history = vec![message("user", "开始冒险")];
    let mut vars = AssistantVars::new();
    let grouped = collect_world_text_grouped(&[e], &history, &mut vars);
    assert_eq!(grouped.triggered.len(), 1);
    assert_eq!(grouped.triggered[0].at_depth, Some(1));
    assert_eq!(grouped.triggered[0].role, "system");
}

/// Phase 3: ST 核心装饰器 @@activate / @@dont_activate 优先级高于 constant
#[test]
fn core_decorators_activate_and_dont_activate_override_constant() {
    let mut blocked_const = entry("被禁常驻", vec![], "不应出现", true, true);
    blocked_const.decorators = vec!["@@dont_activate".into()];

    let mut forced = entry("无词强制", vec![], "必须出现", false, true);
    forced.decorators = vec!["@@activate".into(), "@@dont_activate".into()]; // @@activate 胜出

    let history = vec![message("user", "普通消息")];
    let mut vars = AssistantVars::new();
    let grouped = collect_world_text_grouped(&[blocked_const, forced], &history, &mut vars);
    assert_eq!(grouped.constant.len(), 1);
    assert!(grouped.constant[0].text.contains("必须出现"));
}

/// Phase 3: 八档位置落桶(含 outlet 降序 push) + placement=5 世界书正则 + delay/ignore_budget
#[test]
fn eight_position_buckets_outlet_desc_and_world_info_regex() {
    let mut e_before = entry("前置", vec![], "BEFORE_TXT", true, true);
    e_before.position = 0;
    e_before.order = 10;

    let mut e_out_hi = entry("出1", vec![], "OUT_HI", true, true);
    e_out_hi.position = 7;
    e_out_hi.order = 200;
    e_out_hi.st.outlet_name = "lore".into();

    let mut e_out_lo = entry("出2", vec![], "OUT_LO", true, true);
    e_out_lo.position = 7;
    e_out_lo.order = 50;
    e_out_lo.st.outlet_name = "lore".into();

    let mut e_delayed = entry("延迟", vec!["触发"], "DELAYED", false, true);
    e_delayed.st.delay = 3;

    let wi_regex = crate::parsing::regex_script::RegexScript {
        id: "r-wi".into(),
        script_name: "wi-clean".into(),
        find_regex: "/BEFORE_TXT/g".into(),
        replace_string: "CLEAN_BEFORE".into(),
        enabled: true,
        markdown_only: false,
        prompt_only: true,
        run_on_edit: false,
        min_depth: None,
        max_depth: None,
        placement: vec![crate::parsing::regex_script::PLACEMENT_WORLD_INFO],
        trim_strings: vec![],
        substitute_regex: 0,
    };

    let history = vec![message("user", "触发")];
    let mut vars = AssistantVars::new();
    let mut rctx = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let grouped = collect_world_text_grouped_with_opts(
        &[e_before, e_out_hi, e_out_lo, e_delayed],
        &history,
        &mut rctx,
        WorldScanOptions {
            prompt_regex: &[wi_regex],
            ..Default::default()
        },
    );
    // placement=5 正则已作用于世界书正文
    assert_eq!(grouped.st_buckets.before_char, vec!["CLEAN_BEFORE"]);
    // 7 档 outlet 唯一保持 order 降序(200 在 50 之前)
    assert_eq!(
        grouped.st_buckets.outlets.get("lore").map(String::as_str),
        Some("OUT_HI\nOUT_LO")
    );
    // delay=3 在 user_turn=1 时不得激活
    assert!(grouped.triggered.is_empty());
}

#[test]
fn stabilize_at_depth_hoists_static_constant_an_and_d4_but_clamps_dynamic_and_triggered() {
    let mut static_an = entry("角色B", vec![], "纯静态角色B设定", true, true);
    static_an.id = 1;
    static_an.position = 3; // ANBottom
    static_an.depth = 4;

    let mut static_d4 = entry("主角A", vec![], "纯静态主角A设定", true, true);
    static_d4.id = 2;
    static_d4.position = 4; // @D4
    static_d4.depth = 4;

    let mut dynamic_d4 = entry(
        "动态状态",
        vec![],
        "当前好感度：{{getvar::affection}}",
        true,
        true,
    );
    dynamic_d4.id = 3;
    dynamic_d4.position = 4; // @D4 但含动态宏，不可提到静态前缀！
    dynamic_d4.depth = 4;

    let mut trig_d4 = entry("触发设定", vec!["触发"], "绿灯触发设定", false, true);
    trig_d4.id = 4;
    trig_d4.position = 4; // @D4 触发条目
    trig_d4.depth = 4;

    let history = vec![message("user", "触发一下")];
    let mut vars = AssistantVars::new();
    let mut rctx = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let grouped = collect_world_text_grouped_with_opts(
        &[static_an, static_d4, dynamic_d4, trig_d4],
        &history,
        &mut rctx,
        WorldScanOptions {
            stabilize_at_depth: true,
            ..Default::default()
        },
    );

    // 1) 纯静态常驻 ANBottom(3) 与 @D4(4) 全部进入 after_char 静态前缀，不再落入滑动区
    assert!(grouped.st_buckets.an_bottom.is_empty());
    assert!(grouped
        .st_buckets
        .after_char
        .iter()
        .any(|s| s.contains("纯静态角色B设定")));
    assert!(grouped
        .st_buckets
        .after_char
        .iter()
        .any(|s| s.contains("纯静态主角A设定")));
    // 2) 动态宏常驻条目与绿灯触发 @D4 均不进静态前缀，而是压到 depth=0（历史末尾）
    assert!(!grouped
        .st_buckets
        .after_char
        .iter()
        .any(|s| s.contains("好感度")));
    assert_eq!(grouped.st_buckets.at_depth.len(), 2);
    for d in &grouped.st_buckets.at_depth {
        assert_eq!(
            d.depth, 0,
            "动态或触发型 @D>=2 应压到 depth=0: {:?}",
            d.source_id
        );
    }
}

#[test]
fn effective_recursion_depth_respects_character_book_flag_and_delay_entries() {
    let normal = entry("普通条目", vec!["关键词"], "正文", false, true);
    let mut delayed = entry("延迟递归条目", vec!["二跳"], "正文", false, true);
    delayed.st.delay_until_recursion = true;
    let mut delayed_disabled = entry("禁用延迟递归", vec!["二跳"], "正文", false, false);
    delayed_disabled.st.delay_until_recursion = true;

    // 默认未声明 recursive_scanning 且无启用的 delay_until_recursion → 0（防索引条目引爆整本世界书）
    assert_eq!(
        effective_recursion_depth(None, std::slice::from_ref(&normal)),
        0
    );
    assert_eq!(
        effective_recursion_depth(None, &[normal.clone(), delayed_disabled]),
        0
    );
    // 显式关闭即使存在 delay_until_recursion 也必须为 0
    assert_eq!(
        effective_recursion_depth(Some(false), &[normal.clone(), delayed.clone()]),
        0
    );
    // 显式开启或条目显式声明 delay_until_recursion → 3
    assert_eq!(
        effective_recursion_depth(Some(true), std::slice::from_ref(&normal)),
        3
    );
    assert_eq!(effective_recursion_depth(None, &[normal, delayed]), 3);
}

#[test]
fn inject_st_mvu_protocol_adds_update_variable_at_d0_only_when_missing() {
    let vars = AssistantVars::from_value(serde_json::json!({"hp": 100}));
    let empty_vars = AssistantVars::new();

    // 1) 空变量树不注入
    let mut b0 = StWorldBuckets::default();
    assert!(!inject_st_mvu_protocol_if_missing(
        &mut b0,
        &empty_vars,
        None
    ));
    assert!(b0.at_depth.is_empty());

    // 2) 非空变量树且世界书尚未包含 <UpdateVariable> → 自动补挂 @D0 协议
    let mut b1 = StWorldBuckets::default();
    b1.before_char.push("纯设定正文，无变量格式说明".into());
    assert!(inject_st_mvu_protocol_if_missing(&mut b1, &vars, None));
    assert_eq!(b1.at_depth.len(), 1);
    assert_eq!(b1.at_depth[0].depth, 0);
    assert!(b1.at_depth[0].content.contains("<UpdateVariable>"));
    assert!(b1.at_depth[0].content.contains("\"hp\":100"));

    // 3) 已有 <UpdateVariable> 协议时幂等跳过，不重复注入
    assert!(!inject_st_mvu_protocol_if_missing(&mut b1, &vars, None));
    assert_eq!(b1.at_depth.len(), 1);
}

#[test]
fn macro_keys_trigger_entries_in_worldbook_collection_and_recursion() {
    let e_user = entry(
        "用户专属",
        vec!["{{user}}的令牌"],
        "令牌触发了 {{getvar::city}} 的暗道",
        false,
        true,
    );
    let mut e_char_re = entry(
        "角色正则",
        vec!["/{{char}}的(?:短刀|匕首)/i"],
        "拔刀设定",
        false,
        true,
    );
    e_char_re.id = 2;
    let mut e_rec = entry(
        "递归变量词",
        vec!["{{getglobalvar::hidden_gate}}"],
        "暗道深处设定",
        false,
        true,
    );
    e_rec.id = 3;

    let history = vec![message("user", "我掏出旅人的令牌，顺手摸向爱丽丝的匕首")];
    let mut vars = AssistantVars::new();
    let mut scopes = crate::parsing::scopes::ScopeVars::default();
    scopes.with_scope(
        crate::parsing::scopes::Scope::Global,
        "",
        serde_json::json!({ "hidden_gate": "暗道" }),
    );
    let mut rctx = crate::parsing::assistant::RenderCtx {
        vars: &mut vars,
        data: crate::parsing::assistant::RenderCtxData {
            scopes: Some(&mut scopes),
            ..Default::default()
        },
    };
    let session_vars = HashMap::from([("city".to_string(), "雾港".to_string())]);
    let grouped = collect_world_text_grouped_with_opts(
        &[e_user, e_char_re, e_rec],
        &history,
        &mut rctx,
        WorldScanOptions {
            max_recursion_depth: 2,
            regex_macros: Some(crate::parsing::regex_script::RegexMacroCtx::new(
                "旅人",
                "爱丽丝",
            )),
            session_vars: Some(&session_vars),
            ..Default::default()
        },
    );
    let all_text: String = grouped
        .triggered
        .iter()
        .map(|x| x.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all_text.contains("令牌触发了"),
        "user 宏关键词应触发: {all_text}"
    );
    assert!(
        all_text.contains("拔刀设定"),
        "char 正则宏关键词应触发: {all_text}"
    );
    assert!(
        all_text.contains("暗道深处设定"),
        "递归轮 globalvar 宏关键词应触发: {all_text}"
    );
}

#[test]
fn worldbook_placement_regex_expands_session_and_global_vars() {
    let e_const = entry(
        "世界书宏正则",
        vec![],
        "原词 A.B+ 以及 [全局词] <噪声>旅人</噪声>",
        true,
        true,
    );
    let wi_regex = crate::parsing::regex_script::RegexScript {
        id: "r-wi-macro".into(),
        script_name: "wi-macro-sub".into(),
        find_regex: "/({{getvar::tok}}|{{getglobalvar::g_tok}})/g".into(),
        replace_string: "「$1→{{CHAR}}」".into(),
        enabled: true,
        markdown_only: false,
        prompt_only: false,
        run_on_edit: false,
        min_depth: None,
        max_depth: None,
        placement: vec![crate::parsing::regex_script::PLACEMENT_WORLD_INFO],
        trim_strings: vec!["{{getglobalvar::trim_prefix}}".into()],
        substitute_regex: 2,
    };

    let history = vec![message("user", "开始")];
    let mut vars = AssistantVars::new();
    let mut scopes = crate::parsing::scopes::ScopeVars::default();
    scopes.with_scope(
        crate::parsing::scopes::Scope::Global,
        "",
        serde_json::json!({ "g_tok": "[全局词]", "trim_prefix": "[" }),
    );
    let mut rctx = crate::parsing::assistant::RenderCtx {
        vars: &mut vars,
        data: crate::parsing::assistant::RenderCtxData {
            scopes: Some(&mut scopes),
            ..Default::default()
        },
    };
    let session_vars = HashMap::from([("tok".to_string(), "A.B+".to_string())]);
    let grouped = collect_world_text_grouped_with_opts(
        &[e_const],
        &history,
        &mut rctx,
        WorldScanOptions {
            prompt_regex: &[wi_regex],
            regex_macros: Some(crate::parsing::regex_script::RegexMacroCtx::new(
                "旅人",
                "爱丽丝",
            )),
            session_vars: Some(&session_vars),
            ..Default::default()
        },
    );
    assert_eq!(
        grouped.st_buckets.before_char,
        vec!["原词 「A.B+→爱丽丝」 以及 「全局词]→爱丽丝」 <噪声>旅人</噪声>"]
    );
}

/// Phase 3:对齐 MagVarUpdate filter_entries.ts:
/// - 常规剧情装配(is_extra_analysis = false)排除仅含 `[mvu_update]` 的条目(常量与关键词触发均排除),
///   保留 `[mvu_plot]`、双标 `[mvu_plot][mvu_update]` 与普通条目,且不影响 `[InitVar]` 收集;
/// - 额外分析阶段(is_extra_analysis = true)反过来保留 `[mvu_update]` 并排除仅含 `[mvu_plot]` 的条目。
#[test]
fn filters_mvu_update_and_mvu_plot_entries_by_stage_while_preserving_initvar() {
    let mut e_update_const = entry(
        "[mvu_update]变量更新规则",
        vec![],
        "仅供更新阶段规则",
        true,
        true,
    );
    e_update_const.id = 1;
    let mut e_update_trig = entry(
        "[MVU_UPDATE]触发更新规则",
        vec!["触发词"],
        "触发更新规则",
        false,
        true,
    );
    e_update_trig.id = 2;
    let mut e_plot = entry("[mvu_plot]剧情设定", vec![], "正文剧情核心设定", true, true);
    e_plot.id = 3;
    let mut e_both = entry(
        "[mvu_plot][mvu_update]共享状态",
        vec![],
        "双阶段共享内容",
        true,
        true,
    );
    e_both.id = 4;
    let mut e_normal = entry("普通设定", vec![], "常规世界观", true, true);
    e_normal.id = 5;
    let mut e_initvar = entry("[InitVar]", vec![], "hp: 100", false, false);
    e_initvar.id = 6;

    let entries = vec![
        e_update_const,
        e_update_trig,
        e_plot,
        e_both,
        e_normal,
        e_initvar,
    ];
    let history = vec![message("user", "提到触发词")];

    // 1. [InitVar] 收集不受影响
    let init = crate::parsing::assistant::collect_init_vars(&entries);
    assert_eq!(init.get_value("hp"), Some(&json!(100)));

    // 2. 常规剧情装配(默认 is_extra_analysis = false):排除 [mvu_update] 专用条目
    let mut vars_story = AssistantVars::new();
    let story = collect_world_text_grouped(&entries, &history, &mut vars_story);
    let story_all: String = story
        .constant
        .iter()
        .chain(story.triggered.iter())
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !story_all.contains("仅供更新阶段规则"),
        "常规剧情应排除常驻 [mvu_update]: {story_all}"
    );
    assert!(
        !story_all.contains("触发更新规则"),
        "常规剧情应排除触发 [MVU_UPDATE]: {story_all}"
    );
    assert!(
        story_all.contains("正文剧情核心设定"),
        "常规剧情应保留 [mvu_plot]"
    );
    assert!(
        story_all.contains("双阶段共享内容"),
        "常规剧情应保留双标条目"
    );
    assert!(story_all.contains("常规世界观"), "常规剧情应保留普通条目");
    let bucket_joined = story.st_buckets.before_char.join("\n");
    assert!(!bucket_joined.contains("仅供更新阶段规则"));
    assert!(bucket_joined.contains("正文剧情核心设定"));

    // 3. 额外分析阶段(is_extra_analysis = true):保留 [mvu_update] 与双标,排除仅含 [mvu_plot] 的条目
    let mut vars_extra = AssistantVars::new();
    let mut rctx = crate::parsing::assistant::RenderCtx::new(&mut vars_extra);
    let extra = collect_world_text_grouped_with_opts(
        &entries,
        &history,
        &mut rctx,
        WorldScanOptions {
            is_extra_analysis: true,
            ..Default::default()
        },
    );
    let extra_all: String = extra
        .constant
        .iter()
        .chain(extra.triggered.iter())
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        extra_all.contains("仅供更新阶段规则"),
        "额外分析应保留 [mvu_update]"
    );
    assert!(
        extra_all.contains("触发更新规则"),
        "额外分析应保留触发 [MVU_UPDATE]"
    );
    assert!(
        !extra_all.contains("正文剧情核心设定"),
        "额外分析应排除仅含 [mvu_plot] 的条目"
    );
    assert!(
        extra_all.contains("双阶段共享内容"),
        "额外分析应保留双标条目"
    );
}

#[test]
fn phase5_message_count_timing_sticky_cooldown_delay() {
    let mut e_delay = entry("延迟条目", vec!["触发"], "延迟内容", false, true);
    e_delay.id = 10;
    e_delay.st.delay = 3;

    let mut e_sticky_cd = entry("粘性冷却", vec!["火焰"], "火焰爆发", false, true);
    e_sticky_cd.id = 11;
    e_sticky_cd.sticky = 2;
    e_sticky_cd.cooldown = 2;

    let entries = vec![e_delay, e_sticky_cd];
    let mut timing: HashMap<i64, WorldTimingState> = HashMap::new();

    // 2 条消息(assistant + user): delay=3 尚未达到; 火焰在 msg_count=2 首次命中 -> sticky_until=4, cooldown_until=6
    let h2 = vec![message("assistant", "开场白"), message("user", "触发 火焰")];
    let mut vars = AssistantVars::new();
    let mut rctx = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let g2 = collect_world_text_grouped_with_opts(
        &entries,
        &h2,
        &mut rctx,
        WorldScanOptions {
            timing: Some(&mut timing),
            ..Default::default()
        },
    );
    let t2: String = g2.triggered.iter().map(|i| i.text.as_str()).collect();
    assert!(
        !t2.contains("延迟内容"),
        "msg_count=2 < delay=3 不应触发: {t2}"
    );
    assert!(
        t2.contains("火焰爆发"),
        "msg_count=2 首次命中火焰应触发: {t2}"
    );

    // 3 条消息(无关键词): delay=3 满足若含关键词; 火焰仍在 sticky 期内(3 <= 4) 即使无关键词也保持触发
    let h3 = vec![
        message("assistant", "开场白"),
        message("user", "触发 火焰"),
        message("assistant", "普通回复"),
    ];
    let mut rctx3 = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let g3 = collect_world_text_grouped_with_opts(
        &entries,
        &h3,
        &mut rctx3,
        WorldScanOptions {
            timing: Some(&mut timing),
            ..Default::default()
        },
    );
    let t3: String = g3.triggered.iter().map(|i| i.text.as_str()).collect();
    assert!(
        t3.contains("延迟内容"),
        "msg_count=3 >= delay=3 应触发: {t3}"
    );
    assert!(
        t3.contains("火焰爆发"),
        "msg_count=3 在 sticky 窗口(<=4)内应保持激活: {t3}"
    );

    // 5 条消息(超过 sticky_until=4，落在 cooldown_until=6 内): 即使新消息再次提及火焰也处于冷却期被拦截
    let h5 = vec![
        message("assistant", "a1"),
        message("user", "u1"),
        message("assistant", "a2"),
        message("user", "u2"),
        message("assistant", "再次出现火焰"),
    ];
    let mut rctx5 = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let g5 = collect_world_text_grouped_with_opts(
        &entries,
        &h5,
        &mut rctx5,
        WorldScanOptions {
            timing: Some(&mut timing),
            ..Default::default()
        },
    );
    let t5: String = g5.triggered.iter().map(|i| i.text.as_str()).collect();
    assert!(
        !t5.contains("火焰爆发"),
        "msg_count=5 在 cooldown(<=6)内不应重触发: {t5}"
    );

    // 7 条消息(超过 cooldown_until=6): 再次提及火焰可重新激活
    let mut h7 = h5;
    h7.push(message("user", "u3"));
    h7.push(message("assistant", "冷却结束后的火焰"));
    let mut rctx7 = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let g7 = collect_world_text_grouped_with_opts(
        &entries,
        &h7,
        &mut rctx7,
        WorldScanOptions {
            timing: Some(&mut timing),
            ..Default::default()
        },
    );
    let t7: String = g7.triggered.iter().map(|i| i.text.as_str()).collect();
    assert!(
        t7.contains("火焰爆发"),
        "msg_count=7 冷却结束后应重新激活: {t7}"
    );
}

#[test]
fn phase5_extra_scan_fields_match_flags_and_parsing() {
    let raw_book = serde_json::json!({
        "character_book": {
            "entries": [{
                "keys": ["test"],
                "content": "body",
                "enabled": true,
                "match_persona_description": true,
                "matchCharacterDescription": true,
                "match_character_personality": true,
                "extensions": {
                    "match_character_depth_prompt": true,
                    "matchScenario": true,
                    "match_creator_notes": true
                },
                "characterFilter": {
                    "isExclude": false,
                    "names": ["Alice.png"],
                    "tags": ["fantasy"]
                },
                "triggers": ["normal", "continue"]
            }]
        }
    });
    let parsed_entries = crate::parsing::world_book::character_book_entries(&raw_book);
    assert_eq!(parsed_entries.len(), 1);
    let st = &parsed_entries[0].st;
    assert!(st.match_persona_description);
    assert!(st.match_character_description);
    assert!(st.match_character_personality);
    assert!(st.match_character_depth_prompt);
    assert!(st.match_scenario);
    assert!(st.match_creator_notes);
    assert_eq!(st.triggers, vec!["normal", "continue"]);
    let cf = st
        .character_filter
        .as_ref()
        .expect("应解析 characterFilter");
    assert!(!cf.is_exclude);
    assert_eq!(cf.names, vec!["Alice.png"]);
    assert_eq!(cf.tags, vec!["fantasy"]);

    let make = |id: i64, key: &str, content: &str| {
        let mut e = entry(content, vec![key], content, false, true);
        e.id = id;
        e
    };
    let mut e_persona = make(1, "北方游侠", "命中人设");
    e_persona.st.match_persona_description = true;
    let mut e_desc = make(2, "银发剑士", "命中角色描述");
    e_desc.st.match_character_description = true;
    let mut e_pers = make(3, "外冷内热", "命中性格");
    e_pers.st.match_character_personality = true;
    let mut e_depth = make(4, "深层指令词", "命中深度提示");
    e_depth.st.match_character_depth_prompt = true;
    let mut e_scen = make(5, "雪山客栈", "命中场景");
    e_scen.st.match_scenario = true;
    let mut e_notes = make(6, "作者备注词", "命中作者注");
    e_notes.st.match_creator_notes = true;
    let e_disabled = make(7, "雪山客栈", "未开开关不应命中");

    let entries = vec![
        e_persona, e_desc, e_pers, e_depth, e_scen, e_notes, e_disabled,
    ];
    let history = vec![message("user", "普通寒暄不含上述任何词")];
    let mut vars = AssistantVars::new();
    let mut rctx = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let grouped = collect_world_text_grouped_with_opts(
        &entries,
        &history,
        &mut rctx,
        WorldScanOptions {
            extra_scan: WorldExtraScanFields {
                persona_description: "我是一名北方游侠",
                character_description: "她是银发剑士",
                character_personality: "性格外冷内热",
                character_depth_prompt: "牢记深层指令词",
                scenario: "大雪封山的雪山客栈",
                creator_notes: "附带作者备注词",
                injected_scan_texts: Vec::new(),
            },
            ..Default::default()
        },
    );
    let all: String = grouped.triggered.iter().map(|i| i.text.as_str()).collect();
    for want in [
        "命中人设",
        "命中角色描述",
        "命中性格",
        "命中深度提示",
        "命中场景",
        "命中作者注",
    ] {
        assert!(all.contains(want), "应命中 {want}: {all}");
    }
    assert!(
        !all.contains("未开开关不应命中"),
        "未开启 match_scenario 时不应扫描 scenario: {all}"
    );
}

#[test]
fn phase5_character_filter_and_triggers_and_multi_group_split() {
    let mut e_inc_name = entry("仅爱丽丝", vec!["你好"], "爱丽丝专属", false, true);
    e_inc_name.id = 1;
    e_inc_name.st.character_filter = Some(crate::parsing::world_book_match::CharacterFilter {
        is_exclude: false,
        names: vec!["Alice.png".into()],
        tags: vec![],
    });

    let mut e_exc_tag = entry("排除科幻", vec!["你好"], "非科幻专属", false, true);
    e_exc_tag.id = 2;
    e_exc_tag.st.character_filter = Some(crate::parsing::world_book_match::CharacterFilter {
        is_exclude: true,
        names: vec![],
        tags: vec!["sci-fi".into()],
    });

    let mut e_trig_cont = entry("仅续写", vec!["你好"], "续写触发", false, true);
    e_trig_cont.id = 3;
    e_trig_cont.st.triggers = vec!["continue".into(), "regenerate".into()];

    // 多组逗号拆分: 组A,组B 激活后应同时阻断 组A 与 组B 的其它条目
    let mut e_g_both = entry("双组常驻", vec![], "双组胜出", true, true);
    e_g_both.id = 4;
    e_g_both.st.group = "groupA, groupB".into();

    let mut e_g_a = entry("组A落选", vec!["你好"], "组A不应出现", false, true);
    e_g_a.id = 5;
    e_g_a.st.group = "groupA".into();

    let mut e_g_b = entry("组B落选", vec!["你好"], "组B不应出现", false, true);
    e_g_b.id = 6;
    e_g_b.st.group = "groupB".into();

    // constant + use_probability=false 即使 probability=0 也仍 100% 激活
    let mut e_const_no_prob = entry("无概率常驻", vec![], "必定常驻", true, true);
    e_const_no_prob.id = 7;
    e_const_no_prob.use_probability = false;
    e_const_no_prob.probability = 0;

    let entries = vec![
        e_inc_name,
        e_exc_tag,
        e_trig_cont,
        e_g_both,
        e_g_a,
        e_g_b,
        e_const_no_prob,
    ];
    let history = vec![message("user", "你好")];
    let mut vars = AssistantVars::new();

    // 1) Alice (tags=["fantasy"]) + normal: 爱丽丝专属✓, 非科幻专属✓, 仅续写✗, 双组胜出✓, 组A/组B✗, 必定常驻✓
    let mut rctx1 = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let g1 = collect_world_text_grouped_with_opts(
        &entries,
        &history,
        &mut rctx1,
        WorldScanOptions {
            generation_type: Some("normal"),
            character_filter_ctx: WorldCharacterFilterCtx {
                character_id: "char-1",
                character_name: "Alice",
                character_avatar: "/api/avatars/Alice.png",
                character_tags: vec!["fantasy".into()],
            },
            ..Default::default()
        },
    );
    let text1: String = g1
        .constant
        .iter()
        .chain(g1.triggered.iter())
        .map(|i| i.text.as_str())
        .collect();
    assert!(text1.contains("爱丽丝专属"), "{text1}");
    assert!(text1.contains("非科幻专属"), "{text1}");
    assert!(
        !text1.contains("续写触发"),
        "normal 不应触发 continue 条目: {text1}"
    );
    assert!(text1.contains("双组胜出"), "{text1}");
    assert!(
        !text1.contains("组A不应出现"),
        "逗号拆分后 groupA 应被阻断: {text1}"
    );
    assert!(
        !text1.contains("组B不应出现"),
        "逗号拆分后 groupB 应被阻断: {text1}"
    );
    assert!(text1.contains("必定常驻"), "{text1}");

    // 2) Bob (tags=["sci-fi"]) + continue: 爱丽丝专属✗, 非科幻专属✗, 仅续写✓
    let mut rctx2 = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let g2 = collect_world_text_grouped_with_opts(
        &entries,
        &history,
        &mut rctx2,
        WorldScanOptions {
            generation_type: Some("continue"),
            character_filter_ctx: WorldCharacterFilterCtx {
                character_id: "char-2",
                character_name: "Bob",
                character_avatar: "",
                character_tags: vec!["sci-fi".into()],
            },
            ..Default::default()
        },
    );
    let text2: String = g2
        .constant
        .iter()
        .chain(g2.triggered.iter())
        .map(|i| i.text.as_str())
        .collect();
    assert!(
        !text2.contains("爱丽丝专属"),
        "Bob 不在 names 白名单: {text2}"
    );
    assert!(
        !text2.contains("非科幻专属"),
        "sci-fi 标签应被排除: {text2}"
    );
    assert!(text2.contains("续写触发"), "continue 应触发: {text2}");
}

#[test]
fn phase5_merge_dynamic_injections_and_should_scan_work() {
    use crate::agents::engine::worldbook_filters::merge_dynamic_injections;
    use crate::models::types::InjectPromptItem;
    use crate::parsing::assistant::InjectedPrompt;

    let ejs = vec![
        InjectedPrompt {
            key: "k_before".into(),
            prompt: "EJS头部".into(),
            order: 10,
            position: 2,
            sticky: false,
            uid: String::new(),
            depth: None,
            role: None,
        },
        InjectedPrompt {
            key: "k_depth".into(),
            prompt: "EJS深度".into(),
            order: 20,
            position: 1,
            sticky: false,
            uid: String::new(),
            depth: Some(3),
            role: Some("user".into()),
        },
        InjectedPrompt {
            key: "k_none".into(),
            prompt: "EJS忽略".into(),
            order: 1,
            position: -1,
            sticky: false,
            uid: String::new(),
            depth: None,
            role: None,
        },
    ];
    let req_items = vec![
        InjectPromptItem {
            id: Some("r1".into()),
            content: "请求前注".into(),
            role: Some(json!("system")),
            position: Some(json!("before_chat")),
            depth: None,
            order: Some(5),
            should_scan: Some(true),
        },
        InjectPromptItem {
            id: Some("r2".into()),
            content: "请求深注".into(),
            role: Some(json!("assistant")),
            position: Some(json!("in_chat")),
            depth: Some(2),
            order: Some(15),
            should_scan: Some(false),
        },
        InjectPromptItem {
            id: Some("r3".into()),
            content: "请求后注".into(),
            role: Some(json!("system")),
            position: Some(json!("after_chat")),
            depth: None,
            order: Some(30),
            should_scan: None,
        },
        InjectPromptItem {
            id: Some("r_skip".into()),
            content: "不应注入".into(),
            role: None,
            position: Some(json!("none")),
            depth: None,
            order: None,
            should_scan: None,
        },
    ];

    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut at_depth = Vec::new();
    let mut buckets = StWorldBuckets::default();
    merge_dynamic_injections(
        ejs,
        &req_items,
        false,
        &mut before,
        &mut after,
        &mut at_depth,
        &mut buckets,
    );
    assert_eq!(before, vec!["EJS头部", "请求前注"]);
    assert_eq!(after, vec!["请求后注"]);
    assert_eq!(at_depth.len(), 2);
    assert_eq!(at_depth[0].role, "user");
    assert_eq!(at_depth[0].at_depth, Some(3));
    assert_eq!(at_depth[1].role, "assistant");
    assert_eq!(at_depth[1].at_depth, Some(2));
    assert_eq!(buckets.at_depth.len(), 2);
    assert_eq!(buckets.at_depth[0].depth, 3);
    assert_eq!(buckets.at_depth[1].depth, 2);

    // 验证 should_scan 文本能激活世界书关键词条目
    let e_scan = entry("动态扫描命中", vec!["神秘暗号"], "暗号设定", false, true);
    let history = vec![message("user", "普通消息")];
    let mut vars = AssistantVars::new();
    let mut rctx = crate::parsing::assistant::RenderCtx::new(&mut vars);
    let grouped = collect_world_text_grouped_with_opts(
        &[e_scan],
        &history,
        &mut rctx,
        WorldScanOptions {
            extra_scan: WorldExtraScanFields {
                injected_scan_texts: vec!["此注入含神秘暗号".into()],
                ..Default::default()
            },
            ..Default::default()
        },
    );
    assert!(
        grouped
            .triggered
            .iter()
            .any(|i| i.text.contains("暗号设定")),
        "should_scan=true 的动态注入应触发世界书"
    );
}
