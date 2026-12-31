// 数据迁移模块(目录化拆分,纯代码移动,逻辑不变):
// 代际: L1(老层·稳 / Anchored Core)——兼容契约的**载体内**。
// 判据: 决定「老层经验」能否跨版本延续(幂等 DDL 升级、双库合并、快照备份);
//       零 `crate::` 出边,是纯基石模块。
// 纪律: 所有升级必须**幂等**(探测后补列/补表),失败返回 Err 不 panic。
// 详见 docs/契约-架构与数据.md §2.2。
//   backup.rs   数据库快照备份(SQLite Online Backup API,含未 checkpoint 的 WAL)
//   merge.rs    双库合并:schema 一致性比对、按外键依赖序逐表合并、文件树/JSON 配置合并、合并后校验
//   ddl.rs      幂等 DDL 升级:新增表 DDL 常量与 ensure_* 补列/补表函数
mod backup;
mod conflict;
mod ddl;
mod merge;

pub use backup::{snapshot_before_upgrade, snapshot_database};
pub use ddl::{
    ensure_characters_derived_backfill, ensure_characters_derived_json_column,
    ensure_llm_requests_usage_columns, ensure_memory_entries_fts_backfill,
    ensure_memory_entries_pinned_column, ensure_perf_indexes, ensure_tool_calls_snapshot_id_column,
    ensure_undo_snapshots_restore_columns,
};
pub use merge::{merge_data_dirs, MergeReport, TableReport};

const DATABASE_FILE: &str = "kedai.db";
const SKIPPED_SIDECARS: [&str; 2] = ["kedai.db-wal", "kedai.db-shm"];

pub const SCRIPT_TRUST_PREFIX: &str = "script-trust-v1:";

/// 只为本次真实写入的卡换代。和角色变更共用事务，失败时不能留下半套授权。
/// 老库没有代次记录，原地升级时仍沿用该角色原有的脚本授权。
pub fn reset_imported_script_trust(
    conn: &rusqlite::Connection,
    character_ids: &[String],
) -> Result<(), String> {
    if character_ids.is_empty() {
        return Ok(());
    }
    if conn.is_autocommit() {
        return Err("重置导入角色的脚本授权需要资料事务".into());
    }
    // 双库合并可在首次启动之前执行，早期快照尚无这两张表。
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS main.backfill_meta (
        key TEXT PRIMARY KEY, value TEXT NOT NULL
    );",
    )
    .map_err(|e| format!("准备脚本授权代次失败: {e}"))?;
    let has_grants: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='table' AND name='script_authorizations' COLLATE NOCASE)",
        [], |row| row.get(0)
    ).map_err(|e| format!("检查本地脚本授权失败: {e}"))?;
    let mut revoke = has_grants
        .then(|| conn.prepare("DELETE FROM main.script_authorizations WHERE character_id=?1"))
        .transpose()
        .map_err(|e| format!("准备撤销脚本授权失败: {e}"))?;
    let mut next = conn
        .prepare("INSERT OR REPLACE INTO main.backfill_meta(key,value) VALUES (?1,?2)")
        .map_err(|e| format!("准备更新脚本授权代次失败: {e}"))?;
    for id in character_ids {
        if let Some(stmt) = &mut revoke {
            stmt.execute([id])
                .map_err(|e| format!("撤销旧脚本授权失败: {e}"))?;
        }
        next.execute([
            format!("{SCRIPT_TRUST_PREFIX}{id}"),
            uuid::Uuid::new_v4().to_string(),
        ])
        .map_err(|e| format!("更新脚本授权代次失败: {e}"))?;
    }
    Ok(())
}

// 供测试经 `use super::*` 取名的内部符号与原文件顶层 import,集中在此保持测试零改动。
#[cfg(test)]
use {
    merge::{normalize_sql, table_columns},
    rusqlite::Connection,
    std::path::Path,
};

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
