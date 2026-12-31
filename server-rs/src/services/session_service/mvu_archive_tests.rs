use super::{add_second_session, service, SessionService};
use crate::models::mvu_archive::{smaller_extra, unpack_mvu};
use crate::services::{session_fork::fork_session, sync_service::export_sync_bundle};
use serde_json::{json, Value};

fn snapshot(hp: u32) -> Value {
    json!({"other":true, "mvu": {
        "stat_data":{"hp":hp}, "schema":{"type":"object"}, "initialized_lorebooks":{"test":true},
        "display_data":{"hp":"显示".repeat(360)}, "delta_data":{"hp":-2}
    }})
}

fn put(svc: &SessionService, extra: Value) -> i64 {
    svc.add_message("s1", "assistant", "正文", extra)
        .unwrap()
        .id
}

fn raw(svc: &SessionService, id: i64) -> String {
    svc.db
        .write()
        .query_row("SELECT extra FROM messages WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn preview_has_no_writes_and_execution_skips_protected_messages() {
    let (_dir, svc) = service();
    add_second_session(&svc);
    let mut pinned = snapshot(20);
    pinned["mvu"]["snapshot"] = json!(true);
    let mut swipe = snapshot(10);
    swipe["swipes"] = json!([{}, {}]);
    let first = put(&svc, snapshot(40));
    let candidate = put(&svc, snapshot(30));
    let protected = put(&svc, pinned);
    let branch = put(&svc, swipe);
    let other = svc
        .add_message("s2", "assistant", "其他", snapshot(15))
        .unwrap()
        .id;
    let tiny = put(&svc, json!({"mvu":{"stat_data":{},"delta_data":{}}}));
    let tail = put(&svc, snapshot(8));
    let last = svc.add_message("s1", "user", "继续", json!({})).unwrap().id;
    let skipped = [first, protected, branch, other, tiny, tail, last];
    let originals = skipped.map(|id| raw(&svc, id));
    let old = raw(&svc, candidate);
    let preview = svc.compact_mvu("s1", 1, last, false).unwrap();
    assert_eq!(preview.0, 1);
    assert_eq!(raw(&svc, candidate), old);
    assert!(svc.compact_mvu("s1", 1, other, true).is_err());
    assert!(svc.compact_mvu("s2", 1, last, true).is_err());
    assert_eq!(svc.compact_mvu("s1", 1, last, true).unwrap(), preview);
    assert_eq!(preview.1, old.len() - raw(&svc, candidate).len());
    assert_eq!(skipped.map(|id| raw(&svc, id)), originals);
    assert_eq!(svc.compact_mvu("s1", 1, last, true).unwrap(), (0, 0));
    let stored: Value = serde_json::from_str(&raw(&svc, candidate)).unwrap();
    for key in ["stat_data", "schema", "initialized_lorebooks"] {
        assert_eq!(stored["mvu"][key], snapshot(30)["mvu"][key]);
    }
}

#[test]
fn recovery_survives_export_branch_edit_and_truncation() {
    let (dir, svc) = service();
    put(&svc, snapshot(8));
    let target = put(&svc, snapshot(6));
    let tail = put(&svc, snapshot(4));
    assert_eq!(svc.compact_mvu("s1", 1, tail, true).unwrap().0, 1);
    assert_eq!(svc.get_message("s1", target).unwrap().extra, snapshot(6));
    assert_eq!(svc.export_chat("s1")[1].extra.as_ref(), Some(&snapshot(6)));
    let sync = export_sync_bundle(&svc.db, dir.path(), "test").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&sync.sessions[0].messages[1].extra).unwrap(),
        snapshot(6)
    );
    let fork = fork_session(&svc.db, dir.path(), "s1", Some(target), None).unwrap();
    assert_eq!(svc.get_messages(&fork.session.id)[1].extra, snapshot(6));
    assert_eq!(svc.load_assistant_vars(&fork.session.id).tree()["hp"], 6);
    assert_eq!(svc.truncate_messages_after("s1", target), 1);
    assert_eq!(svc.recalculate_assistant_vars("s1", None).tree()["hp"], 6);
    let edited = svc.update_message("s1", target, "修改后").unwrap();
    assert_eq!(edited.extra["mvu"], snapshot(6)["mvu"]);
}

#[test]
fn legacy_writes_win_and_corrupt_data_is_rejected() {
    let original = json!({"mvu":{"stat_data":{"health":10}, "display_data":{"health":10}}});
    let raw = smaller_extra(&original.to_string()).unwrap().unwrap();
    let mut mirror: Value = serde_json::from_str(&raw).unwrap();
    unpack_mvu(&mut mirror).unwrap();
    assert_eq!(mirror, original);
    let packed = smaller_extra(&snapshot(7).to_string()).unwrap().unwrap();
    let mut old: Value = serde_json::from_str(&packed).unwrap();
    old["mvu"]["display_data"] = json!({"hp":"新值"});
    unpack_mvu(&mut old).unwrap();
    assert_eq!(old["mvu"]["display_data"]["hp"], "新值");
    assert_eq!(old["mvu"]["delta_data"]["hp"], -2);
    for bad in [json!(2147483648_u64), json!(1)] {
        let mut broken: Value = serde_json::from_str(&packed).unwrap();
        broken["mvu"]["_mori_view_v1"][1] = bad;
        let original = broken.clone();
        assert!(unpack_mvu(&mut broken).is_err());
        assert_eq!(broken, original);
    }
    let mut stale: Value = serde_json::from_str(&packed).unwrap();
    stale["mvu"]["stat_data"]["hp"] = json!(1);
    unpack_mvu(&mut stale).unwrap();
    assert!(stale["mvu"].get("display_data").is_none());
}

#[test]
fn failed_execution_rolls_back_any_earlier_rows() {
    let (_dir, svc) = service();
    put(&svc, snapshot(8));
    let first = put(&svc, snapshot(7));
    let next = put(&svc, snapshot(6));
    let last = put(&svc, snapshot(4));
    let old = raw(&svc, first);
    svc.db.write().execute_batch(&format!("CREATE TRIGGER stop_compaction BEFORE UPDATE OF extra ON messages WHEN OLD.id={next} BEGIN SELECT RAISE(ABORT,'stop'); END;")).unwrap();
    assert!(svc.compact_mvu("s1", 1, last, true).is_err());
    assert_eq!(raw(&svc, first), old);
}

#[test]
fn interval_and_keep_follow_conversation_order() {
    let (_dir, svc) = service();
    let ids: Vec<_> = (0..54).map(|i| put(&svc, snapshot(i))).collect();
    let keep = [ids[0], ids[50], ids[51], ids[52], ids[53]];
    let old = keep.map(|id| raw(&svc, id));
    assert_eq!(svc.compact_mvu("s1", 3, ids[53], true).unwrap().0, 49);
    assert_eq!(keep.map(|id| raw(&svc, id)), old);
}
