// 幂等 DDL 升级:新增表 DDL 常量与 ensure_* 补列/补表函数(缺失才执行,已存在跳过)。
use rusqlite::Connection;

/// 计划二新增的 7 作用域变量表。合并前对两侧各补一次 DDL,避免旧版本数据库
/// (无此表)与新版本数据库合并时因「基线缺少源表」停止(§4.3)。
pub(super) const SCOPE_VARIABLES_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS scope_variables (
  scope      TEXT NOT NULL,
  scope_id   TEXT NOT NULL DEFAULT '',
  data_raw   TEXT NOT NULL DEFAULT '{}',
  updated_at TEXT NOT NULL,
  PRIMARY KEY (scope, scope_id)
)"#;
/// 阶段三新增的用户脚本表(ScriptTree 全局脚本)。合并前对两侧各补一次 DDL,
/// 与 SCOPE_VARIABLES_DDL 同理,避免旧库与新库合并时因「基线缺少源表」停止(§4.3)。
pub(super) const USER_SCRIPTS_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS user_scripts (
  id         TEXT PRIMARY KEY,
  scope      TEXT NOT NULL,
  owner_id   TEXT NOT NULL DEFAULT '',
  data_json  TEXT NOT NULL DEFAULT '[]',
  updated_at TEXT NOT NULL,
  UNIQUE (scope, owner_id)
)"#;
/// 上下文压缩摘要表。合并前对两侧各补一次 DDL,与 SCOPE_VARIABLES_DDL 同理,
/// 避免旧库与新库合并时因「基线缺少源表」停止(§4.3)。
pub(super) const SESSION_COMPACTIONS_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS session_compactions (
  session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  upto_message_id INTEGER NOT NULL,
  summary         TEXT NOT NULL DEFAULT '',
  model           TEXT NOT NULL DEFAULT '',
  created_at      TEXT NOT NULL,
  PRIMARY KEY (session_id, upto_message_id)
)"#;
/// LLM 请求快照表(第四点·主题 A):记录每次真正下发给模型的完整消息数组。
/// 合并前对两侧各补一次 DDL,避免旧库与新库合并时因「基线缺少源表」停止(§4.3)。
pub(super) const LLM_REQUESTS_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS llm_requests (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  run_id      TEXT NOT NULL,
  seq         INTEGER NOT NULL,
  payload     TEXT NOT NULL,
  model       TEXT NOT NULL DEFAULT '',
  created_at  TEXT NOT NULL
)"#;
/// llm_requests 的 usage 缓存列(2026-08 缓存感知管线):(列名, DDL 片段)。
/// 旧库经 ALTER ADD COLUMN 补齐;列追加在表尾,与新版 CREATE_TABLES 建出的
/// schema normalize 后一致,保证跨库合并的 schema 一致性比对不冲突。
const LLM_REQUESTS_USAGE_COLUMNS: [(&str, &str); 4] = [
    (
        "prompt_cache_hit_tokens",
        "prompt_cache_hit_tokens INTEGER NOT NULL DEFAULT 0",
    ),
    (
        "prompt_cache_miss_tokens",
        "prompt_cache_miss_tokens INTEGER NOT NULL DEFAULT 0",
    ),
    ("prompt_tokens", "prompt_tokens INTEGER NOT NULL DEFAULT 0"),
    (
        "completion_tokens",
        "completion_tokens INTEGER NOT NULL DEFAULT 0",
    ),
];

/// 幂等 schema 升级:为 llm_requests 补 usage 缓存列(缺失才 ALTER,已存在跳过)。
/// 启动时(Db::open)与跨库合并前(merge_databases 两侧)各执行一次。
pub fn ensure_llm_requests_usage_columns(conn: &Connection) -> Result<(), String> {
    let mut existing: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("PRAGMA table_info(llm_requests)")
            .map_err(|e| format!("读取 llm_requests 列失败: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("遍历 llm_requests 列失败: {e}"))?;
        for name in rows.flatten() {
            existing.push(name.to_lowercase());
        }
    }
    for (name, ddl) in LLM_REQUESTS_USAGE_COLUMNS {
        if existing.iter().any(|c| c == name) {
            continue;
        }
        conn.execute(&format!("ALTER TABLE llm_requests ADD COLUMN {ddl}"), [])
            .map_err(|e| format!("为 llm_requests 补列 {name} 失败: {e}"))?;
    }
    Ok(())
}

/// 共用的幂等补列逻辑。表不存在时交由建表批次处理。
///
/// 语义与既有 ensure_* 列迁移一致:
/// - 表不存在(极旧快照/手工建库/测试手工建库)时**零列返回**,交建表批负责,不得 ALTER 报错;
/// - 列已存在即跳过(幂等,重复执行不产生重复列);
/// - 列追加在表尾,与新版 CREATE_TABLES 建出的 schema normalize 后一致
///   (跨库合并的 schema 一致性比对依赖此点)。
fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    column_type: &str,
) -> Result<(), String> {
    let mut existing: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(|e| format!("读取 {table} 列失败: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("遍历 {table} 列失败: {e}"))?;
        for name in rows.flatten() {
            existing.push(name.to_lowercase());
        }
    }
    if existing.is_empty() {
        return Ok(());
    }
    if existing.iter().any(|c| c == column) {
        return Ok(());
    }
    conn.execute(
        &format!("ALTER TABLE {table} ADD COLUMN {column} {column_type}"),
        [],
    )
    .map_err(|e| format!("为 {table} 补 {column} 列失败: {e}"))?;
    Ok(())
}

/// 幂等 schema 升级(2026-09-17 P-11):为 characters 补 `derived_json` 派生列。
///
/// 用途:缓存从 `data_raw` 提取的 6 个派生字段(first_mes / alternate_greetings /
/// regex_scripts / creator / character_version / creator_notes),让列表接口**零 JSON 解析**
/// ——此前无论列表还是详情都对每张卡做整份 `serde_json::from_str`,列表成本是
/// O(卡数 × 卡体积)。
///
/// **该列是缓存而非事实源**:读取侧在列为空/非法时回退解析 `data_raw`,故:
/// - 旧库未回填、旁路写入未同步等情形只会「慢」,不会显示错数据;
/// - 回填是性能必需而非正确性必需,可增量推进;
/// - 新旧版本代码混用安全(旧代码 SELECT 全为显式列名,不读该列)。
///
/// 带 DEFAULT(不是可空列):`merge.rs` 的 `merge_table` 用「源表全列 + 动态占位符」插入,
/// 旧快照行不含该列,靠默认值补齐;旧库 ALTER 时既有行也自动取默认值(零迁移成本)。
/// 类型串与 `CREATE_TABLES` 内**逐字一致**,否则 `PRAGMA table_info` 的 dflt 指纹不等即红。
pub fn ensure_characters_derived_json_column(conn: &Connection) -> Result<(), String> {
    add_column_if_missing(
        conn,
        "characters",
        "derived_json",
        "TEXT NOT NULL DEFAULT '{}'",
    )
}

/// 契约变更历史表(阶段 C):append-only 审计 + 回滚源。合并前对两侧各补一次 DDL,
/// 与 SCOPE_VARIABLES_DDL 同理,避免旧库与新库合并时因「基线缺少源表」停止(§4.3)。
/// 索引不参与 schema 一致性比对(schema_map 仅读 type='table'),无需在此重复。
/// 注意:seq 仅库内局部有效——跨库合并(merge_databases)时主键冲突会被重映射,
/// rationale 中「回滚自 seq N」仅作提示,合并后时间线以 created_at 为准。
pub(super) const CONTRACT_CHANGELOG_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS contract_changelog (
  seq          INTEGER PRIMARY KEY AUTOINCREMENT,
  character_id TEXT NOT NULL,
  source       TEXT NOT NULL,
  op_kind      TEXT NOT NULL,
  path         TEXT NOT NULL DEFAULT 'contract',
  before_json  TEXT,
  after_json   TEXT,
  rationale    TEXT,
  created_at   TEXT NOT NULL
)"#;
/// 契约运行态表(P5):kaleido_state(每会话一行)+ kaleido_changelog(逐 op append)。
/// 合并前对两侧各补一次 DDL,与 SCOPE_VARIABLES_DDL 同理(§4.3);索引不参与
/// schema 一致性比对(schema_map 仅读 type='table')。kaleido_state 按业务键
/// session_id 单列主键,合并冲突走 INSERT 重映射路径(与其他 TEXT 主键表一致)。
pub(super) const KALEIDO_STATE_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS kaleido_state (
  session_id       TEXT PRIMARY KEY,
  contract_version INTEGER NOT NULL,
  stat_data        TEXT NOT NULL,
  meta_json        TEXT NOT NULL,
  revision_seq     INTEGER NOT NULL DEFAULT 0,
  revision_hash    TEXT NOT NULL DEFAULT '',
  updated_at       TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS kaleido_changelog (
  seq        INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  turn_id    INTEGER NOT NULL,
  entry_json TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_kaleido_changelog_session ON kaleido_changelog(session_id, seq);
"#;
/// 跨会话记忆蒸馏表(落地项 2):memory_entries。合并前对两侧各补一次 DDL,
/// 与 SCOPE_VARIABLES_DDL 同理(§4.3);索引不参与 schema 一致性比对。
/// 正文只有 content 一列(蒸馏产物即短记忆行,无 raw/summary 拆分——若未来需要
/// 保留原文,拆两条或 ALTER 补列,normalize_sql 已兼容表尾追加列)。
pub(super) const MEMORY_ENTRIES_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS memory_entries (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  character_id      TEXT NOT NULL,
  source_session_id TEXT,
  kind              TEXT NOT NULL CHECK (kind IN ('distilled','tool','manual')),
  content           TEXT NOT NULL,
  usage_count       INTEGER NOT NULL DEFAULT 0,
  last_usage        TEXT,
  selected          INTEGER NOT NULL DEFAULT 1,
  created_at        TEXT NOT NULL,
  updated_at        TEXT NOT NULL,
  pinned            INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_memory_entries_character ON memory_entries(character_id, selected);
"#;

/// 记忆全文检索(升级工作流 B1):FTS5 外部内容表 + 3 个同步 trigger。
/// 与 models/db/schema.rs CREATE_TABLES 内的文本保持一致(normalize 比对依赖);
/// FTS 虚拟表与其影子表不参与合并比对(见 merge.rs is_fts_table)。
pub(super) const MEMORY_ENTRIES_FTS_DDL: &str = r#"
CREATE VIRTUAL TABLE IF NOT EXISTS memory_entries_fts USING fts5(
  content,
  content='memory_entries',
  content_rowid='id',
  tokenize='trigram'
);
CREATE TRIGGER IF NOT EXISTS memory_entries_ai AFTER INSERT ON memory_entries BEGIN
  INSERT INTO memory_entries_fts(rowid, content) VALUES (new.id, new.content);
END;
CREATE TRIGGER IF NOT EXISTS memory_entries_ad AFTER DELETE ON memory_entries BEGIN
  INSERT INTO memory_entries_fts(memory_entries_fts, rowid, content)
    VALUES('delete', old.id, old.content);
END;
CREATE TRIGGER IF NOT EXISTS memory_entries_au AFTER UPDATE ON memory_entries BEGIN
  INSERT INTO memory_entries_fts(memory_entries_fts, rowid, content)
    VALUES('delete', old.id, old.content);
  INSERT INTO memory_entries_fts(rowid, content) VALUES (new.id, new.content);
END;
"#;

/// 幂等 schema 升级(B2 分层注入):为 memory_entries 补 pinned 列(缺失才 ALTER,
/// 已存在跳过)。列追加在表尾,与新版 CREATE_TABLES 建出的 schema normalize 后一致。
/// memory_entries 表不存在时零列返回直接跳过(建表由 CREATE_TABLES 负责)。
pub fn ensure_memory_entries_pinned_column(conn: &Connection) -> Result<(), String> {
    let mut existing: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("PRAGMA table_info(memory_entries)")
            .map_err(|e| format!("读取 memory_entries 列失败: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("遍历 memory_entries 列失败: {e}"))?;
        for name in rows.flatten() {
            existing.push(name.to_lowercase());
        }
    }
    if existing.is_empty() || existing.iter().any(|c| c == "pinned") {
        return Ok(());
    }
    conn.execute(
        "ALTER TABLE memory_entries ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
        [],
    )
    .map_err(|e| format!("为 memory_entries 补 pinned 列失败: {e}"))?;
    Ok(())
}

/// 幂等回填(B1 检索底座):FTS5 外部内容表建好后执行一次 rebuild,把旧库已有记忆
/// 灌进索引;backfill_meta 记标记避免每次启动重跑(rebuild 是 O(全表),不能进热启动路径)。
/// 新建库(空表)rebuild 代价可忽略,同样只做一次。
pub fn ensure_memory_entries_fts_backfill(conn: &Connection) -> Result<(), String> {
    const KEY: &str = "memory_fts_rebuilt";
    let done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM backfill_meta WHERE key = ?1)",
            [KEY],
            |row| row.get::<_, i64>(0),
        )
        .map(|v| v == 1)
        .unwrap_or(false);
    if done {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO memory_entries_fts(memory_entries_fts) VALUES('rebuild')",
        [],
    )
    .map_err(|e| format!("记忆全文索引回填失败: {e}"))?;
    conn.execute(
        "INSERT OR REPLACE INTO backfill_meta (key, value) VALUES (?1, ?2)",
        rusqlite::params![KEY, "1"],
    )
    .map_err(|e| format!("写入记忆索引回填标记失败: {e}"))?;
    Ok(())
}
/// 幂等回填(2026-09-17 P-11):为已存在的角色行计算 `derived_json`。
///
/// 与 `ensure_characters_derived_json_column` 配套:加列让旧库有该列(既有行取默认 `'{}'`),
/// 本函数把 `'{}'` 的行逐行补齐。`backfill_meta` 记标记,只做一次。
///
/// **必须事务外执行**(`models/db/mod.rs` 的调用点已按此约定):逐行读 data_raw + 解析 +
/// 回写,大库下是一次长写,放进升级事务会把 WAL 撑大(与 FTS rebuild 同理)。
///
/// 定位是**性能回填而非正确性回填**:中途失败、漏掉某些行都不影响正确性——列表读取侧在
/// 列为空/非法时回退解析 data_raw。故此处失败只留痕、不阻断启动。
pub fn ensure_characters_derived_backfill(conn: &Connection) -> Result<(), String> {
    const KEY: &str = "characters_derived_backfilled";
    let done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM backfill_meta WHERE key = ?1)",
            [KEY],
            |row| row.get::<_, i64>(0),
        )
        .map(|v| v == 1)
        .unwrap_or(false);
    if done {
        return Ok(());
    }
    // 收集待回填行的 (id, data_raw):先读完再写,避免在遍历游标上同时执行 UPDATE
    let mut pending: Vec<(String, String)> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, data_raw FROM characters WHERE derived_json = '{}'")
            .map_err(|e| format!("读取待回填角色失败: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| format!("遍历待回填角色失败: {e}"))?;
        for r in rows.flatten() {
            pending.push(r);
        }
    }
    for (id, raw) in &pending {
        // data_raw 非法 JSON:保持 '{}'(读取侧会回退解析,且此处无法算出派生值)
        let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
            continue;
        };
        let derived = crate::parsing::character_derived::compute_derived_json(&value);
        conn.execute(
            "UPDATE characters SET derived_json = ?1 WHERE id = ?2",
            rusqlite::params![derived, id],
        )
        .map_err(|e| format!("回填角色 {id} 派生列失败: {e}"))?;
    }
    conn.execute(
        "INSERT OR REPLACE INTO backfill_meta (key, value) VALUES (?1, ?2)",
        rusqlite::params![KEY, "1"],
    )
    .map_err(|e| format!("写入角色派生列回填标记失败: {e}"))?;
    Ok(())
}

/// 为现有会话列表补建索引。
/// 与 `schema.rs` 的同名 `CREATE INDEX IF NOT EXISTS` 保持一致——新增/改动索引时
/// **两处都要改**(迁移元测试 `tests/schema_migration_meta.rs` 会逐表比对索引集合把关)。
const PERF_INDEX_DDL: &str = "
CREATE INDEX IF NOT EXISTS idx_sessions_character ON sessions(character_id, updated_at DESC);
";

/// 幂等 schema 升级(批次 3):旧库补建会话列表查询索引。
pub fn ensure_perf_indexes(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(PERF_INDEX_DDL)
        .map_err(|e| format!("创建性能索引失败: {e}"))?;
    Ok(())
}

/// 幂等 schema 升级(审查修复批 D,2026-10-16):undo_snapshots 补
/// `seq`/`call_id`/`run_id` 三列 + `(session_id, seq)` 排序索引。
///
/// - `seq`:恢复语义「回到所选时点」需要确定顺序——毫秒时间戳同毫秒会并列,
///   不能用它界定「目标及其后续」。旧行按 `rowid` 回填(= 插入顺序 = 当时的
///   真实执行顺序,零信息损失);新写入在写锁内 `max+1` 分配。
/// - `call_id`/`run_id`:产生快照的工具调用身份。**可空不回填**——旧行没有身份,
///   不伪造一一对应(前端对无身份的工具卡禁用回退按钮并给原因)。
/// - 列追加在表尾,与新版 CREATE_TABLES 建出的 schema normalize 后一致。
///   排序索引 **只在本函数创建**(刻意不放进建表批):建表批先于 ensure 执行,对旧库
///   引用新列的索引会直接失败(「no such column: seq」,2026-10-16 批 D 实测抓出);
///   放这里则 fresh 与升级两路径同函数同结果(迁移元测试逐表比对索引集合把关)。
pub fn ensure_undo_snapshots_restore_columns(conn: &Connection) -> Result<(), String> {
    // 先探表:不存在(极旧快照/手工建库)直接跳过,交建表批负责(与 add_column_if_missing 同口径)
    let mut existing: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("PRAGMA table_info(undo_snapshots)")
            .map_err(|e| format!("读取 undo_snapshots 列失败: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("遍历 undo_snapshots 列失败: {e}"))?;
        for name in rows.flatten() {
            existing.push(name.to_lowercase());
        }
    }
    if existing.is_empty() {
        return Ok(());
    }
    add_column_if_missing(conn, "undo_snapshots", "seq", "INTEGER")?;
    add_column_if_missing(conn, "undo_snapshots", "call_id", "TEXT")?;
    add_column_if_missing(conn, "undo_snapshots", "run_id", "TEXT")?;
    // 每次升级都回填 NULL seq,而不是只在「首次补列」时做:用户退回旧版 exe
    // (不认识 seq 列)写入的新行会是 NULL,再升级时 had_seq 已为真——只做一次
    // 回填会让这些行永久 NULL,`COALESCE(seq,rowid)` 把两个 id 域混在一起排序。
    // UPDATE 带 `WHERE seq IS NULL`,已回填的行不重写;空表/全非空时是零行更新。
    conn.execute(
        "UPDATE undo_snapshots SET seq = rowid WHERE seq IS NULL",
        [],
    )
    .map_err(|e| format!("回填 undo_snapshots.seq 失败: {e}"))?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_undo_snapshots_session_seq \
         ON undo_snapshots(session_id, seq)",
        [],
    )
    .map_err(|e| format!("创建 undo_snapshots 排序索引失败: {e}"))?;
    Ok(())
}

/// 幂等 schema 升级(审查修复批 D-1,2026-10-16):tool_calls 补 `snapshot_id` 列。
/// **可空不回填**——旧调用行没有快照身份,不伪造;历史重载的新行按此列精确绑定
/// 「回退到此处」按钮(批 D-1 起由引擎在工具成功时写入)。
pub fn ensure_tool_calls_snapshot_id_column(conn: &Connection) -> Result<(), String> {
    add_column_if_missing(conn, "tool_calls", "snapshot_id", "TEXT")
}
