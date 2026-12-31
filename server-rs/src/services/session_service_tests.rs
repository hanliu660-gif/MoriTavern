#![cfg(test)]
use super::*;
use crate::models::db::Db;
use crate::utils::test_support::TempDataDir;

#[path = "session_service/mvu_archive_tests.rs"]
mod archived_mvu;

/// 返回 (守卫, 服务):解构绑定按**逆序**析构,守卫在前才活到最后(见 test_support 模块头)
fn service() -> (TempDataDir, SessionService) {
    let dir = TempDataDir::new("session");
    let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
    let svc = SessionService::new(db);
    // llm_requests/session_compactions 均外键引用 sessions,测试需先建 character + session
    {
        let conn = svc.db.write();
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
    (dir, svc)
}

#[test]
fn session_list_counts_include_empty_and_keep_order() {
    let (_dir, svc) = service();
    let c = svc.db.write();
    c.execute_batch(
        "INSERT INTO sessions(id, character_id, title, created_at, updated_at) VALUES ('s2','c1','空场','','z');
         INSERT INTO messages(session_id, role, content, created_at) VALUES ('s1','user','甲',''),('s1','assistant','乙','');",
    ).unwrap();
    drop(c);
    let expected = svc.list_all();
    let actual = svc.list_all_with_counts();
    assert_eq!(actual.len(), 2);
    for (item, previous) in actual.iter().zip(expected) {
        let mut old = serde_json::to_value(&previous).unwrap();
        old["message_count"] = serde_json::json!(svc.message_count(&previous.id));
        assert_eq!(serde_json::to_value(item).unwrap(), old);
    }
    assert_eq!((actual[0].message_count, actual[1].message_count), (0, 2));
}

#[test]
fn save_llm_request_persists_payload() {
    let (_dir, svc) = service();
    svc.save_llm_request("s1", "run1", 0, r#"{"role":"system"}"#, "m")
        .unwrap();

    let db = svc.db.clone();
    let conn = db.write();
    let (payload, model): (String, String) = conn
        .query_row(
            "SELECT payload, model FROM llm_requests WHERE session_id='s1' AND seq=0",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(payload, r#"{"role":"system"}"#);
    assert_eq!(model, "m");
    drop(conn);
}

#[test]
fn prune_llm_requests_keeps_only_recent() {
    let (_dir, svc) = service();
    // 插入 seq 0..4 共 5 条
    for seq in 0..5 {
        svc.save_llm_request("s1", "run1", seq, "x", "m").unwrap();
    }
    svc.prune_llm_requests("s1", 2).unwrap();

    let db = svc.db.clone();
    let conn = db.write();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM llm_requests WHERE session_id='s1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2, "应仅保留最近 2 条");
    // 保留的应是 seq 最大的两条(3、4)
    let max_seq: i64 = conn
        .query_row(
            "SELECT MAX(seq) FROM llm_requests WHERE session_id='s1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let min_seq: i64 = conn
        .query_row(
            "SELECT MIN(seq) FROM llm_requests WHERE session_id='s1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(max_seq, 4);
    assert_eq!(min_seq, 3);
    drop(conn);
}

/// 缓存 usage 落库:已有请求快照行(seq 匹配)时 UPDATE 缓存列,payload 不被覆盖
#[test]
fn save_llm_cache_usage_updates_existing_row() {
    let (_dir, svc) = service();
    svc.save_llm_request("s1", "run1", 0, r#"{"role":"system"}"#, "m")
        .unwrap();
    svc.save_llm_cache_usage("s1", "run1", 0, "m", 1000, 200, 700, 300)
        .unwrap();

    let db = svc.db.clone();
    let conn = db.write();
    let (hit, miss, prompt, completion, payload): (i64, i64, i64, i64, String) = conn
        .query_row(
            "SELECT prompt_cache_hit_tokens, prompt_cache_miss_tokens, prompt_tokens, completion_tokens, payload
             FROM llm_requests WHERE session_id='s1' AND run_id='run1' AND seq=0",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .unwrap();
    assert_eq!((hit, miss, prompt, completion), (700, 300, 1000, 200));
    assert_eq!(
        payload, r#"{"role":"system"}"#,
        "缓存列更新不应覆盖 payload"
    );
    drop(conn);
}

/// 缓存 usage 落库:快照开关关闭(无既有行)时插入轻量行(payload 为空串),
/// 保证缓存观测数据不依赖 llm_request_log 调试开关
#[test]
fn save_llm_cache_usage_inserts_light_row_when_missing() {
    let (_dir, svc) = service();
    svc.save_llm_cache_usage("s1", "run2", 3, "m", 500, 80, 0, 500)
        .unwrap();

    let db = svc.db.clone();
    let conn = db.write();
    let (hit, miss, payload): (i64, i64, String) = conn
        .query_row(
            "SELECT prompt_cache_hit_tokens, prompt_cache_miss_tokens, payload
             FROM llm_requests WHERE session_id='s1' AND run_id='run2' AND seq=3",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((hit, miss), (0, 500));
    assert_eq!(payload, "", "无快照开关时应插入轻量行(payload 空)");
    drop(conn);
}

/// 再建一个会话(FK 指向同一 character),供「跨会话不受影响」断言
fn add_second_session(svc: &SessionService) {
    let conn = svc.db.write();
    conn.execute(
        "INSERT INTO sessions (id, character_id, title, created_at, updated_at)
         VALUES ('s2', 'c1', 't2', '', '')",
        [],
    )
    .unwrap();
}

/// 3.1 单条删除:仅该消息的 message 作用域变量被清,同会话其它消息与其它作用域保留
#[test]
fn delete_message_cleans_its_message_scope_variables() {
    let (_dir, svc) = service();
    let m1 = svc
        .add_message("s1", "assistant", "一", serde_json::json!({}))
        .unwrap();
    let m2 = svc
        .add_message("s1", "user", "二", serde_json::json!({}))
        .unwrap();
    svc.save_scope_variables(
        "message",
        &m1.id.to_string(),
        &serde_json::json!({ "好感度": 1 }),
    );
    svc.save_scope_variables(
        "message",
        &m2.id.to_string(),
        &serde_json::json!({ "好感度": 2 }),
    );
    // 同名数据的 chat 作用域:不得被顺手清掉(只清 message)
    svc.save_scope_variables("chat", "s1", &serde_json::json!({ "好感度": 3 }));

    assert!(svc.delete_message("s1", m1.id), "删除应命中一行");
    assert!(
        svc.load_scope_variables("message", &m1.id.to_string())
            .is_none(),
        "被删消息的 message 变量应清理(否则成孤儿)"
    );
    assert_eq!(
        svc.load_scope_variables("message", &m2.id.to_string()),
        Some(serde_json::json!({ "好感度": 2 })),
        "同会话其它消息的变量保留"
    );
    assert_eq!(
        svc.load_scope_variables("chat", "s1"),
        Some(serde_json::json!({ "好感度": 3 })),
        "chat 作用域不受影响"
    );
}

/// 3.1 截断:anchor 之后的消息变量被清,anchor 自身保留
#[test]
fn truncate_messages_after_cleans_later_message_scope_variables() {
    let (_dir, svc) = service();
    let m1 = svc
        .add_message("s1", "assistant", "一", serde_json::json!({}))
        .unwrap();
    let m2 = svc
        .add_message("s1", "user", "二", serde_json::json!({}))
        .unwrap();
    let m3 = svc
        .add_message("s1", "assistant", "三", serde_json::json!({}))
        .unwrap();
    for id in [m1.id, m2.id, m3.id] {
        svc.save_scope_variables(
            "message",
            &id.to_string(),
            &serde_json::json!({ "轮次": id }),
        );
    }

    assert_eq!(
        svc.truncate_messages_after("s1", m1.id),
        2,
        "应删 anchor 之后两条"
    );
    assert!(
        svc.load_scope_variables("message", &m1.id.to_string())
            .is_some(),
        "anchor 自身的变量保留"
    );
    assert!(
        svc.load_scope_variables("message", &m2.id.to_string())
            .is_none(),
        "anchor 之后的消息变量应清理"
    );
    assert!(
        svc.load_scope_variables("message", &m3.id.to_string())
            .is_none(),
        "anchor 之后的消息变量应清理(最末条)"
    );
}

/// 3.1 清空:该会话 message 变量清空,其它会话的 message 变量保留
#[test]
fn clear_messages_cleans_only_that_session_scope_variables() {
    let (_dir, svc) = service();
    add_second_session(&svc);
    let m1 = svc
        .add_message("s1", "assistant", "甲", serde_json::json!({}))
        .unwrap();
    let m2 = svc
        .add_message("s2", "assistant", "乙", serde_json::json!({}))
        .unwrap();
    svc.save_scope_variables(
        "message",
        &m1.id.to_string(),
        &serde_json::json!({ "v": 1 }),
    );
    svc.save_scope_variables(
        "message",
        &m2.id.to_string(),
        &serde_json::json!({ "v": 2 }),
    );

    svc.clear_messages("s1").unwrap();
    assert!(
        svc.load_scope_variables("message", &m1.id.to_string())
            .is_none(),
        "被清空会话的 message 变量应清理"
    );
    assert_eq!(
        svc.load_scope_variables("message", &m2.id.to_string()),
        Some(serde_json::json!({ "v": 2 })),
        "其它会话的 message 变量不受影响"
    );
}

#[test]
fn delete_message_and_import_chat_invalidate_stale_compactions() {
    let (_dir, svc) = service();
    let m1 = svc
        .add_message("s1", "assistant", "第一条", serde_json::json!({}))
        .unwrap();
    let m2 = svc
        .add_message("s1", "user", "第二条", serde_json::json!({}))
        .unwrap();
    let m3 = svc
        .add_message("s1", "assistant", "第三条", serde_json::json!({}))
        .unwrap();

    svc.save_compaction("s1", m2.id, "涵盖到 m2 的旧摘要", "m")
        .unwrap();
    // 删除 m3（位于摘要截止点之后）：摘要仍有效，应保留
    assert!(svc.delete_message("s1", m3.id));
    assert_eq!(
        svc.get_compaction("s1"),
        Some((m2.id, "涵盖到 m2 的旧摘要".to_string()))
    );

    // 删除 m1（位于摘要截止点之前）：涵盖它的旧摘要已失效，必须同步清理
    assert!(svc.delete_message("s1", m1.id));
    assert!(
        svc.get_compaction("s1").is_none(),
        "删除被摘要涵盖的消息后不应残留幽灵摘要"
    );

    // try_delete_message 同样应联动清理
    svc.save_compaction("s1", m2.id, "再次摘要", "m").unwrap();
    assert!(svc.try_delete_message("s1", m2.id).unwrap());
    assert!(svc.get_compaction("s1").is_none());

    // import_chat 整批替换历史时必须清空旧摘要
    let m4 = svc
        .add_message("s1", "user", "旧消息", serde_json::json!({}))
        .unwrap();
    svc.save_compaction("s1", m4.id, "导入前摘要", "m").unwrap();
    svc.import_chat(
        "s1",
        vec![StMessage {
            id: None,
            role: "assistant".into(),
            content: "新导入的开场白".into(),
            extra: None,
        }],
    )
    .unwrap();
    assert!(
        svc.get_compaction("s1").is_none(),
        "导入新聊天记录后不得残留旧压缩摘要"
    );
}

#[test]
fn delete_assistant_message_recalculates_session_assistant_vars() {
    let (_dir, svc) = service();
    let a1 = svc
        .add_message(
            "s1",
            "assistant",
            "楼层1",
            serde_json::json!({ "mvu": { "stat_data": { "hp": 100, "gold": 10 } } }),
        )
        .unwrap();
    let u1 = svc
        .add_message("s1", "user", "战斗", serde_json::json!({}))
        .unwrap();
    let a2 = svc
        .add_message(
            "s1",
            "assistant",
            "楼层2",
            serde_json::json!({ "mvu": { "stat_data": { "hp": 65, "gold": 50 } } }),
        )
        .unwrap();
    svc.save_assistant_vars(
        "s1",
        &crate::parsing::assistant::AssistantVars::from_value(serde_json::json!({
            "hp": 65,
            "gold": 50
        })),
    )
    .unwrap();

    // 删除 user 消息不应改动 assistant vars
    assert!(svc.delete_message("s1", u1.id));
    assert_eq!(
        svc.load_assistant_vars("s1").tree(),
        &serde_json::json!({ "hp": 65, "gold": 50 })
    );

    // 删除最新 assistant 消息 a2 → 自动回滚到 a1 的 stat_data
    assert!(svc.delete_message("s1", a2.id));
    assert_eq!(
        svc.load_assistant_vars("s1").tree(),
        &serde_json::json!({ "hp": 100, "gold": 10 })
    );

    // 再删除最后的 assistant 消息 a1 → 清空为 {}
    assert!(svc.delete_message("s1", a1.id));
    assert_eq!(svc.load_assistant_vars("s1").tree(), &serde_json::json!({}));
}

#[test]
fn compaction_edit_invalidates_only_changed_prefix_across_update_paths() {
    for path in 0..3 {
        let (_dir, svc) = service();
        let ids: Vec<_> = (0..5)
            .map(|_| {
                svc.add_message("s1", "assistant", "原文", serde_json::json!({}))
                    .unwrap()
                    .id
            })
            .collect();
        svc.save_compaction("s1", ids[0], "前序", "m").unwrap();
        svc.save_compaction("s1", ids[2], "校订", "m (已编辑)")
            .unwrap();
        svc.save_compaction("s1", ids[3], "过期", "m").unwrap();
        svc.update_message_full("s1", ids[1], "原文", serde_json::json!({"swipe_id":1}))
            .unwrap();
        svc.update_message("s1", ids[4], "尾部").unwrap();
        assert_eq!(svc.list_compactions("s1").len(), 3);
        match path {
            0 => svc.update_message("s1", ids[1], "新正文"),
            1 => svc.update_message_content("s1", ids[1], "新正文"),
            _ => svc.update_message_full("s1", ids[1], "新正文", serde_json::json!({})),
        }
        .unwrap();
        assert_eq!(svc.get_compaction("s1"), Some((ids[0], "前序".into())));
        assert_eq!(svc.list_compactions("s1").len(), 1);
        assert!(svc.rollback_latest_compaction("s1").unwrap());
        assert!(svc.get_compaction("s1").is_none());
    }
}

#[test]
fn compaction_same_cutoff_rollback_preserves_edited_and_archived_versions() {
    let (_dir, svc) = service();
    let id = svc
        .add_message("s1", "user", "原文", serde_json::json!({}))
        .unwrap()
        .id;
    svc.save_compaction("s1", id, "原摘要", "m").unwrap();
    svc.save_compaction("s1", id, "校订", "m (已编辑)").unwrap();
    svc.save_compaction("s1", id, "归档", "m (归档)").unwrap();
    for expected in ["校订", "原摘要"] {
        assert!(svc.rollback_latest_compaction("s1").unwrap());
        assert_eq!(svc.get_compaction("s1"), Some((id, expected.into())));
    }
    svc.delete_compaction("s1").unwrap();
    assert!(!svc.rollback_latest_compaction("s1").unwrap());
}

#[test]
fn compaction_commit_rechecks_visibility_without_rejecting_display_metadata() {
    let (_dir, svc) = service();
    let msg = svc
        .add_message("s1", "assistant", "旧约", serde_json::json!({}))
        .unwrap();
    let source = svc.compaction_source("s1", None).unwrap();
    svc.merge_message_extra("s1", msg.id, serde_json::json!({"hidden":true}))
        .unwrap();
    assert!(svc
        .commit_compaction("s1", None, &source.history, "过期", "m")
        .is_err());
    assert!(svc
        .compaction_source("s1", None)
        .unwrap()
        .previous
        .is_none());
    svc.merge_message_extra(
        "s1",
        msg.id,
        serde_json::json!({"hidden":false, "color":"blue"}),
    )
    .unwrap();
    assert!(svc
        .commit_compaction("s1", None, &source.history, "公开", "m")
        .is_ok());
}

#[test]
fn compaction_commit_rechecks_source_and_keeps_manual_backup_out_of_projection() {
    let (_dir, svc) = service();
    let mid = svc
        .add_message("s1", "assistant", "北桥", serde_json::json!({}))
        .unwrap()
        .id;
    let source = svc.compaction_source("s1", None).unwrap();
    svc.update_message("s1", mid, "南站").unwrap();
    assert!(svc
        .commit_compaction("s1", None, &source.history, "过期", "m")
        .is_err());
    svc.save_compaction("s1", mid, "新版", "m").unwrap();
    let prior = svc.get_compaction_detail("s1").unwrap();
    svc.commit_compaction("s1", Some(&prior), &[], "人工修订", "m (已编辑)")
        .unwrap();
    assert!(svc
        .commit_compaction("s1", Some(&prior), &[], "旧归档", "m")
        .is_err());
    svc.save_compaction("s1", mid, "归档后", "m (归档)")
        .unwrap();
    assert_eq!(svc.list_compactions("s1").len(), 3);
    svc.update_message_content("s1", mid, "东港").unwrap();
    assert!(svc.list_compactions("s1").is_empty());
    assert_eq!(svc.compaction_edit_backups("s1")[0].summary, "人工修订");
    assert!(!svc.rollback_latest_compaction("s1").unwrap());
    svc.delete_compaction("s1").unwrap();
    assert!(svc.compaction_edit_backups("s1").is_empty());
}

#[test]
fn story_index_does_not_publish_partial_or_stale_snapshots() {
    let (_dir, svc) = service();
    let first = svc
        .add_message(
            "s1",
            "assistant",
            "c：「铜铃暗号是青杏七号。」",
            serde_json::json!({}),
        )
        .unwrap();
    svc.save_compaction("s1", first.id, "原摘要", "m").unwrap();
    let second = svc
        .add_message(
            "s1",
            "assistant",
            "c：「铜铃暗号改为红叶三号。」",
            serde_json::json!({}),
        )
        .unwrap();
    let source = svc.compaction_source("s1", None).unwrap();
    svc.db.write().execute_batch("CREATE TRIGGER fail_story BEFORE INSERT ON story_sources BEGIN SELECT RAISE(ABORT, 'test'); END;").unwrap();
    assert!(svc
        .commit_story(
            "s1",
            &source,
            second.id,
            Some(("新摘要", "m")),
            |_, _, _| {}
        )
        .is_err());
    assert_eq!(svc.get_compaction("s1"), Some((first.id, "原摘要".into())));
    svc.db
        .write()
        .execute_batch("DROP TRIGGER fail_story;")
        .unwrap();
    svc.update_message("s1", second.id, "内容已改").unwrap();
    assert!(svc
        .commit_story("s1", &source, second.id, Some(("过期", "m")), |_, _, _| {})
        .is_err());
    assert_eq!(svc.get_compaction("s1"), Some((first.id, "原摘要".into())));
}

#[test]
fn story_sources_are_current_scoped_and_reversible() {
    let (_dir, svc) = service();
    for i in 0..42 {
        let text = match i {
            1 => "c：「铜铃暗号是青杏七号。」",
            37 => "c：「铜铃暗号改为红叶三号。」",
            38 => "旁人：「铜铃暗号是四号。」",
            39 => "c：「铜铃暗号是五号。」",
            40 => "c：「铜铃暗号是六号。」",
            41 => "c：「铜铃暗号是八号。」（暗想）",
            _ => "普通旁白",
        };
        svc.add_message(
            "s1",
            if i == 39 { "user" } else { "assistant" },
            text,
            if i == 40 {
                serde_json::json!({"hidden":true})
            } else {
                serde_json::json!({})
            },
        )
        .unwrap();
    }
    let source = svc.compaction_source("s1", None).unwrap();
    let end = source.history.last().unwrap().id;
    let mut phases = Vec::new();
    let count = svc
        .commit_story("s1", &source, end, Some(("摘要", "m")), |p, d, t| {
            phases.push((p, d, t))
        })
        .unwrap();
    assert!(count >= 2);
    assert_eq!(phases.last(), Some(&("checking", count, count)));
    let query = |sid: &str, cid: &str, who: &str, upto: i64| {
        svc.story_excerpt(sid, cid, who, upto, &source.history, "还记得铜铃暗号吗")
    };
    let hit = query("s1", "c1", "c", end).unwrap();
    assert!(hit.contains("红叶三号") && !hit.contains("青杏"));
    assert!(hit.contains(&source.history[37].id.to_string()));
    assert!(query("s1", "c1", "旁人", end).is_none());
    assert!(query("s1", "c2", "c", end).is_none());
    assert!(query("s1", "c1", "c", end - 1).is_none());
    assert!(query("s2", "c1", "c", end).is_none());
    let mut wrong = source.history.clone();
    wrong[37].content = "c：「铜铃暗号已修改。」".into();
    assert!(svc
        .story_excerpt("s1", "c1", "c", end, &wrong, "铜铃暗号")
        .is_none());
    assert!(svc
        .story_excerpt("s1", "c1", "c", end, &source.history, "下一幕")
        .is_none());
    svc.update_message("s1", source.history[37].id, "新版本")
        .unwrap();
    assert!(query("s1", "c1", "c", end).is_none());
}

#[test]
fn story_excludes_reported_speech_and_private_thoughts_inside_quotes() {
    let (_dir, svc) = service();
    for line in [
        "c：「听说石桥口令是松鼠。」",
        "c：「他对我说晚钟序号是十一。」",
        "c：「她跟我说雾岛坐标在这里。」",
        "c：「据说溪谷暗号是云朵。」",
        "c：「船夫说白塔编号是四。」",
        "c：「转述一下，码头代号是小船。」",
        "c：「（心想）木屋钥匙在抽屉。」",
        "c：「内心独白：青石密语是燕子。」",
        "c：「我暗想，旧城接头点是池边。」",
        "c：「海风暗记是『海鸟』。」",
        "旁人：「纸伞颜色是白色。」",
        "旁白描述北城灯火。",
        "c：「我可以确认，春雨信号是三声。」",
    ] {
        svc.add_message("s1", "assistant", line, serde_json::json!({}))
            .unwrap();
    }
    let src = svc.compaction_source("s1", None).unwrap();
    let end = src.history.last().unwrap().id;
    svc.commit_story("s1", &src, end, Some(("摘要", "m")), |_, _, _| {})
        .unwrap();
    let lookup = |q: &str| svc.story_excerpt("s1", "c1", "c", end, &src.history, q);
    assert!(lookup("春雨信号").is_some());
    for query in [
        "晚钟序号",
        "雾岛坐标",
        "石桥口令",
        "溪谷暗号",
        "白塔编号",
        "码头代号",
        "木屋钥匙",
        "青石密语",
        "旧城接头点",
        "海风暗记",
        "纸伞颜色",
        "北城灯火",
    ] {
        assert!(lookup(query).is_none());
    }
}

#[test]
fn story_reindex_undo_preserves_the_previous_summary_and_history() {
    let (_dir, svc) = service();
    let msg = svc
        .add_message(
            "s1",
            "assistant",
            "c：「纸船编号是三。」",
            serde_json::json!({}),
        )
        .unwrap();
    svc.save_compaction("s1", msg.id, "旧版", "m").unwrap();
    svc.save_compaction("s1", msg.id, "校订", "m").unwrap();
    let src = svc.compaction_source("s1", None).unwrap();
    let current = || svc.compaction_source("s1", None).unwrap();
    assert!(!src.indexed);
    let reindex = || {
        svc.commit_story("s1", &src, msg.id, None, |_, _, _| {})
            .unwrap()
    };
    assert_eq!(reindex(), 1);
    assert_eq!(reindex(), 0);
    assert!(current().indexed);
    svc.save_compaction("s1", msg.id, "再修订", "m").unwrap();
    assert!(svc.rollback_latest_compaction("s1").unwrap());
    assert!(current().indexed);
    assert_eq!(current().previous, src.previous);
    assert_eq!(
        svc.rollback_compaction_detail("s1").unwrap(),
        CompactionRollback::IndexOnly
    );
    assert!(!current().indexed);
    assert_eq!(current().previous, src.previous);
    assert_eq!(current().history[0].content, msg.content);
    assert!(svc.rollback_latest_compaction("s1").unwrap());
    assert_eq!(current().previous.unwrap().summary, "旧版");
}

#[test]
fn story_index_is_revoked_when_visibility_owner_or_messages_change() {
    let (_dir, svc) = service();
    let msg = svc
        .add_message(
            "s1",
            "assistant",
            "c：「石桥口令是松鼠。」",
            serde_json::json!({}),
        )
        .unwrap();
    svc.save_compaction("s1", msg.id, "摘要", "m").unwrap();
    let current = || svc.compaction_source("s1", None).unwrap();
    let reindex = || {
        let src = current();
        assert!(!src.indexed);
        svc.commit_story("s1", &src, msg.id, None, |_, _, _| {})
            .unwrap();
        assert!(current().indexed);
    };
    reindex();
    let old = current();
    let old_lookup = || svc.story_excerpt("s1", "c1", "c", msg.id, &old.history, "石桥口令");
    assert!(old_lookup().is_some());
    svc.merge_message_extra("s1", msg.id, serde_json::json!({"hidden": true}))
        .unwrap();
    assert!(old_lookup().is_none());
    reindex();
    assert!(svc
        .story_excerpt("s1", "c1", "c", msg.id, &current().history, "石桥口令")
        .is_none());
    svc.merge_message_extra("s1", msg.id, serde_json::json!({"hidden": false}))
        .unwrap();
    reindex();
    svc.db.write().execute(
        "INSERT INTO characters (id, name, chara_name, description, file_path, data_raw, created_at)
         VALUES ('c2', 'd', 'd', '', '', '{}', '')", [],
    ).unwrap();
    assert!(svc.reassign_character("s1", "c2"));
    assert!(svc.reassign_character("s1", "c1"));
    assert!(old_lookup().is_none());
    reindex();
    assert!(svc.delete_message("s1", msg.id));
    assert!(old_lookup().is_none());
    assert!(!current().indexed);
}

#[test]
fn clear_messages_preserves_everything_on_mid_transaction_failure() {
    let (_dir, svc) = service();
    svc.add_message("s1", "user", "保留", serde_json::json!({}))
        .unwrap();
    svc.save_session_vars(
        "s1",
        &HashMap::from([("flag".to_string(), "原值".to_string())]),
    );
    svc.db.write().execute_batch(
        "CREATE TEMP TRIGGER fail_clear BEFORE DELETE ON session_vars BEGIN SELECT RAISE(ABORT,'simulate'); END;"
    ).unwrap();
    assert!(svc.clear_messages("s1").is_err());
    assert_eq!(svc.get_messages("s1").len(), 1);
    assert_eq!(svc.load_session_vars("s1")["flag"], "原值");
}

fn manual_change(id: i64, latest: i64, op: &str) -> super::manual_mvu::ManualChange {
    serde_json::from_value(serde_json::json!({
        "operation":op, "character_id":"c1", "message_id":id, "latest_id":latest,
        "content":"original", "swipe_id":1, "expected":{"hp":8}, "live":{"hp":8},
        "next":{"stat_data":{"hp":6},"display_data":{"hp":"6"},"snapshot":false}
    }))
    .unwrap()
}

#[test]
fn manual_mvu_history_updates_only_target_and_respects_pinned_metadata() {
    let (_dir, svc) = service();
    let extra = serde_json::json!({"swipe_id":1,"mvu":{"stat_data":{"hp":8.0},"custom":7}});
    let first = svc
        .add_message("s1", "assistant", "original", extra.clone())
        .unwrap()
        .id;
    let last = svc
        .add_message("s1", "assistant", "original", extra.clone())
        .unwrap()
        .id;
    assert!(svc
        .apply_manual_mvu("s1", manual_change(first, last, "retry"))
        .is_err());
    assert!(svc
        .apply_manual_mvu("s1", manual_change(first, first, "pin"))
        .is_err());
    assert!(svc
        .apply_manual_mvu("s2", manual_change(first, last, "pin"))
        .is_err());
    let (pinned, live) = svc
        .apply_manual_mvu("s1", manual_change(first, last, "pin"))
        .unwrap();
    assert!(!live);
    assert_eq!(pinned["snapshot"], true);
    let (history, live) = svc
        .apply_manual_mvu("s1", manual_change(first, last, "replay"))
        .unwrap();
    assert!(!live);
    assert_eq!(history["snapshot"], true);
    assert_eq!(history["custom"], 7);
    assert_eq!(history["stat_data"]["hp"], 6);
    assert!(svc.load_assistant_vars("s1").is_empty());
    assert_eq!(svc.get_message("s1", last).unwrap().extra, extra);
    let (_, live) = svc
        .apply_manual_mvu("s1", manual_change(last, last, "retry"))
        .unwrap();
    assert!(live);
    assert_eq!(svc.load_assistant_vars("s1").tree()["hp"], 6);
    assert!(svc
        .apply_manual_mvu("s1", manual_change(last, last, "retry"))
        .is_err());
    assert_eq!(svc.get_message("s1", last).unwrap().content, "original");
}

#[test]
fn manual_mvu_transaction_rolls_back_if_live_write_fails() {
    let (_dir, svc) = service();
    let extra = serde_json::json!({"swipe_id":1,"mvu":{"stat_data":{"hp":8}}});
    let last = svc
        .add_message("s1", "assistant", "original", extra.clone())
        .unwrap()
        .id;
    svc.db
        .write()
        .execute_batch(
            "CREATE TRIGGER fail_mvu BEFORE INSERT ON session_assistant_vars
        BEGIN SELECT RAISE(ABORT, 'test'); END;",
        )
        .unwrap();
    assert!(svc
        .apply_manual_mvu("s1", manual_change(last, last, "retry"))
        .is_err());
    assert_eq!(svc.get_message("s1", last).unwrap().extra, extra);
    assert!(svc.load_assistant_vars("s1").is_empty());
}
