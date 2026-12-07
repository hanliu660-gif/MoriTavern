#![cfg(test)]
use super::*;
use crate::utils::test_support::TempDataDir;

/// 孤儿任务启动恢复(问题④):遗留 running/planning 置 ended + error 文本
/// 「服务重启,任务中断」;planned(待批准可续跑)/pending/终态不动;
/// 幂等(重复执行零命中);模拟「重开」(drop 后重新 open 同一库文件)后
/// 再插一行 running 仍能恢复——恢复语义跨进程成立。
/// 提交 2 追加:中断任务若已完成若干步骤,产出补写进 result(部分成果兜底);
/// 无已完成产出不伪造,已有 result 不覆盖。
#[test]
fn recover_orphan_tasks_marks_interrupted_once() {
    let dir = TempDataDir::new("task-recover");
    let db_path = dir.join("kedai.db");
    {
        let db = Db::open(&db_path, &dir).expect("开库失败");
        {
            let conn = db.write();
            for (id, status) in [
                ("t-running", "running"),
                ("t-planning", "planning"),
                ("t-planned", "planned"),
                ("t-pending", "pending"),
                ("t-done", "done"),
            ] {
                conn.execute(
                    "INSERT INTO tasks (id, title, status, created_at, updated_at) \
                     VALUES (?1, '目标', ?2, 'c', 'u')",
                    params![id, status],
                )
                .unwrap();
            }
            // 部分成果兜底(提交 2)三态:有已完成步骤 → 补写拼装成果;只有失败/
            // 未开始步骤 → 保持空(不伪造);已有 result → 不覆盖
            let done_plan =
                r#"[{"name":"步骤一","goal":"g","status":"done","result":"已完成产出"}]"#;
            let empty_plan =
                r#"[{"name":"步骤一","goal":"g","status":"error","result":"失败原因"}]"#;
            for (id, plan) in [("t-salvage", done_plan), ("t-noplan", empty_plan)] {
                conn.execute(
                    "INSERT INTO tasks (id, title, status, plan, created_at, updated_at) \
                     VALUES (?1, '目标', 'running', ?2, 'c', 'u')",
                    params![id, plan],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO tasks (id, title, status, plan, result, created_at, updated_at) \
                 VALUES ('t-keep', '目标', 'running', ?1, '既有成果', 'c', 'u')",
                params![done_plan],
            )
            .unwrap();
        }
        let mut ids = recover_orphan_tasks(&db);
        ids.sort();
        assert_eq!(
            ids,
            vec![
                "t-keep".to_string(),
                "t-noplan".to_string(),
                "t-planning".to_string(),
                "t-running".to_string(),
                "t-salvage".to_string()
            ],
            "running/planning 应被恢复"
        );
        let result_of = |db: &Db, id: &str| -> String {
            db.read()
                .unwrap()
                .query_row("SELECT result FROM tasks WHERE id = ?1", params![id], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        let salvaged = result_of(&db, "t-salvage");
        assert!(
            salvaged.contains("## 步骤一") && salvaged.contains("已完成产出"),
            "重启中断的任务应补写已完成步骤的产出: {salvaged}"
        );
        assert_eq!(result_of(&db, "t-noplan"), "", "无已完成产出时不得伪造成果");
        assert_eq!(
            result_of(&db, "t-keep"),
            "既有成果",
            "已有 result 不得被兜底覆盖"
        );
        let status_error_of = |db: &Db, id: &str| -> (String, String) {
            db.read()
                .unwrap()
                .query_row(
                    "SELECT status, error FROM tasks WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
        };
        let (st, err) = status_error_of(&db, "t-running");
        assert_eq!(st, "ended", "running 应置 ended");
        assert!(err.contains("服务重启"), "error 文本应标注中断原因: {err}");
        assert_eq!(status_error_of(&db, "t-planning").0, "ended");
        // planned/pending/done 不动
        assert_eq!(
            status_error_of(&db, "t-planned").0,
            "planned",
            "planned 待批准可跨重启续跑,不动"
        );
        assert_eq!(status_error_of(&db, "t-pending").0, "pending");
        assert_eq!(status_error_of(&db, "t-done").0, "done");
        // 幂等:第二次执行零命中
        assert!(recover_orphan_tasks(&db).is_empty(), "重复执行应零命中");
    }
    // 重开(模拟服务重启):同一库文件再 open,既有行不重复恢复;
    // 新插一行 running → 恢复 → 已终结(「插一行 running → 重开 → 断言已终结」)
    let db2 = Db::open(&db_path, &dir).expect("重开库失败");
    assert!(
        recover_orphan_tasks(&db2).is_empty(),
        "重开后不应重复恢复既有行"
    );
    db2.write()
        .execute(
            "INSERT INTO tasks (id, title, status, created_at, updated_at) \
             VALUES ('t-orphan', '孤儿', 'running', 'c', 'u')",
            [],
        )
        .unwrap();
    assert_eq!(recover_orphan_tasks(&db2), vec!["t-orphan".to_string()]);
    let (st, err): (String, String) = db2
        .read()
        .unwrap()
        .query_row(
            "SELECT status, error FROM tasks WHERE id = 't-orphan'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(st, "ended", "重开后新孤儿应被终结");
    assert!(err.contains("服务重启"), "error 文本应标注中断原因: {err}");
    drop(db2);
}

/// PRODCAP-3:孤儿恢复同批收编未完成子任务——pending/running 置 ended、error 记原因、
/// finished_at 补空值;done 与已有 finished_at 的行**逐字不变**(不伪造、不改写);
/// 重复执行幂等(零命中)。
#[test]
fn recover_orphan_tasks_reaps_unfinished_subtasks() {
    let dir = TempDataDir::new("task-recover-subtasks");
    let db_path = dir.join("kedai.db");
    let db = Db::open(&db_path, &dir).expect("开库失败");
    {
        let conn = db.write();
        conn.execute(
            "INSERT INTO tasks (id, title, status, created_at, updated_at) \
             VALUES ('t-orphan', '孤儿', 'running', 'c', 'u')",
            [],
        )
        .unwrap();
        // 子任务四态:running / pending 待收编;done / 已 finished 的行不得被改写
        for (id, status, finished) in [
            ("s-running", "running", ""),
            ("s-pending", "pending", ""),
            ("s-done", "done", "2026-01-01T00:00:00Z"),
            ("s-ended", "ended", "2026-01-01T00:00:00Z"),
        ] {
            conn.execute(
                "INSERT INTO task_subtasks \
                 (id, task_id, name, instruction, status, result, error, created_at, updated_at, finished_at) \
                 VALUES (?1, 't-orphan', 'n', 'i', ?2, '既有产出', '', 'c', 'u', ?3)",
                params![id, status, finished],
            )
            .unwrap();
        }
    }
    assert_eq!(recover_orphan_tasks(&db), vec!["t-orphan".to_string()]);
    let sub = |db: &Db, id: &str| -> (String, String, String, String) {
        db.read()
            .unwrap()
            .query_row(
                "SELECT status, result, error, finished_at FROM task_subtasks WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
    };
    let (st, result, err, fin) = sub(&db, "s-running");
    assert_eq!(st, "ended", "运行中子任务应被收编");
    assert_eq!(result, "既有产出", "收编不得改写 result(不伪造)");
    assert!(err.contains("服务重启"), "原因应写入 error: {err}");
    assert!(!fin.is_empty(), "finished_at 应补记");
    let (st_pending, _, _, fin_pending) = sub(&db, "s-pending");
    assert_eq!(st_pending, "ended", "pending 子任务同样收编");
    assert!(!fin_pending.is_empty());
    assert_eq!(
        sub(&db, "s-done"),
        (
            "done".into(),
            "既有产出".into(),
            "".into(),
            "2026-01-01T00:00:00Z".into()
        ),
        "已 done 的行逐字不变"
    );
    assert_eq!(
        sub(&db, "s-ended"),
        (
            "ended".into(),
            "既有产出".into(),
            "".into(),
            "2026-01-01T00:00:00Z".into()
        ),
        "已终态的行逐字不变(幂等,不覆盖 finished_at)"
    );
    // 幂等:再跑一次零命中,收编行各列仍逐字不变
    assert!(recover_orphan_tasks(&db).is_empty(), "重复执行应零命中");
    let (st_again, result_again, _, fin_again) = sub(&db, "s-running");
    assert_eq!(st_again, "ended");
    assert_eq!(result_again, "既有产出");
    assert_eq!(fin_again, fin, "finished_at 不得被二次改写");
}
