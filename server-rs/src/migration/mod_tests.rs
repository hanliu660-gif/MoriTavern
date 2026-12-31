use super::*;
use crate::utils::test_support::TempDataDir;

/// 隔离临时数据目录(uuid 唯一 + 作用域结束自动清理)
fn temp_dir(tag: &str) -> TempDataDir {
    TempDataDir::new(&format!("migration-{tag}"))
}

/// usage 缓存列迁移:旧版 llm_requests(无 usage 列)补列成功,且幂等可重复执行。
#[test]
fn ensure_llm_requests_usage_columns_adds_and_is_idempotent() {
    let dir = temp_dir("usage-columns");
    let db = dir.join(DATABASE_FILE);
    let conn = Connection::open(&db).unwrap();
    // 旧版表结构(2026-08 缓存感知管线之前):无 prompt_cache_hit_tokens 等列
    conn.execute_batch(
        "CREATE TABLE llm_requests (
          id          INTEGER PRIMARY KEY AUTOINCREMENT,
          session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
          run_id      TEXT NOT NULL,
          seq         INTEGER NOT NULL,
          payload     TEXT NOT NULL,
          model       TEXT NOT NULL DEFAULT '',
          created_at  TEXT NOT NULL
        );",
    )
    .unwrap();

    ensure_llm_requests_usage_columns(&conn).unwrap();
    let columns = table_columns(&conn, "main", "llm_requests")
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect::<Vec<_>>();
    for expected in [
        "prompt_cache_hit_tokens",
        "prompt_cache_miss_tokens",
        "prompt_tokens",
        "completion_tokens",
    ] {
        assert!(
            columns.iter().any(|c| c == expected),
            "迁移后应包含列 {expected},实际: {columns:?}"
        );
    }
    // 新列默认值 0(NOT NULL DEFAULT 0)
    let hit: i64 = conn
        .query_row(
            "SELECT prompt_cache_hit_tokens FROM llm_requests LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(hit, 0);

    // 幂等:重复执行不报错、不产生重复列
    ensure_llm_requests_usage_columns(&conn).unwrap();
    let columns2 = table_columns(&conn, "main", "llm_requests")
        .unwrap()
        .into_iter()
        .filter(|c| c.name == "prompt_cache_hit_tokens")
        .count();
    assert_eq!(columns2, 1, "重复迁移不应产生重复列");
    drop(conn);
}

/// 批 D(2026-10-16):undo_snapshots 补 seq/call_id/run_id 列 +
/// `(session_id, seq)` 索引;seq 旧行按 rowid 回填(插入顺序 = 当时的执行顺序),
/// 身份列保持 NULL(不伪造);幂等可重复执行。
#[test]
fn ensure_undo_snapshots_restore_columns_adds_backfills_and_is_idempotent() {
    let dir = temp_dir("undo-restore-columns");
    let db = dir.join(DATABASE_FILE);
    let conn = Connection::open(&db).unwrap();
    // 旧版表结构(批 D 之前):无 seq / call_id / run_id 列
    conn.execute_batch(
        "CREATE TABLE undo_snapshots (
          id                TEXT PRIMARY KEY,
          session_id        TEXT NOT NULL,
          anchor_message_id INTEGER,
          tool_name         TEXT NOT NULL,
          label             TEXT NOT NULL DEFAULT '',
          payload           TEXT NOT NULL,
          created_at        TEXT NOT NULL
        );",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO undo_snapshots (id, session_id, tool_name, payload, created_at)
         VALUES ('a', 's', 'write', '{}', 't1'), ('b', 's', 'write', '{}', 't2')",
        [],
    )
    .unwrap();

    ensure_undo_snapshots_restore_columns(&conn).unwrap();
    let columns = table_columns(&conn, "main", "undo_snapshots")
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect::<Vec<_>>();
    for expected in ["seq", "call_id", "run_id"] {
        assert!(
            columns.iter().any(|c| c == expected),
            "迁移后应包含列 {expected},实际: {columns:?}"
        );
    }
    // seq 回填:按 rowid(插入顺序),a < b
    let seq_a: i64 = conn
        .query_row("SELECT seq FROM undo_snapshots WHERE id = 'a'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let seq_b: i64 = conn
        .query_row("SELECT seq FROM undo_snapshots WHERE id = 'b'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(seq_a < seq_b, "seq 应按插入顺序回填: a={seq_a} b={seq_b}");
    // 身份列保持 NULL:旧行没有身份,不伪造
    let call_id: Option<String> = conn
        .query_row(
            "SELECT call_id FROM undo_snapshots WHERE id = 'a'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(call_id.is_none(), "旧行 call_id 应为 NULL(不伪造)");
    // 排序索引由本 ensure 创建(刻意不在建表批,防旧库引用未补列炸升级——ddl.rs 注释)
    let has_idx: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index'                  AND name='idx_undo_snapshots_session_seq')",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| v == 1)
        .unwrap_or(false);
    assert!(has_idx, "ensure 应创建 (session_id, seq) 排序索引");
    // 幂等:重复执行不报错、seq 不被二次改写
    ensure_undo_snapshots_restore_columns(&conn).unwrap();
    let seq_a2: i64 = conn
        .query_row("SELECT seq FROM undo_snapshots WHERE id = 'a'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(seq_a, seq_a2, "重复迁移不应改写已有 seq");
    // 降级写入:旧版 exe 不认识 seq 列,升级后的库被它写入新快照时 seq 为 NULL。
    // 再次升级必须回填这些行(否则 COALESCE(seq,rowid) 会把两个 id 域混在一起排序)。
    conn.execute("UPDATE undo_snapshots SET seq = NULL WHERE id = 'a'", [])
        .unwrap();
    ensure_undo_snapshots_restore_columns(&conn).unwrap();
    let seq_null_filled: Option<i64> = conn
        .query_row("SELECT seq FROM undo_snapshots WHERE id = 'a'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let rowid_a: i64 = conn
        .query_row("SELECT rowid FROM undo_snapshots WHERE id = 'a'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        seq_null_filled,
        Some(rowid_a),
        "降级写入的 NULL seq 必须在下次迁移回填"
    );
    drop(conn);
}

/// 批 D-1(2026-10-16):tool_calls 补 snapshot_id 列(可空不回填——旧调用行
/// 没有快照身份,不伪造);幂等可重复执行。
#[test]
fn ensure_tool_calls_snapshot_id_column_adds_and_is_idempotent() {
    let dir = temp_dir("tool-calls-snapshot");
    let db = dir.join(DATABASE_FILE);
    let conn = Connection::open(&db).unwrap();
    // 旧版表结构(批 D-1 之前):无 snapshot_id 列
    conn.execute_batch(
        "CREATE TABLE tool_calls (
          id               TEXT PRIMARY KEY,
          agent_session_id TEXT NOT NULL,
          name             TEXT NOT NULL,
          input            TEXT NOT NULL,
          output           TEXT NOT NULL,
          duration_ms      INTEGER NOT NULL,
          created_at       TEXT NOT NULL
        );",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO tool_calls (id, agent_session_id, name, input, output, duration_ms, created_at)
         VALUES ('c1', 'a1', 'write', '{}', '{}', 1, 't')",
        [],
    )
    .unwrap();

    ensure_tool_calls_snapshot_id_column(&conn).unwrap();
    let columns = table_columns(&conn, "main", "tool_calls")
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect::<Vec<_>>();
    assert!(
        columns.iter().any(|c| c == "snapshot_id"),
        "迁移后应包含 snapshot_id 列,实际: {columns:?}"
    );
    let snap: Option<String> = conn
        .query_row(
            "SELECT snapshot_id FROM tool_calls WHERE id = 'c1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(snap.is_none(), "旧行 snapshot_id 应为 NULL(不伪造)");

    // 幂等:重复执行不报错、不产生重复列
    ensure_tool_calls_snapshot_id_column(&conn).unwrap();
    let dup = table_columns(&conn, "main", "tool_calls")
        .unwrap()
        .into_iter()
        .filter(|c| c.name == "snapshot_id")
        .count();
    assert_eq!(dup, 1, "重复迁移不应产生重复列");
    drop(conn);
}

/// memory_entries 升级(升级工作流 B1+B2):旧库(无 pinned 列 / 无 FTS)补列建索引成功、
/// pinned 默认 0、FTS 索引经 rebuild 回填旧行、幂等可重复执行,且迁移后 schema 与
/// 新版 CREATE_TABLES 一致(合并比对依赖)。
#[test]
fn ensure_memory_entries_pinned_and_fts_upgrade_and_is_idempotent() {
    let dir = temp_dir("memory-entries-upgrade");
    let db = dir.join(DATABASE_FILE);
    let conn = Connection::open(&db).unwrap();
    // 旧版表结构(升级工作流之前):无 pinned 列、无 FTS 索引
    conn.execute_batch(
        "CREATE TABLE memory_entries (
          id                INTEGER PRIMARY KEY AUTOINCREMENT,
          character_id      TEXT NOT NULL,
          source_session_id TEXT,
          kind              TEXT NOT NULL CHECK (kind IN ('distilled','tool','manual')),
          content           TEXT NOT NULL,
          usage_count       INTEGER NOT NULL DEFAULT 0,
          last_usage        TEXT,
          selected          INTEGER NOT NULL DEFAULT 1,
          created_at        TEXT NOT NULL,
          updated_at        TEXT NOT NULL
        );
        CREATE TABLE backfill_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO memory_entries (character_id, kind, content, created_at, updated_at) \
         VALUES ('c1', 'manual', '旧库记忆:图书馆初识', 'c', 'u')",
        [],
    )
    .unwrap();

    ensure_memory_entries_pinned_column(&conn).unwrap();
    conn.execute_batch(super::ddl::MEMORY_ENTRIES_FTS_DDL)
        .unwrap();
    ensure_memory_entries_fts_backfill(&conn).unwrap();

    // pinned 列默认 0
    let pinned: i64 = conn
        .query_row("SELECT pinned FROM memory_entries LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(pinned, 0, "旧行 pinned 应默认 0");
    // FTS rebuild 已回填旧行
    let hit: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM memory_entries_fts WHERE content MATCH '\"图书馆\"'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hit, 1, "rebuild 应把旧行灌进 FTS 索引");
    // trigger 同步:插入新行后 FTS 可见
    conn.execute(
        "INSERT INTO memory_entries (character_id, kind, content, created_at, updated_at) \
         VALUES ('c1', 'manual', '新行:美术馆', 'c', 'u')",
        [],
    )
    .unwrap();
    let hit2: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM memory_entries_fts WHERE content MATCH '\"美术馆\"'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hit2, 1, "AFTER INSERT trigger 应同步索引");

    // 幂等:重复执行不报错、不重复 rebuild(backfill_meta 标记)
    ensure_memory_entries_pinned_column(&conn).unwrap();
    ensure_memory_entries_fts_backfill(&conn).unwrap();
    let dup = table_columns(&conn, "main", "memory_entries")
        .unwrap()
        .into_iter()
        .filter(|c| c.name == "pinned")
        .count();
    assert_eq!(dup, 1, "重复迁移不应产生重复列");

    // 迁移后 schema 与新版 CREATE_TABLES 建出的表 normalize 后一致
    let migrated = normalize_sql(
        conn.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name='memory_entries'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
        .as_str(),
    );
    let fresh_conn = Connection::open_in_memory().unwrap();
    fresh_conn
        .execute_batch(crate::models::db::create_tables_sql())
        .unwrap();
    let fresh = normalize_sql(
        fresh_conn
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type='table' AND name='memory_entries'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
            .as_str(),
    );
    assert_eq!(
        migrated, fresh,
        "迁移后 memory_entries schema 应与新建库一致"
    );
    drop(conn);
}

#[test]
fn ensure_llm_requests_usage_columns_matches_fresh_schema() {
    let dir = temp_dir("usage-schema");
    let db = dir.join(DATABASE_FILE);
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE llm_requests (
          id          INTEGER PRIMARY KEY AUTOINCREMENT,
          session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
          run_id      TEXT NOT NULL,
          seq         INTEGER NOT NULL,
          payload     TEXT NOT NULL,
          model       TEXT NOT NULL DEFAULT '',
          created_at  TEXT NOT NULL
        );",
    )
    .unwrap();
    ensure_llm_requests_usage_columns(&conn).unwrap();
    let migrated = normalize_sql(
        conn.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name='llm_requests'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
        .as_str(),
    );

    let fresh_conn = Connection::open_in_memory().unwrap();
    fresh_conn
        .execute_batch(crate::models::db::create_tables_sql())
        .unwrap();
    let fresh = normalize_sql(
        fresh_conn
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type='table' AND name='llm_requests'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
            .as_str(),
    );
    assert_eq!(
        migrated, fresh,
        "迁移后 schema 应与新建表 normalize 后一致(迁移: {migrated} / 新建: {fresh})"
    );
    drop(conn);
}

fn create_database(path: &Path, marker: &str) {
    let conn = Connection::open(path.join(DATABASE_FILE)).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE characters(id TEXT PRIMARY KEY, name TEXT NOT NULL);
         CREATE TABLE sessions(id TEXT PRIMARY KEY, character_id TEXT NOT NULL REFERENCES characters(id));
         CREATE TABLE messages(id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL REFERENCES sessions(id), content TEXT NOT NULL);",
    )
    .unwrap();
    conn.execute("INSERT INTO characters VALUES('same', ?1)", [marker])
        .unwrap();
    conn.execute("INSERT INTO sessions VALUES('session', 'same')", [])
        .unwrap();
    conn.execute(
        "INSERT INTO messages(id, session_id, content) VALUES(1, 'session', ?1)",
        [marker],
    )
    .unwrap();
}

#[test]
fn snapshot_includes_uncheckpointed_wal() {
    let dir = temp_dir("snapshot");
    let db = dir.join(DATABASE_FILE);
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, value TEXT);",
    )
    .unwrap();
    conn.execute("INSERT INTO t(value) VALUES('wal-data')", [])
        .unwrap();
    let snapshot = dir.join("snapshot.db");
    snapshot_database(&db, &snapshot).unwrap();
    let snapshot_conn = Connection::open(snapshot).unwrap();
    assert_eq!(
        snapshot_conn
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(conn);
}

#[test]
fn merge_never_cleans_inputs_nested_paths_aliases_or_nonempty_work_dirs() {
    let root = temp_dir("merge-guard");
    let first = root.join("first");
    let other = root.join("second");
    let used = root.join("used");
    for path in [&first, &other, &used] {
        std::fs::create_dir(path).unwrap();
        std::fs::write(path.join("keep.txt"), b"safe").unwrap();
    }
    create_database(&first, "first");
    create_database(&other, "second");
    let verify = |work: &Path| {
        assert!(merge_data_dirs(&first, &other, work).is_err());
        for path in [&first, &other, &used] {
            assert_eq!(std::fs::read(path.join("keep.txt")).unwrap(), b"safe");
        }
        for path in [&first, &other] {
            assert!(path.join(DATABASE_FILE).is_file());
        }
    };
    verify(&first);
    verify(&other);
    verify(root.path());
    verify(&used);
    verify(&first.join("nested/new"));
    verify(&other.join("nested/new"));
    assert!(!first.join("nested").exists());
    assert!(!other.join("nested").exists());
    #[cfg(unix)]
    {
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&first, &alias).unwrap();
        verify(&alias);
        verify(&alias.join("inside"));
        assert!(!first.join("inside").exists());
        std::fs::create_dir(root.join("clear")).unwrap();
        std::os::unix::fs::symlink(root.join("clear"), root.join("link")).unwrap();
        verify(&root.join("link"));
    }
    let empty = root.join("empty");
    std::fs::create_dir(&empty).unwrap();
    merge_data_dirs(&first, &other, &empty).unwrap();
    assert!(empty.join(DATABASE_FILE).is_file());
}

#[test]
fn merge_preserves_local_history_without_importing_private_modules() {
    let local = temp_dir("private-local");
    let remote = temp_dir("private-remote");
    let target = temp_dir("private-work");
    create_database(&local, "local");
    create_database(&remote, "foreign");
    let files = [
        "agent_flows.json",
        "tool_permissions.json",
        "task_executors.json",
        "plugins/plugin.json",
        "web-patches/active/index.html",
        "mori-extensions-v1/draft.js",
    ];
    for name in files {
        let p = remote.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"{}").unwrap();
    }
    std::fs::write(local.join("agent_flows.json"), b"[]").unwrap();
    std::fs::create_dir_all(remote.join("imports/mori-extensions-v1")).unwrap();
    std::fs::write(
        remote.join("imports/mori-extensions-v1/note.txt"),
        b"archive",
    )
    .unwrap();
    let work = target.join("work");
    merge_data_dirs(&local, &remote, &work).unwrap();
    assert_eq!(std::fs::read(work.join("agent_flows.json")).unwrap(), b"[]");
    assert_eq!(
        std::fs::read(work.join("imports/mori-extensions-v1/note.txt")).unwrap(),
        b"archive"
    );
    for name in &files[1..] {
        assert!(remote.join(name).is_file());
        assert!(!work.join(name).exists());
    }
}

#[test]
fn merge_remaps_conflicting_keys_and_is_idempotent() {
    let baseline = temp_dir("baseline");
    let source = temp_dir("source");
    // 守卫绑定到局部变量:写成 `temp_dir("first").join("work")` 会让守卫语句末即析构,
    // 随后 merge_data_dirs 重建 <root>/work → 目录复活成残留(见 test_support 模块头)
    let first_root = temp_dir("first");
    let second_root = temp_dir("second");
    let first = first_root.join("work");
    let second = second_root.join("work");
    create_database(&baseline, "baseline");
    create_database(&source, "source");

    let report = merge_data_dirs(&baseline, &source, &first).unwrap();
    assert_eq!(report.foreign_key_errors, 0);
    let conn = Connection::open(first.join(DATABASE_FILE)).unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM characters", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM sessions", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM messages", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    drop(conn);

    merge_data_dirs(&first, &source, &second).unwrap();
    let conn = Connection::open(second.join(DATABASE_FILE)).unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM characters", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM messages", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}
