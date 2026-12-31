// 建表 SQL:与 Node 版(node:sqlite)建表完全一致,兼容现有 kedai.db(自 db.rs 迁入)

/// 数据库 schema 版本(落盘于 SQLite `PRAGMA user_version`,即数据库头的 4 字节整数,
/// 不需要额外表;方案见 docs/契约-架构与数据.md §四)。
/// 0 = 未标记的旧库(与 SQLite 默认值一致,天然区分「从未写过版本」)。
/// 写入时机在 `Db::open` 升级链**全部成功之后**;失败不抬版本,下次启动重跑补迁。
/// 语义:库内值 > 本值 = 库由更新版本的 Kedai 写入 → `Db::open` 拒绝启动(宁可明确报错)。
pub const SCHEMA_VERSION: i32 = 1;

/// 全量建表语句(IF NOT EXISTS 幂等;含索引、种子行与表级注释)
pub(super) const CREATE_TABLES: &str = r#"
CREATE TABLE IF NOT EXISTS characters (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  chara_name  TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  file_path   TEXT NOT NULL,
  avatar_path TEXT,
  data_raw    TEXT NOT NULL,
  created_at  TEXT NOT NULL,
  derived_json TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE IF NOT EXISTS sessions (
  id           TEXT PRIMARY KEY,
  character_id TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
  title        TEXT NOT NULL DEFAULT '新会话',
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL
);
-- 会话按角色列表查询(list_by_character:WHERE character_id ORDER BY updated_at DESC):
-- 此前无索引 → 全表扫描 + 排序(2026-09-13 批次 3 补;旧库经 ensure_perf_indexes 补建)
CREATE INDEX IF NOT EXISTS idx_sessions_character ON sessions(character_id, updated_at DESC);
CREATE TABLE IF NOT EXISTS messages (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  role       TEXT NOT NULL CHECK (role IN ('user','assistant','system')),
  content    TEXT NOT NULL,
  extra      TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, id);
CREATE TABLE IF NOT EXISTS agent_sessions (
  id         TEXT PRIMARY KEY,
  session_id TEXT NOT NULL UNIQUE REFERENCES sessions(id) ON DELETE CASCADE,
  state      TEXT NOT NULL,
  plan       TEXT NOT NULL DEFAULT '[]',
  steps      TEXT NOT NULL DEFAULT '[]',
  step_index INTEGER NOT NULL DEFAULT 0,
  agent_mode TEXT NOT NULL DEFAULT 'fast',
  started_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS tool_calls (
  id               TEXT PRIMARY KEY,
  agent_session_id TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE,
  name             TEXT NOT NULL,
  input            TEXT NOT NULL,
  output           TEXT NOT NULL,
  duration_ms      INTEGER NOT NULL,
  created_at       TEXT NOT NULL,
  -- 本次调用成功落库的回退快照 id(批 D-1,可空:非写工具/开关关/旧行 → NULL);
  -- 供历史重载后「回退到此处」按调用精确绑定快照(不再按工具名+锚点启发式猜测)。
  snapshot_id      TEXT
);
CREATE INDEX IF NOT EXISTS idx_tool_calls_agent ON tool_calls(agent_session_id);
CREATE TABLE IF NOT EXISTS world_books (
  id           TEXT PRIMARY KEY,
  name         TEXT NOT NULL,
  character_id TEXT REFERENCES characters(id) ON DELETE CASCADE,
  enabled      INTEGER NOT NULL DEFAULT 1,
  source       TEXT NOT NULL DEFAULT 'upload',
  entry_count  INTEGER NOT NULL DEFAULT 0,
  data_raw     TEXT NOT NULL,
  created_at   TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_world_books_character ON world_books(character_id);
CREATE TABLE IF NOT EXISTS session_vars (
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  key        TEXT NOT NULL,
  value      TEXT NOT NULL DEFAULT '',
  updated_at TEXT NOT NULL,
  PRIMARY KEY (session_id, key)
);
CREATE TABLE IF NOT EXISTS session_assistant_vars (
  session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
  data_raw   TEXT NOT NULL DEFAULT '{}',
  updated_at TEXT NOT NULL
);
-- 7 作用域变量通用表(计划二):scope=global|chat|character|preset|message|script|extension。
-- chat 作用域以 session_assistant_vars 为规范存储,本表为兼容镜像(启动幂等回填);
-- 其余作用域以本表为规范存储。message 作用域 scope_id = messages.id(字符串)。
CREATE TABLE IF NOT EXISTS scope_variables (
  scope      TEXT NOT NULL,
  scope_id   TEXT NOT NULL DEFAULT '',
  data_raw   TEXT NOT NULL DEFAULT '{}',
  updated_at TEXT NOT NULL,
  PRIMARY KEY (scope, scope_id)
);
CREATE TABLE IF NOT EXISTS quick_replies (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name       TEXT NOT NULL,
  label      TEXT NOT NULL DEFAULT '',
  content    TEXT NOT NULL DEFAULT '',
  enabled    INTEGER NOT NULL DEFAULT 1,
  position   INTEGER NOT NULL DEFAULT 0,
  sort_order INTEGER NOT NULL DEFAULT 100,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quick_replies_name ON quick_replies(name);
-- 用户脚本(ScriptTree,阶段三):scope=global 或 character。
-- 角色级脚本亦可存于角色卡 data_raw.extensions.tavern_helper(兼容 ST 卡导出),
-- 本表仅承载「非随卡导出」的全局脚本;角色级以角色卡为规范存储(见 user_script_service)。
CREATE TABLE IF NOT EXISTS user_scripts (
  id         TEXT PRIMARY KEY,
  scope      TEXT NOT NULL,
  owner_id   TEXT NOT NULL DEFAULT '',
  data_json  TEXT NOT NULL DEFAULT '[]',
  updated_at TEXT NOT NULL,
  UNIQUE (scope, owner_id)
);
CREATE INDEX IF NOT EXISTS idx_user_scripts_owner ON user_scripts(scope, owner_id);
CREATE TABLE IF NOT EXISTS session_usage (
  session_id        TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
  total_prompt      INTEGER NOT NULL DEFAULT 0,
  total_completion  INTEGER NOT NULL DEFAULT 0,
  total_tokens      INTEGER NOT NULL DEFAULT 0,
  updated_at        TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS global_usage (
  id                INTEGER PRIMARY KEY CHECK (id = 1),
  total_prompt      INTEGER NOT NULL DEFAULT 0,
  total_completion  INTEGER NOT NULL DEFAULT 0,
  total_tokens      INTEGER NOT NULL DEFAULT 0,
  updated_at        TEXT NOT NULL
);
INSERT OR IGNORE INTO global_usage (id, total_prompt, total_completion, total_tokens, updated_at)
VALUES (1, 0, 0, 0, '');
CREATE TABLE IF NOT EXISTS session_compactions (
  session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  upto_message_id INTEGER NOT NULL,
  summary         TEXT NOT NULL DEFAULT '',
  model           TEXT NOT NULL DEFAULT '',
  created_at      TEXT NOT NULL,
  PRIMARY KEY (session_id, upto_message_id)
);
CREATE INDEX IF NOT EXISTS idx_session_compactions ON session_compactions(session_id);
-- 出处只存分段范围、版本与可查消息编号。跟随本会话的压缩快照删除，不向分支或同步包复制。
CREATE TABLE IF NOT EXISTS story_sources (
  session_id TEXT NOT NULL,
  upto_message_id INTEGER NOT NULL,
  character_id TEXT NOT NULL,
  spans TEXT NOT NULL,
  undo_after INTEGER,
  PRIMARY KEY(session_id, upto_message_id),
  FOREIGN KEY(session_id, upto_message_id)
    REFERENCES session_compactions(session_id, upto_message_id) ON DELETE CASCADE
);
CREATE TRIGGER IF NOT EXISTS invalidate_story_visibility
AFTER UPDATE OF extra ON messages WHEN OLD.extra IS NOT NEW.extra
BEGIN
  DELETE FROM story_sources WHERE session_id = OLD.session_id AND upto_message_id >= OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS invalidate_story_deleted_source
AFTER DELETE ON messages
BEGIN
  DELETE FROM story_sources WHERE session_id = OLD.session_id AND upto_message_id >= OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS invalidate_story_owner
AFTER UPDATE OF character_id ON sessions WHEN OLD.character_id IS NOT NEW.character_id
BEGIN
  DELETE FROM story_sources WHERE session_id = OLD.id;
END;
-- 同一截止点的本地撤销栈不参与投影、分支和跨设备同步。删除快照时一起清理。
CREATE TABLE IF NOT EXISTS compaction_revisions (
  id INTEGER PRIMARY KEY,
  session_id TEXT NOT NULL,
  upto_message_id INTEGER NOT NULL,
  summary TEXT NOT NULL,
  model TEXT NOT NULL,
  created_at TEXT NOT NULL,
  FOREIGN KEY(session_id, upto_message_id)
    REFERENCES session_compactions(session_id, upto_message_id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_compaction_revisions ON compaction_revisions(session_id, id);
-- 原文编辑后人工校订只供核对，不允许通过回退重新注入。
CREATE TABLE IF NOT EXISTS compaction_edit_backups (
  id INTEGER PRIMARY KEY,
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  upto_message_id INTEGER NOT NULL,
  summary TEXT NOT NULL,
  model TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_compaction_backups ON compaction_edit_backups(session_id, id);
-- 与正文修改处于同一条 SQL 语句的事务内，覆盖编辑、切换版本、重生成及撤销时的直接写入。
CREATE TRIGGER IF NOT EXISTS invalidate_compactions_on_edit
AFTER UPDATE OF content, role ON messages
WHEN (OLD.content IS NOT NEW.content OR OLD.role IS NOT NEW.role)
  AND EXISTS (SELECT 1 FROM session_compactions
              WHERE session_id = OLD.session_id AND upto_message_id >= OLD.id)
BEGIN
  INSERT INTO compaction_edit_backups (session_id, upto_message_id, summary, model, created_at)
    SELECT session_id, upto_message_id, summary, model, created_at FROM compaction_revisions
      WHERE session_id = OLD.session_id AND upto_message_id >= OLD.id
        AND (model = '手动编辑' OR model LIKE '%(已编辑)')
    UNION ALL
    SELECT session_id, upto_message_id, summary, model, created_at FROM session_compactions
      WHERE session_id = OLD.session_id AND upto_message_id >= OLD.id
        AND (model = '手动编辑' OR model LIKE '%(已编辑)');
  DELETE FROM compaction_edit_backups WHERE session_id = OLD.session_id AND id NOT IN
    (SELECT id FROM compaction_edit_backups WHERE session_id = OLD.session_id ORDER BY id DESC LIMIT 20);
  DELETE FROM session_compactions WHERE session_id = OLD.session_id AND upto_message_id >= OLD.id;
END;
CREATE TABLE IF NOT EXISTS llm_requests (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  run_id      TEXT NOT NULL,
  seq         INTEGER NOT NULL,
  payload     TEXT NOT NULL,
  model       TEXT NOT NULL DEFAULT '',
  created_at  TEXT NOT NULL,
  prompt_cache_hit_tokens   INTEGER NOT NULL DEFAULT 0,
  prompt_cache_miss_tokens  INTEGER NOT NULL DEFAULT 0,
  prompt_tokens             INTEGER NOT NULL DEFAULT 0,
  completion_tokens         INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_llm_requests_session ON llm_requests(session_id, seq);
-- 契约变更历史(阶段 C):append-only 审计 + 回滚源。
-- op_kind: replace(整体替换)| remove(移除);before/after 为契约 JSON 文本或 NULL。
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
);
CREATE INDEX IF NOT EXISTS idx_contract_changelog_char ON contract_changelog(character_id, seq);
-- 契约运行态(P5):KaleidoState 落库,每会话一行(会话级唯一事实源)。
-- meta_json 为 KaleidoMeta(pending/confidence 等);revision_hash 预留(sha2 未引入,先空串)。
CREATE TABLE IF NOT EXISTS kaleido_state (
  session_id       TEXT PRIMARY KEY,
  contract_version INTEGER NOT NULL,
  stat_data        TEXT NOT NULL,
  meta_json        TEXT NOT NULL,
  revision_seq     INTEGER NOT NULL DEFAULT 0,
  revision_hash    TEXT NOT NULL DEFAULT '',
  updated_at       TEXT NOT NULL
);
-- 契约运行态变更日志(P5):append-only 领域 changelog(§7-ChangelogEntry 逐 op 落账)。
-- entry_json 为 ChangelogEntry(回填真实 seq 后序列化);revision_seq 取本会话最大 seq。
CREATE TABLE IF NOT EXISTS kaleido_changelog (
  seq        INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  turn_id    INTEGER NOT NULL,
  entry_json TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_kaleido_changelog_session ON kaleido_changelog(session_id, seq);
-- 跨会话记忆蒸馏(2026-08 落地项 2):按角色维度共享的长期记忆条目。
-- kind: distilled(LLM 蒸馏)/ tool(agent memory_write 工具写入)/ manual(手动添加);
-- selected: 是否参与注入候选(0/1);usage_count/last_usage 为衰减精选排序键。
-- character_id 不设外键:记忆须活过会话生命周期由用户显式管理(删角色不级联清记忆),
-- source_session_id 记录来源会话(可空)。
-- pinned: 分层注入的最高优先级(1 = 常驻置顶,排序键首位);旧库经 ALTER 补列。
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
-- 记忆全文检索(升级工作流 B1):FTS5 外部内容表(content='memory_entries'),
-- trigram 分词器支持中文子串匹配(<3 字符查询由服务层回退 LIKE);
-- 3 个同步 trigger 保持索引与主表一致;旧库首次建表后由 ensure_memory_entries_fts
-- 执行一次 rebuild 回填(backfill_meta 记标记,避免每次启动重跑)。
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
-- 记忆向量索引元信息(升级工作流 Phase 3):记录当前 vec0 表的维度与来源模型。
-- vec0 虚拟表的维度必须建表时确定,故不写进静态 DDL,由 memory_service 在首次
-- 写入/检索时按配置懒建;本表用于检测「换模型/换维度」并提示需要重建索引。
CREATE TABLE IF NOT EXISTS memory_vec_meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
-- 回填游标元表(2026-08 DB 并发改造):记录启动幂等回填的增量进度。
-- 当前唯一 key:message_scope_last_id(messages.id 已回填边界,含 extra='{}' 的跳过行)。
CREATE TABLE IF NOT EXISTS backfill_meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
-- 回退快照(批次 6.1「undo」):写工具(write/replace/create/update_variables/memory_write)
-- 执行前取逆操作负载落本表,供「回退到此处」恢复。payload 为 JSON 逆操作集
-- (文件原内容内嵌,单文件超 256KB 截断并标 truncated=true,restore 拒绝);
-- anchor_message_id = 快照时该会话 max(messages.id)(无消息为 NULL)。
-- 不设外键:快照生命周期独立于消息清理(truncate/删除),恢复语义由 undo_service 校验。
-- 批 D-1/D-2(2026-10-16 审查修复 03~05):seq = 持久排序字段(写锁内 max+1 分配,
-- 恢复按 seq 逆序界定「目标及其后续」,不再用毫秒时间戳——同毫秒不再误伤);
-- call_id/run_id = 产生快照的工具调用身份(可空:旧行与身份缺失场景为 NULL,不伪造)。
CREATE TABLE IF NOT EXISTS undo_snapshots (
  id                TEXT PRIMARY KEY,
  session_id        TEXT NOT NULL,
  anchor_message_id INTEGER,
  tool_name         TEXT NOT NULL,
  label             TEXT NOT NULL DEFAULT '',
  payload           TEXT NOT NULL,
  created_at        TEXT NOT NULL,
  seq               INTEGER,
  call_id           TEXT,
  run_id            TEXT
);
CREATE INDEX IF NOT EXISTS idx_undo_snapshots_session ON undo_snapshots(session_id, created_at);
-- 注意:`idx_undo_snapshots_session_seq` **不在建表批创建**——旧库的 undo_snapshots 里
-- 没有 seq 列(建表批的 CREATE INDEX 会在 ensure 补列之前执行,旧库升级直接炸
-- 「no such column: seq」);该索引由 `ensure_undo_snapshots_restore_columns` 在补列后
-- 创建(fresh 与升级两路径同函数同结果,2026-10-16 批 D 实测修复 + schema_migration_meta 把关)。

-- 角色卡脚本授权台账(2026-09-14,known-limitations L12 后端授权门)。
-- 语义:character_id → 该卡**当前被授权执行的脚本内容哈希**。
-- 哈希绑定脚本正文,卡更新脚本后旧授权自动失效(与前端 localStorage 台账同一模型)。
-- 默认无行 = 未授权 = 后端不执行该卡脚本(fail-closed);global 脚本属用户自有,不受此表约束。
CREATE TABLE IF NOT EXISTS script_authorizations (
  character_id  TEXT PRIMARY KEY,
  script_hash   TEXT NOT NULL,
  authorized_at TEXT NOT NULL
);
"#;

/// 暴露建表 SQL 供迁移一致性测试比对(旧库 ALTER 补列后应与新建表 schema normalize 一致)
pub fn create_tables_sql() -> &'static str {
    CREATE_TABLES
}
