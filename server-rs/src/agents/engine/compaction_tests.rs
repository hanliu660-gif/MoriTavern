use super::*;
use serde_json::json;

fn msg(id: i64, role: &str, content: &str) -> MessageRecord {
    MessageRecord {
        id,
        session_id: "s".into(),
        role: role.into(),
        content: content.into(),
        extra: json!({}),
        created_at: String::new(),
    }
}

#[test]
fn project_history_without_compaction_returns_full() {
    let history = vec![
        msg(1, "user", "你好"),
        msg(2, "assistant", "你好呀"),
        msg(3, "system", "系统消息"),
    ];
    let projected = project_history(&history, None);
    assert!(projected.summary.is_none());
    assert_eq!(projected.tuples.len(), 3);
    assert_eq!(projected.tuples[0], ("user".into(), "你好".into()));
}

#[test]
fn project_history_with_compaction_keeps_only_recent() {
    let history = vec![
        msg(1, "user", "a"),
        msg(2, "assistant", "b"),
        msg(3, "user", "c"),
        msg(4, "assistant", "d"),
        msg(5, "user", "e"),
    ];
    // 摘要覆盖到 id=2(前 2 条压缩),保留 id>2 的 3 条
    let projected = project_history(&history, Some((2, "摘要".into())));
    assert_eq!(projected.summary.as_deref(), Some("摘要"));
    assert_eq!(projected.tuples.len(), 3);
    assert_eq!(projected.tuples[0], ("user".into(), "c".into()));
    assert!(projected.tuples.iter().all(|(_, c)| c != "a" && c != "b"));
}

/// 视觉能力包 D2:图像列与 tuples 逐条对齐;压缩过滤(只保留 id > upto)同源作用,
/// 不会出现「文字截了、图还挂着」的错位。
#[test]
fn project_history_carries_aligned_image_refs() {
    let mut with_img = msg(1, "user", "带图");
    with_img.extra = json!({"image_refs": [{"id": "a.png","name": "a","mime": "image/png"}]});
    let mut tail_img = msg(3, "user", "尾部带图");
    tail_img.extra = json!({"image_refs": [{"id": "b.png","name": "b","mime": "image/png"}]});
    let history = vec![with_img, msg(2, "assistant", "回应"), tail_img];

    let projected = project_history(&history, None);
    assert_eq!(projected.images.len(), 3, "与 tuples 等长");
    assert_eq!(projected.images[0][0].id, "a.png");
    assert!(projected.images[1].is_empty());

    // 压缩到 id=1:文字只留 2 条,图像列同步只剩尾部两条(且第一条为空)
    let projected = project_history(&history, Some((1, "摘要".into())));
    assert_eq!(projected.tuples.len(), 2);
    assert_eq!(projected.images.len(), 2);
    assert!(projected.images[0].is_empty());
    assert_eq!(projected.images[1][0].id, "b.png");
}

#[test]
fn compaction_split_keeps_recent_windows() {
    let history: Vec<MessageRecord> = (1..=6).map(|i| msg(i, "user", "x")).collect();
    // 6 条,保留 4 条(默认) → 待压缩 2 条
    assert_eq!(
        compaction_split(&history, DEFAULT_KEEP_RECENT_MESSAGES),
        Some(2)
    );

    let short: Vec<MessageRecord> = (1..=3).map(|i| msg(i, "user", "x")).collect();
    assert_eq!(compaction_split(&short, DEFAULT_KEEP_RECENT_MESSAGES), None);
}

#[test]
fn upto_message_id_is_last_of_compacted_segment() {
    let history: Vec<MessageRecord> = (1..=6).map(|i| msg(i, "user", "x")).collect();
    // 压缩前 2 条 → 截止 id = 2
    assert_eq!(upto_message_id(&history, 2), Some(2));
    assert_eq!(upto_message_id(&history, 0), None);
    assert_eq!(upto_message_id(&history, 7), None);
}

#[test]
fn should_auto_compact_respects_threshold() {
    // 8100/10000 = 0.81 > 0.8 触发;7900 < 0.8 不触发
    // (避开恰好等于阈值的边界,f32 精度下 0.8 略大于 0.8)
    assert!(should_auto_compact(8100, 10_000, 0.8));
    assert!(!should_auto_compact(7900, 10_000, 0.8));
    // 越界阈值保守不触发
    assert!(!should_auto_compact(9000, 10_000, 1.0));
    assert!(!should_auto_compact(9000, 0, 0.8));
}

#[test]
fn compaction_user_text_maps_roles() {
    let history = vec![msg(1, "user", "你好"), msg(2, "assistant", "你好呀")];
    let text = compaction_user_text(&history);
    assert!(text.contains("用户: 你好"));
    assert!(text.contains("角色: 你好呀"));
}

// ===== 增量摘要(缓存感知管线·改造 B) =====
// 旧摘要文本冻结不再重算:再次压缩只摘要「上次截止点之后的新段」,
// 新摘要 = 旧摘要(原字节不动)+ 增量摘要拼接注入,使前缀缓存只 miss 尾部。

/// 二次压缩:新段只取 (upto_old, upto_new] 区间,已摘要过的消息不重复进入
#[test]
fn incremental_segment_only_covers_new_range() {
    let history: Vec<MessageRecord> = (1..=6)
        .map(|i| msg(i, "user", &format!("消息{i}")))
        .collect();
    // 首次:upto_old=0 → 前 2 条(id 1、2)
    let first = incremental_segment(&history, 0, 2);
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].content, "消息1");
    // 二次:upto_old=2 → 只取 id 3、4
    let second = incremental_segment(&history, 2, 4);
    assert_eq!(second.len(), 2);
    assert_eq!(second[0].content, "消息3");
    assert_eq!(second[1].content, "消息4");
    // 无新内容(upto_old >= upto_new)→ 空段,调用方应跳过压缩
    assert!(incremental_segment(&history, 4, 4).is_empty());
    assert!(incremental_segment(&history, 5, 3).is_empty());
}

/// 增量拼接:旧摘要字节原样保留(是完整前缀),增量只追加在尾部
#[test]
fn merge_incremental_summary_preserves_old_bytes() {
    let old = "第一段剧情摘要:两人初遇于图书馆。";
    let inc = "第二段增量:他们约定周末再见。";
    let merged = merge_incremental_summary(old, inc);
    assert!(
        merged.starts_with(old),
        "旧摘要必须是新摘要的字节级前缀: {merged}"
    );
    assert!(merged.ends_with(inc), "增量只追加在尾部: {merged}");
    assert!(merged.contains("\n\n"), "两段之间应有分隔");
    // 空旧摘要 → 仅增量(首次压缩)
    assert_eq!(merge_incremental_summary("", inc), inc);
    // 空增量 → 旧摘要原样
    assert_eq!(merge_incremental_summary(old, ""), old);
}

/// 二次压缩后旧行保留可回溯:get_compaction 取 upto 最大行,旧行 summary 不变
#[test]
fn second_compaction_keeps_old_row_and_appends() {
    use crate::models::db::Db;
    use crate::services::session_service::SessionService;
    use crate::utils::test_support::TempDataDir;
    use std::sync::Arc;
    let dir = TempDataDir::new("compaction");
    let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
    let svc = SessionService::new(db);
    {
        let conn = rusqlite::Connection::open(dir.join("kedai.db")).unwrap();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, data_raw, created_at)
             VALUES ('c1', 'c', 'c', '', '', '{}', '')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at)
             VALUES ('s1', 'c1', 't', '', '')",
            [],
        )
        .unwrap();
    }
    let first = "第一次摘要文本。";
    svc.save_compaction("s1", 2, first, "mock").unwrap();
    // 二次压缩:新行 = 旧摘要字节 + 增量
    let increment = "第二次增量摘要。";
    let merged = merge_incremental_summary(first, increment);
    svc.save_compaction("s1", 4, &merged, "mock").unwrap();

    let (upto, latest) = svc.get_compaction("s1").expect("应能读到最新摘要");
    assert_eq!(upto, 4);
    assert!(
        latest.starts_with(first),
        "最新摘要应以旧摘要为前缀: {latest}"
    );
    assert!(latest.ends_with(increment));
    // 旧行仍在且字节未变(可回溯)
    let conn = rusqlite::Connection::open(dir.join("kedai.db")).unwrap();
    let old_row: String = conn
        .query_row(
            "SELECT summary FROM session_compactions WHERE session_id='s1' AND upto_message_id=2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(old_row, first, "旧摘要行必须原样保留");
    drop(conn);
}

// ===== snip 零成本裁剪档(缓存感知管线) =====
// 在触发 LLM 摘要之前(水位 0.6,先于 compact 0.8)零成本裁掉陈旧的
// 超长消息:尾部 2 条原文保留,含错误特征的保留,其余超长替换为占位符。
// 只影响模型可见投影,不修改数据库原文(与可逆投影设计一致)。

/// keep_recent 参数化:压缩分界按设置保留尾部 N 条原文
#[test]
fn compaction_split_uses_configured_keep_recent() {
    let history: Vec<MessageRecord> = (1..=6).map(|i| msg(i, "user", "x")).collect();
    // 默认 4(设置缺省值):待压缩 2 条
    assert_eq!(
        compaction_split(&history, DEFAULT_KEEP_RECENT_MESSAGES),
        Some(2)
    );
    // 自定义 2:待压缩 4 条
    assert_eq!(compaction_split(&history, 2), Some(4));
    // 保留数 >= 历史条数 → 无需压缩
    assert_eq!(compaction_split(&history, 6), None);
}

/// snip 裁剪:尾部 2 条原文保留,前面的超长消息替换为占位符
#[test]
fn snip_replaces_stale_long_messages_but_keeps_tail() {
    let long = "长".repeat(100); // UTF-8 下 300 字节 > 100 字节阈值
    let tuples = vec![
        ("user".to_string(), long.clone()),
        ("assistant".to_string(), "短回复".to_string()),
        ("user".to_string(), long.clone()),
        ("assistant".to_string(), "尾部保留一".to_string()),
        ("user".to_string(), "尾部保留二".to_string()),
    ];
    let snipped = snip_tuples(&tuples, 100);
    assert_eq!(snipped.len(), 5, "条数不变(占位符替换而非删除)");
    // 前面的超长消息 → 占位符(标注原字符数)
    assert!(
        snipped[0].1.starts_with("[该消息已裁剪:"),
        "超长陈旧消息应替换为占位符: {}",
        snipped[0].1
    );
    assert!(
        snipped[0].1.contains("100"),
        "占位符应含原字符数: {}",
        snipped[0].1
    );
    assert_eq!(snipped[1].1, "短回复", "未超阈值的消息不裁");
    assert_eq!(snipped[2].1, snipped[0].1, "另一个超长陈旧消息同样替换");
    // 尾部 2 条原文保留
    assert_eq!(snipped[3].1, "尾部保留一");
    assert_eq!(snipped[4].1, "尾部保留二");
    // 纯投影:输入不被修改(原文可恢复)
    assert_eq!(tuples[0].1, long, "snip 不得修改输入(数据库原文不动)");
}

/// snip 裁剪:含错误特征(error/exception/failed/panic,大小写不敏感)的超长消息不裁
#[test]
fn snip_preserves_error_featured_messages() {
    let long_err = format!("{}然后工具报错 error: something failed", "长".repeat(100));
    let long_panic = format!("{}Traceback panic!", "长".repeat(100));
    let tuples = vec![
        ("user".to_string(), long_err),
        ("user".to_string(), long_panic),
        ("user".to_string(), "尾部".to_string()),
        ("user".to_string(), "尾部二".to_string()),
    ];
    let snipped = snip_tuples(&tuples, 100);
    assert_eq!(
        snipped[0].1, tuples[0].1,
        "含 error/failed 的超长消息必须原文保留"
    );
    assert_eq!(snipped[1].1, tuples[1].1, "含 panic 的超长消息必须原文保留");
}

/// 尾部不足 2 条时全部保留
#[test]
fn snip_keeps_all_when_history_short() {
    let long = "长".repeat(100);
    let tuples = vec![
        ("user".to_string(), long.clone()),
        ("user".to_string(), long),
    ];
    let snipped = snip_tuples(&tuples, 100);
    assert_eq!(snipped, tuples, "不超过尾部 2 条时全部原文保留");
}

/// snip 水位:0.6 触发(先于 compact 0.8),max_context 为 0 不触发
#[test]
fn should_snip_respects_threshold() {
    assert!(should_snip(6100, 10_000), "0.61 >= 0.6 应触发 snip");
    assert!(!should_snip(5900, 10_000), "0.59 < 0.6 不触发");
    assert!(!should_snip(9000, 0), "未配置上限不触发");
}

/// 批次 3(HARNESS3-3)的摘要指令:**角色扮演四条一条不少 + 编码工作状态三条到位 +
/// 必须是条件式**。
///
/// 三条各管一件事:
/// - 角色扮演条目不被挤掉(本批是增量,不是替换);
/// - 「改过哪些文件 / 跑过什么命令 / 还有什么没做完」跨压缩不丢
///   (否则长任务会重复读、重复改);
/// - 「没有这类内容时不要凭空添加」是硬约束——否则模型会给纯创作会话编出一条
///   「待办事项:改 src/x.rs」,那是伪造状态,违反本仓「不伪造」的一贯口径。
#[test]
fn compaction_prompt_covers_roleplay_and_coding_state_conditionally() {
    let p = compaction_system_prompt();
    for needle in [
        "人物关系与立场",
        "关键事件与因果",
        "未完成的伏笔",
        "角色间的约定",
    ] {
        assert!(p.contains(needle), "角色扮演条目被挤掉:{needle}");
    }
    for needle in ["改过哪些文件", "执行过哪些命令", "尚未完成的待办"] {
        assert!(p.contains(needle), "缺编码工作状态条目:{needle}");
    }
    assert!(
        p.contains("若这段历史还涉及") && p.contains("不要凭空添加"),
        "必须是条件式措辞,否则纯角色扮演会话会被伪造出待办:{p}"
    );
}

#[test]
fn compaction_repeated_increment_and_filtered_only_messages() {
    assert_eq!(
        merge_incremental_summary("第一段\n\n相同", "相同"),
        "第一段\n\n相同"
    );
    let msgs = [msg(1, "user", "<details>不应回传</details>")];
    assert!(!compaction_user_text_named(&msgs, "甲", "乙", true).contains("不应回传"));
    assert!(compaction_user_text_named(&msgs, "甲", "乙", false).contains("不应回传"));
}

#[test]
fn story_progress_blocks_duplicate_until_drop() {
    let tasks = super::progress::Tasks::default();
    {
        let job = tasks.begin("s").unwrap();
        assert!(tasks.begin("s").is_err());
        job.set("summarizing", 1, 3);
        assert_eq!(tasks.get("s")["done"], 1);
        assert_eq!(tasks.get("other")["phase"], "idle");
    }
    assert_eq!(tasks.get("s")["phase"], "idle");
    assert!(tasks.begin("s").is_ok());
}

#[test]
fn story_summary_skips_hidden_and_private_content_even_with_tag_cleanup_off() {
    let visible = msg(1, "assistant", "公开消息");
    for extra in [
        json!({"hidden": true}),
        json!({"is_hidden": true}),
        json!({"private": true}),
        json!({"is_private": true}),
        json!({"visibility": "hidden"}),
        json!({"whisper_to": "other"}),
    ] {
        let mut hidden = msg(2, "user", "不应进入摘要的部分");
        hidden.extra = extra;
        for strip in [true, false] {
            let text =
                compaction_user_text_named(&[visible.clone(), hidden.clone()], "甲", "乙", strip);
            assert_eq!(text, "乙: 公开消息");
        }
    }
}
