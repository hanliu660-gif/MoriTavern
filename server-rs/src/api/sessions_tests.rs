#![cfg(test)]
use super::*;
use crate::models::db::Db;
use crate::services::session_service::SessionService;
use crate::utils::test_support::TempDataDir;
use std::sync::Arc;

fn make_session_service() -> (TempDataDir, SessionService) {
    let dir = TempDataDir::new("sessions_api");
    let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
    {
        let conn = db.write();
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
    let svc = SessionService::new(db);
    (dir, svc)
}

#[test]
fn swipe_without_mvu_rolls_back_to_previous_assistant_or_empty() {
    let (_dir, svc) = make_session_service();

    // 1) 首条消息(msg 0)切到无 mvu 且无 <UpdateVariable> 的 swipe → 必须清空幽灵变量为 {}
    let m0 = svc
        .add_message(
            "s1",
            "assistant",
            "开场白A",
            json!({ "mvu": { "stat_data": { "hp": 80 } } }),
        )
        .unwrap();
    svc.save_assistant_vars(
        "s1",
        &crate::parsing::assistant::AssistantVars::from_value(json!({ "hp": 80 })),
    )
    .unwrap();
    sync_swipe_assistant_vars(&svc, "s1", m0.id, None, "开场白B（无变量）");
    assert_eq!(
        svc.load_assistant_vars("s1").tree(),
        &json!({}),
        "首条消息切到无 mvu swipe 应回滚为 {{}}"
    );

    // 2) 首条消息切回自带 mvu 的 swipe → 恢复该 swipe 的 stat_data
    sync_swipe_assistant_vars(
        &svc,
        "s1",
        m0.id,
        Some(json!({ "hp": 100, "lv": 1 })),
        "开场白A",
    );
    assert_eq!(
        svc.load_assistant_vars("s1").tree(),
        &json!({ "hp": 100, "lv": 1 })
    );
    svc.update_message_full(
        "s1",
        m0.id,
        "开场白A",
        json!({ "mvu": { "stat_data": { "hp": 100, "lv": 1 } } }),
    )
    .unwrap();

    // 3) 后续楼层 m2 原本有 swipe0(hp=40),切到无 mvu 的 swipe1 → 必须回滚到最近前序 assistant(m0: hp=100, lv=1)
    let _u1 = svc.add_message("s1", "user", "继续", json!({})).unwrap();
    let m2 = svc
        .add_message(
            "s1",
            "assistant",
            "分支0",
            json!({ "mvu": { "stat_data": { "hp": 40, "lv": 1 } } }),
        )
        .unwrap();
    svc.save_assistant_vars(
        "s1",
        &crate::parsing::assistant::AssistantVars::from_value(json!({ "hp": 40, "lv": 1 })),
    )
    .unwrap();
    sync_swipe_assistant_vars(&svc, "s1", m2.id, None, "分支1（无变量快照）");
    assert_eq!(
        svc.load_assistant_vars("s1").tree(),
        &json!({ "hp": 100, "lv": 1 }),
        "切到无 mvu swipe 不得残留上一 swipe 的 hp=40,应回滚到前序 assistant 的 stat_data"
    );

    // 4) 若无 mvu 的目标 swipe 正文自带 <UpdateVariable>,则在前序基线上应用补丁
    sync_swipe_assistant_vars(
        &svc,
        "s1",
        m2.id,
        None,
        "分支2<UpdateVariable>_.add('hp', -15);</UpdateVariable>",
    );
    assert_eq!(
        svc.load_assistant_vars("s1").tree(),
        &json!({ "hp": 85.0, "lv": 1 })
    );
}
