// 回退快照服务(批次 6.1「undo」,L3):写工具执行前取逆操作负载落 undo_snapshots 表,
// 供「回退到此处」按快照逆序恢复。覆盖范围仅工具写入:
// 两段式生命周期(快照点在 tools/registry.rs run_tool,所有工具执行唯一收口):
//   执行前 snapshot_before 取旧状态(内存暂存,不落库)→ 原执行 →
//   成功 commit(补记 inserted id 等执行后信息并落库)/ 失败 discard(直接丢弃)。
// 依赖注入:与 SessionService 共用同一 Arc<Db>(db 连接池不在 ToolDeps 上,
// 直接持有同源句柄最小侵入);经 ToolRegistry::set_undo(OnceLock)注入注册表,
// run_tool 收口读取;API 经 AppState.undo 访问。未注入(单元测试)时不产快照,
// 行为与旧版一致。
use crate::models::db::{now_iso, Db};
use crate::models::types::ToolContext;
use crate::services::memory_service::MemoryService;
use crate::services::session_service::SessionService;
use crate::services::settings_service::RuntimeSettings;
use crate::services::world_book_service::WorldBookService;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// 纳入回退快照的写工具名单(其余工具不产生快照)
const WRITE_TOOLS: [&str; 4] = [
    "apply_patch",
    "update_variables",
    "memory_write",
    "worldbook_update",
];

pub(super) const MAX_SNAPSHOT_CONTENT_BYTES: usize = 256 * 1024;

/// 每个会话保留的快照条数上限(3.8:undo_snapshots 原本只增不减)。
/// 取 200 而非 2000:回退是交互操作,超过 200 步的撤销深度实际不可用,
/// 而单条 payload 上限 256KB,200 条 ≈ 50MB 属可接受的单会话占用。
const UNDO_SNAPSHOTS_KEEP_PER_SESSION: i64 = 200;

/// 恢复被同会话生成占位拒绝时的固定文案(API 层据此映射 409;codex 复审 P1-1)。
pub const RESTORE_BUSY_MESSAGE: &str = "该会话正在生成中,请先停止生成再回退";

/// 列表项(不含 payload,供 GET /api/chat/sessions/{id}/undo 输出)
#[derive(Debug, Clone, Serialize)]
pub struct UndoSnapshotInfo {
    pub id: String,
    pub tool_name: String,
    pub label: String,
    pub anchor_message_id: Option<i64>,
    pub created_at: String,
    /// 产生快照的工具调用 call_id(批 D-1,可空:旧行与身份缺失为 NULL)。
    /// 供前端把快照与工具卡做可匹配核对,不伪造对应关系。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

/// 产生快照的工具调用身份(批 D-1):由引擎执行侧(run_id/call_id 的源头)传入,
/// 随快照落库,供「回退到此处」按调用精确绑定与审计关联。
#[derive(Debug, Clone)]
pub struct ToolCallIdentity {
    pub run_id: String,
    pub call_id: String,
}

/// 回退成功回执(批 D-2):目标快照的中文 label + 实际恢复的快照条数
/// (含目标本身;>1 表示同一批一并撤销了其后的操作)。
#[derive(Debug, Clone, Serialize)]
pub struct RestoreReceipt {
    pub label: String,
    pub restored_count: usize,
}

pub struct UndoService {
    db: Arc<Db>,
    sessions: Arc<SessionService>,
    memory: Arc<MemoryService>,
    /// 运行期设置(读 undo_enabled;全局开关,非双模式覆盖字段,故直接读基础值)
    settings: Arc<Mutex<RuntimeSettings>>,
    /// 世界书服务(懒注入;worldbook_update 回退恢复正文时同步触发 write_hook)
    world_books: OnceLock<Arc<WorldBookService>>,
    /// 恢复期互斥(批 D-2):串行化并发/重复的 restore 请求
    restore_gate: Mutex<()>,
    /// 每会话「生成/恢复」协调锁(同会话生成与 restore 双侧 try-lock 互斥)
    session_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// 执行前暂存的快照(未落库);commit/discard 两段式收口
pub struct SnapshotStager {
    service: Arc<UndoService>,
    /// 快照 id **前移**到执行前生成(批 D-1):执行成功后以此 id 落库并把同一 id
    /// 回传给引擎(SSE 工具结果元数据/tool_calls 绑定列),三方(快照/工具卡/绑定)
    /// 用同一 id,前端不再凭工具名与锚点猜测。
    id: String,
    session_id: String,
    tool_name: String,
    label: String,
    anchor_message_id: Option<i64>,
    /// 工具调用身份(批 D-1;无身份的调用路径为 None)
    call: Option<ToolCallIdentity>,
    payload: Value,
}

impl SnapshotStager {
    /// 执行成功:补记执行后信息(write 气泡的 message_id、memory_write 的插入 id)
    /// 并落库。返回落库成功的快照 id(引擎用于绑定工具调用);落库失败只记日志
    /// 不上抛——快照是增强能力,不影响主流程。
    pub fn commit(self, tool_output: &str) -> Option<String> {
        let service = self.service.clone();
        service.commit_staged(self, tool_output)
    }

    /// 执行失败:快照随本次执行一并丢弃(两段式:未执行的写入不需要逆操作)
    pub fn discard(self) {}
}

impl UndoService {
    pub fn new(
        db: Arc<Db>,
        sessions: Arc<SessionService>,
        memory: Arc<MemoryService>,
        settings: Arc<Mutex<RuntimeSettings>>,
    ) -> Self {
        UndoService {
            db,
            sessions,
            memory,
            settings,
            world_books: OnceLock::new(),
            restore_gate: Mutex::new(()),
            session_locks: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_world_books(&self, wb: Arc<WorldBookService>) {
        let _ = self.world_books.set(wb);
    }

    /// 取(或惰性创建)某会话的「生成/恢复」协调锁(codex 复审 P1-1)。
    /// 生成侧在异步任务内 `try_lock_owned`(常态瞬时获得;restore 持锁期间失败并
    /// 以可见错误结束本次流);restore 侧在阻塞上下文 `try_lock`(生成进行中即
    /// 失败,返回 [`RESTORE_BUSY_MESSAGE`])。双侧都是 try 语义,不排队、不等待。
    pub fn session_lock(&self, session_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.session_locks.lock().unwrap_or_else(|e| e.into_inner());
        // 机会性回收(codex 复审二轮 P2):条目只随时间增长——超过阈值时清掉「仅剩
        // map 自己持有(strong_count==1)」的条目;被生成/恢复持有的锁 strong_count≥2,
        // 不会被误清。回收不影响功能:同 id 再取即新建。
        if map.len() > 64 {
            map.retain(|_, l| Arc::strong_count(l) > 1);
        }
        map.entry(session_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    /// 全局开关(锁中毒恢复取值,不 panic;只读取立即释放,不跨 .await)
    fn enabled(&self) -> bool {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .undo_enabled
    }

    /// 快照时该会话 max(messages.id)(无消息为 NULL)
    fn max_message_id(&self, session_id: &str) -> Option<i64> {
        let conn = self.db.read().ok()?;
        conn.query_row(
            "SELECT MAX(id) FROM messages WHERE session_id = ?1",
            params![session_id],
            |row| row.get::<_, Option<i64>>(0),
        )
        .ok()
        .flatten()
    }

    /// run_tool 收口调用:写工具且开关开启时取执行前快照;构建失败(参数不合法等,
    /// 工具执行本身也会报错)返回 None——快照 best-effort,绝不挡工具执行。
    /// `identity`:产生本次调用的 run_id/call_id(批 D-1;无身份路径传 None)。
    pub fn snapshot_before(
        self: &Arc<Self>,
        tool_name: &str,
        args: &Value,
        ctx: &ToolContext,
        identity: Option<&ToolCallIdentity>,
    ) -> Option<SnapshotStager> {
        if !WRITE_TOOLS.contains(&tool_name) || !self.enabled() {
            return None;
        }
        if self.sessions.get(&ctx.session_id)?.character_id != ctx.character_id {
            return None;
        }
        let (payload, label) = self.build_payload(tool_name, args, ctx)?;
        let anchor_message_id = self.max_message_id(&ctx.session_id);
        Some(SnapshotStager {
            service: self.clone(),
            id: uuid::Uuid::new_v4().to_string(),
            session_id: ctx.session_id.clone(),
            tool_name: tool_name.to_string(),
            label,
            anchor_message_id,
            call: identity.cloned(),
            payload,
        })
    }

    /// 按工具构建逆操作负载(只读旧状态,不做任何修改);返回 (payload, 中文 label)
    fn build_payload(
        &self,
        tool_name: &str,
        args: &Value,
        ctx: &ToolContext,
    ) -> Option<(Value, String)> {
        match tool_name {
            "apply_patch" | "update_variables" => {
                // 逆操作 = 整树写回(save_assistant_vars);原状态无记录时 before 为空树。
                // 读失败返回 None(不产快照):把读失败退化成空树会让回退把整棵树写空。
                let before = self
                    .sessions
                    .try_load_assistant_vars(&ctx.session_id)
                    .ok()?
                    .to_json();
                Some((
                    json!({ "kind": "vars", "before": before }),
                    "更新变量树".to_string(),
                ))
            }
            "memory_write" => {
                let fact = args.get("fact").and_then(|v| v.as_str())?.trim();
                if fact.is_empty() {
                    return None;
                }
                let label = format!("写入记忆:{}", truncate_chars(fact, 20));
                Some((
                    json!({ "kind": "memory_insert", "inserted_id": Value::Null }),
                    label,
                ))
            }
            "worldbook_update" => undo_worldbook::build_payload(args),
            _ => None,
        }
    }

    /// 两段式第二段:补记执行后信息并以**执行前生成好的 id** 落库;失败只记日志。
    /// 返回落库成功的快照 id(供引擎绑定工具调用;失败/丢弃为 None)。
    fn commit_staged(&self, stager: SnapshotStager, tool_output: &str) -> Option<String> {
        let SnapshotStager {
            id,
            session_id,
            tool_name,
            mut label,
            anchor_message_id,
            call,
            mut payload,
            ..
        } = stager;
        let kind = payload
            .get("kind")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        match kind.as_deref() {
            Some("memory_insert") => {
                let out: Value = match serde_json::from_str(tool_output) {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!(session_id, error = %e, "回退快照丢弃:memory_write 输出非法");
                        return None;
                    }
                };
                if out.get("created").and_then(|v| v.as_bool()) != Some(true) {
                    return None;
                }
                let Some(inserted) = out.get("id").and_then(|v| v.as_i64()) else {
                    tracing::warn!(session_id, "回退快照丢弃:memory_write 输出缺记忆 id");
                    return None;
                };
                payload["inserted_id"] = json!(inserted);
            }
            Some("worldbook_update")
                if !undo_worldbook::finalize_payload(&mut payload, &mut label, tool_output) =>
            {
                return None;
            }
            _ => {}
        }
        let (call_id, run_id) = match &call {
            Some(c) => (Some(c.call_id.clone()), Some(c.run_id.clone())),
            None => (None, None),
        };
        let payload_str = payload.to_string();
        // 写锁 + 事务:seq 分配(全局 max+1)与插入原子完成——单写连接串行,无并发面,
        // 事务补一层「中途失败不留半行」的完整性。
        let mut conn = self.db.write();
        let result = (|| -> Result<(), String> {
            let tx = conn
                .transaction()
                .map_err(|e| format!("开启快照写事务失败: {e}"))?;
            let seq: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(seq), 0) + 1 FROM undo_snapshots",
                    [],
                    |row| row.get(0),
                )
                .map_err(|e| format!("分配快照序号失败: {e}"))?;
            tx.execute(
                "INSERT INTO undo_snapshots (id, session_id, anchor_message_id, tool_name, label, payload, created_at, seq, call_id, run_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    session_id,
                    anchor_message_id,
                    tool_name,
                    label,
                    payload_str,
                    now_iso(),
                    seq,
                    call_id,
                    run_id
                ],
            )
            .map_err(|e| format!("写入回退快照失败: {e}"))?;
            // 保留策略(3.8:undo_snapshots 原本只增不减):按会话保留最近 N 条。
            // 失败只告警不阻断——快照已写入,裁剪失败只意味着多留旧行。
            if let Err(e) = tx.execute(
                "DELETE FROM undo_snapshots WHERE session_id = ?1 AND id NOT IN (
                   SELECT id FROM undo_snapshots WHERE session_id = ?1
                   ORDER BY COALESCE(seq, rowid) DESC LIMIT ?2
                 )",
                params![session_id, UNDO_SNAPSHOTS_KEEP_PER_SESSION],
            ) {
                tracing::warn!(op = "undo_snapshots prune", error = %e, "回退快照保留策略清理失败");
            }
            tx.commit()
                .map_err(|e| format!("提交快照写事务失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => Some(id),
            Err(e) => {
                tracing::warn!(error = e, "回退快照落库失败(不影响工具执行结果)");
                None
            }
        }
    }

    /// 会话快照列表(新→旧;不含 payload)。排序以 `seq` 为准(批 D-2:
    /// 毫秒时间戳同毫秒并列,不能再作排序/界定依据;旧行已按 rowid 回填 seq)。
    pub fn list(&self, session_id: &str) -> Vec<UndoSnapshotInfo> {
        let Ok(conn) = self.db.read() else {
            return Vec::new();
        };
        let mut stmt = match conn.prepare(
            "SELECT id, tool_name, label, anchor_message_id, created_at, call_id
             FROM undo_snapshots WHERE session_id = ?1
             ORDER BY COALESCE(seq, rowid) DESC",
        ) {
            Ok(s) => s,
            Err(e) => {
                return super::log_query_failure("回退快照列表 prepare", e);
            }
        };
        let rows = stmt.query_map(params![session_id], |row| {
            Ok(UndoSnapshotInfo {
                id: row.get(0)?,
                tool_name: row.get(1)?,
                label: row.get(2)?,
                anchor_message_id: row.get(3)?,
                created_at: row.get(4)?,
                call_id: row.get(5)?,
            })
        });
        match rows {
            Ok(r) => r.filter_map(|x| x.ok()).collect(),
            Err(e) => super::log_query_failure("回退快照列表 query_map", e),
        }
    }

    /// 快照所属会话 id(供 API 层做「生成进行中不可回退」前置判定)。
    pub fn session_of(&self, id: &str) -> Option<String> {
        let conn = self.db.read().ok()?;
        conn.query_row(
            "SELECT session_id FROM undo_snapshots WHERE id = ?1",
            params![id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    }
}

#[path = "undo_service_restore.rs"]
mod restore;

/// 中文 label 辅助:按字符数截断(避免超长标题或记忆撑爆列表展示)
pub(super) fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

#[path = "undo_worldbook.rs"]
mod undo_worldbook;

#[cfg(test)]
#[path = "undo_service_tests.rs"]
mod tests;
