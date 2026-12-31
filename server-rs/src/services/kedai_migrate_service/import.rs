// Kedai 整库迁入执行器（公共列交集合并、增量/覆盖与资源复制）。
use super::source::table_exists;
use super::{
    KedaiImportOptions, KedaiImportReport, StagedKedaiSource, ASSET_DIRS, AUDIT_LOG_TABLES,
    CONFIG_FILES, ENTITY_TABLES, SESSION_LOG_TABLES,
};
use crate::config::AppConfig;
use crate::migration::snapshot_database;
use crate::models::db::Db;
use rusqlite::Connection;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

// 旧版子任务引用会话。覆盖导入暂时关闭外键，必须在清空前排除新增悬空引用。
fn verify_archive_links(conn: &Connection) -> Result<(), String> {
    if !table_exists(conn, "main", "agent_subtasks") {
        return Ok(());
    }
    let linked: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_list('agent_subtasks', 'main')
            WHERE [table]='sessions' AND [from]='session_id')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("检查历史关联失败: {e}"))?;
    if !linked {
        return Ok(());
    }
    let condition = if table_exists(conn, "src", "sessions") {
        "WHERE NOT EXISTS (SELECT 1 FROM src.sessions replacement WHERE replacement.id=live.id)"
    } else {
        ""
    };
    let invalid: bool = conn
        .query_row(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM main.agent_subtasks records
            JOIN main.sessions live ON live.id=records.session_id {condition})"
            ),
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("核对历史会话失败: {e}"))?;
    if invalid {
        return Err("覆盖会使历史记录失去关联，已保留已有资料。请改用合并导入。".into());
    }
    Ok(())
}

fn table_columns(conn: &Connection, schema: &str, table: &str) -> Vec<String> {
    let sql = format!("PRAGMA {schema}.table_info(\"{table}\")");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) else {
        return Vec::new();
    };
    rows.flatten().collect()
}

fn common_columns(conn: &Connection, table: &str) -> Vec<String> {
    if !table_exists(conn, "main", table) || !table_exists(conn, "src", table) {
        return Vec::new();
    }
    let main_cols = table_columns(conn, "main", table);
    let src_set: HashSet<String> = table_columns(conn, "src", table).into_iter().collect();
    main_cols
        .into_iter()
        .filter(|c| src_set.contains(c))
        .collect()
}

fn quote_cols(cols: &[String]) -> String {
    cols.iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

fn query_string_set(conn: &Connection, sql: &str) -> HashSet<String> {
    let Ok(mut stmt) = conn.prepare(sql) else {
        return HashSet::new();
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
        return HashSet::new();
    };
    rows.flatten().collect()
}

fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    overwrite: bool,
    copied: &mut usize,
) -> Result<(), String> {
    if !src.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dst).map_err(|e| format!("创建目录 {} 失败: {e}", dst.display()))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取目录 {} 失败: {e}", src.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target, overwrite, copied)?;
        } else if p.is_file() {
            if !overwrite && target.exists() {
                continue;
            }
            fs::copy(&p, &target).map_err(|e| format!("复制文件 {} 失败: {e}", p.display()))?;
            *copied += 1;
        }
    }
    Ok(())
}

fn snapshot_before_import(root: &Path) -> Result<String, String> {
    let dir = root.join("backups");
    for item in [&dir, &root.join("kedai.db")] {
        if item.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
            return Err("数据库或备份目录是符号链接，已停止导入。".into());
        }
    }
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let dst = dir.join(format!("pre-kedai-import-{ts}-{}.db", uuid::Uuid::new_v4()));
    let attempt = (|| {
        snapshot_database(&root.join("kedai.db"), &dst)?;
        let check: String =
            Connection::open_with_flags(&dst, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .and_then(|db| db.query_row("PRAGMA quick_check", [], |r| r.get(0)))
                .map_err(|e| e.to_string())?;
        if check != "ok" {
            return Err("快照完整性校验失败".to_string());
        }
        Ok(dst.to_string_lossy().into_owned())
    })();
    attempt.map_err(|e| {
        let _ = fs::remove_file(dst);
        format!("写前备份失败，已停止导入：{e}")
    })
}

/// 执行原生 Kedai 整库迁入（写前自动快照备份，事务化合并/覆盖全部业务表 + 累计用量 + 配置/媒体文件）
pub fn execute_kedai_import(
    source: &StagedKedaiSource,
    db: &Db,
    config: &AppConfig,
    options: &KedaiImportOptions,
) -> Result<KedaiImportReport, String> {
    let is_replace = options.mode.eq_ignore_ascii_case("replace");
    let mode_label = if is_replace { "replace" } else { "merge" };
    let mut warnings = Vec::new();

    super::source::verify_sqlite_file(&source.db_path)?;
    if is_replace {
        let incoming = Connection::open_with_flags(
            &source.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| "无法读取来源资料库，请核对后重试。")?;
        for (table, fields) in [
            ("characters", &["id"][..]),
            ("sessions", &["id", "character_id"][..]),
            ("messages", &["id", "session_id"][..]),
        ] {
            let cols = table_columns(&incoming, "main", table);
            if !table_exists(&incoming, "main", table)
                || !fields
                    .iter()
                    .all(|field| cols.iter().any(|col| col == field))
            {
                return Err(
                    "来源库缺少完整的角色、会话或消息编号，不能覆盖现有资料。请改用合并导入。"
                        .into(),
                );
            }
        }
    }
    // 快照与事务共用同一写锁，保证并发导入的备份各自还原到对应操作之前。
    let mut tables_imported = 0usize;
    let mut rows_imported = 0usize;
    let mut script_authorization_reset_ids = Vec::new();
    let conn = db.write();
    let backup_path = Some(snapshot_before_import(&config.data_dir)?);
    let (gp_after, gc_after, gt_after) = {
        let src_path_str = source.db_path.to_string_lossy().to_string();
        conn.execute("ATTACH DATABASE ?1 AS src", [&src_path_str])
            .map_err(|e| format!("挂载源数据库失败: {e}"))?;

        let tx_res: Result<(i64, i64, i64), String> = (|| {
            conn.execute_batch("PRAGMA foreign_keys = OFF; BEGIN IMMEDIATE;")
                .map_err(|e| format!("开启迁入事务失败: {e}"))?;

            let existing_sessions: HashSet<String> = if is_replace {
                HashSet::new()
            } else {
                query_string_set(&conn, "SELECT id FROM main.sessions")
            };

            if is_replace {
                verify_archive_links(&conn)?;
                // 清空全部可替换业务表与日志表（保留 backfill_meta）
                for &tbl in ENTITY_TABLES
                    .iter()
                    .chain(SESSION_LOG_TABLES.iter())
                    .chain(AUDIT_LOG_TABLES.iter())
                {
                    if table_exists(&conn, "main", tbl) {
                        conn.execute(&format!("DELETE FROM main.\"{tbl}\""), [])
                            .map_err(|e| format!("清空目标表 {tbl} 失败: {e}"))?;
                    }
                }
                if options.include_usage && table_exists(&conn, "main", "session_usage") {
                    conn.execute("DELETE FROM main.session_usage", [])
                        .map_err(|e| format!("清空会话用量失败: {e}"))?;
                }
            }

            // 2a. 具稳定主键的实体表
            let verb = if is_replace {
                "INSERT OR REPLACE"
            } else {
                "INSERT OR IGNORE"
            };
            for &tbl in ENTITY_TABLES {
                let cols = common_columns(&conn, tbl);
                if cols.is_empty() {
                    continue;
                }
                let col_list = quote_cols(&cols);
                let sql = format!(
                    "{verb} INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                );
                let n = if tbl == "characters" {
                    // RETURNING 只返回真实写入行；OR IGNORE 的旧角色继续使用原授权。
                    script_authorization_reset_ids = conn
                        .prepare(&format!("{sql} RETURNING id"))
                        .and_then(|mut stmt| {
                            stmt.query_map([], |row| row.get::<_, String>(0))?
                                .collect::<rusqlite::Result<Vec<_>>>()
                        })
                        .map_err(|e| format!("迁入角色表失败: {e}"))?;
                    crate::migration::reset_imported_script_trust(
                        &conn,
                        &script_authorization_reset_ids,
                    )?;
                    script_authorization_reset_ids.len()
                } else {
                    conn.execute(&sql, [])
                        .map_err(|e| format!("迁入表 {tbl} 失败: {e}"))?
                };
                if n > 0 {
                    tables_imported += 1;
                    rows_imported += n;
                }
            }

            // 2b. 会话自增日志表（messages / llm_requests / tool_calls）
            for &tbl in SESSION_LOG_TABLES {
                if tbl == "llm_requests" && !options.include_usage {
                    continue;
                }
                let mut cols = common_columns(&conn, tbl);
                if cols.is_empty() {
                    continue;
                }
                if is_replace {
                    let col_list = quote_cols(&cols);
                    let sql = format!(
                        "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                    );
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("覆盖迁入 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                } else {
                    // 合并模式：仅导入「原本不存在的新会话」下的消息/请求，避免老会话消息翻倍；
                    // 去掉自增 id 列让目标库自动分配不冲突。
                    let has_sid = cols.iter().any(|c| c == "session_id");
                    cols.retain(|c| c != "id");
                    if cols.is_empty() {
                        continue;
                    }
                    let col_list = quote_cols(&cols);
                    let sql = if has_sid && !existing_sessions.is_empty() {
                        // 用 NOT IN 排除目标库原本已有的会话（新会话刚通过 ENTITY_TABLES 插入）
                        let placeholders: Vec<String> = existing_sessions
                            .iter()
                            .map(|s| format!("'{}'", s.replace('\'', "''")))
                            .collect();
                        format!(
                            "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\" WHERE session_id NOT IN ({})",
                            placeholders.join(",")
                        )
                    } else {
                        format!(
                            "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                        )
                    };
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("合并迁入 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }
            }

            // 2c. 审计/变更记录表
            if options.include_usage {
                for &tbl in AUDIT_LOG_TABLES {
                    let mut cols = common_columns(&conn, tbl);
                    if cols.is_empty() {
                        continue;
                    }
                    if !is_replace {
                        cols.retain(|c| c != "id" && c != "seq");
                    }
                    if cols.is_empty() {
                        continue;
                    }
                    let col_list = quote_cols(&cols);
                    let sql = format!(
                        "INSERT INTO main.\"{tbl}\" ({col_list}) SELECT {col_list} FROM src.\"{tbl}\""
                    );
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("迁入审计表 {tbl} 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }
            }

            // 2d. 全局与会话累计用量
            if options.include_usage {
                // global_usage (id = 1)
                if table_exists(&conn, "src", "global_usage")
                    && table_exists(&conn, "main", "global_usage")
                {
                    let (sp, sc, st, su) = conn
                        .query_row(
                            "SELECT COALESCE(total_prompt, 0), COALESCE(total_completion, 0), COALESCE(total_tokens, 0), COALESCE(updated_at, '') FROM src.global_usage WHERE id = 1",
                            [],
                            |r| {
                                Ok((
                                    r.get::<_, i64>(0)?,
                                    r.get::<_, i64>(1)?,
                                    r.get::<_, i64>(2)?,
                                    r.get::<_, String>(3)?,
                                ))
                            },
                        )
                        .unwrap_or((0, 0, 0, String::new()));

                    if is_replace {
                        conn.execute(
                            "INSERT INTO main.global_usage (id, total_prompt, total_completion, total_tokens, updated_at) \
                             VALUES (1, ?1, ?2, ?3, ?4) \
                             ON CONFLICT(id) DO UPDATE SET total_prompt = excluded.total_prompt, \
                             total_completion = excluded.total_completion, total_tokens = excluded.total_tokens, updated_at = excluded.updated_at",
                            rusqlite::params![sp, sc, st, su],
                        )
                        .map_err(|e| format!("覆写 global_usage 失败: {e}"))?;
                    } else if sp > 0 || sc > 0 || st > 0 {
                        conn.execute(
                            "INSERT INTO main.global_usage (id, total_prompt, total_completion, total_tokens, updated_at) \
                             VALUES (1, ?1, ?2, ?3, ?4) \
                             ON CONFLICT(id) DO UPDATE SET \
                             total_prompt = main.global_usage.total_prompt + excluded.total_prompt, \
                             total_completion = main.global_usage.total_completion + excluded.total_completion, \
                             total_tokens = main.global_usage.total_tokens + excluded.total_tokens, \
                             updated_at = CASE WHEN excluded.updated_at > main.global_usage.updated_at THEN excluded.updated_at ELSE main.global_usage.updated_at END",
                            rusqlite::params![sp, sc, st, su],
                        )
                        .map_err(|e| format!("合并累加 global_usage 失败: {e}"))?;
                    }
                    tables_imported += 1;
                    rows_imported += 1;
                }

                // session_usage
                let su_cols = common_columns(&conn, "session_usage");
                if !su_cols.is_empty() {
                    let col_list = quote_cols(&su_cols);
                    let sql = if is_replace {
                        format!(
                            "INSERT OR REPLACE INTO main.session_usage ({col_list}) SELECT {col_list} FROM src.session_usage"
                        )
                    } else {
                        format!(
                            "INSERT INTO main.session_usage ({col_list}) SELECT {col_list} FROM src.session_usage WHERE 1 = 1 \
                             ON CONFLICT(session_id) DO UPDATE SET \
                             total_prompt = MAX(main.session_usage.total_prompt, excluded.total_prompt), \
                             total_completion = MAX(main.session_usage.total_completion, excluded.total_completion), \
                             total_tokens = MAX(main.session_usage.total_tokens, excluded.total_tokens)"
                        )
                    };
                    let n = conn
                        .execute(&sql, [])
                        .map_err(|e| format!("迁入 session_usage 失败: {e}"))?;
                    if n > 0 {
                        tables_imported += 1;
                        rows_imported += n;
                    }
                }
            }

            conn.execute_batch("COMMIT; PRAGMA foreign_keys = ON;")
                .map_err(|e| format!("提交迁入事务失败: {e}"))?;

            // 重建记忆 FTS 索引（确保导入的记忆立即可检索）
            if table_exists(&conn, "main", "memory_entries_fts") {
                let _ = conn.execute(
                    "INSERT INTO main.memory_entries_fts(memory_entries_fts) VALUES('rebuild')",
                    [],
                );
            }

            let totals = conn
                .query_row(
                    "SELECT COALESCE(total_prompt, 0), COALESCE(total_completion, 0), COALESCE(total_tokens, 0) FROM main.global_usage WHERE id = 1",
                    [],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
                )
                .unwrap_or((0, 0, 0));
            Ok(totals)
        })();

        if tx_res.is_err() {
            let _ = conn.execute_batch("ROLLBACK;");
            conn.execute_batch("PRAGMA foreign_keys = ON;")
                .map_err(|e| format!("恢复外键约束失败: {e}"))?;
        }
        let _ = conn.execute("DETACH DATABASE src", []);
        tx_res?
    };

    // 3. 复制配套配置文件与媒体/插件文件
    let mut configs_copied = Vec::new();
    let mut files_copied = 0usize;

    if let Some(src_data) = source.data_dir.as_deref() {
        if options.include_configs {
            for name in CONFIG_FILES {
                let src_file = src_data.join(name);
                if src_file.is_file() {
                    let dst_file = config.data_dir.join(name);
                    if is_replace || !dst_file.exists() || *name != "sync.json" {
                        if let Err(e) = fs::copy(&src_file, &dst_file) {
                            warnings.push(format!("复制配置文件 {name} 失败: {e}"));
                        } else {
                            configs_copied.push((*name).to_string());
                        }
                    }
                }
            }
        }
        if options.include_settings {
            let src_settings = src_data.join("settings.json");
            if src_settings.is_file() {
                let dst_settings = config.data_dir.join("settings.json");
                if let Err(e) = fs::copy(&src_settings, &dst_settings) {
                    warnings.push(format!("复制 settings.json 失败: {e}"));
                } else {
                    configs_copied.push("settings.json".to_string());
                }
            }
        }
        if options.include_files {
            for sub in ASSET_DIRS {
                let src_sub = src_data.join(sub);
                if !src_sub.is_dir() {
                    continue;
                }
                let dst_sub = if *sub == "images" {
                    config.images_dir.clone()
                } else if *sub == "imports" {
                    config.imports_dir.clone()
                } else {
                    config.data_dir.join(sub)
                };
                if let Err(e) =
                    copy_dir_recursive(&src_sub, &dst_sub, is_replace, &mut files_copied)
                {
                    warnings.push(e);
                }
            }
        }
    }
    // 若源为数据根布局（<root>/outputs/images），同步把图像产物搬入目标 images_dir
    if options.include_files {
        if let Some(src_root) = source.root_dir.as_deref() {
            let out_imgs = src_root.join("outputs").join("images");
            if out_imgs.is_dir() {
                if let Err(e) =
                    copy_dir_recursive(&out_imgs, &config.images_dir, is_replace, &mut files_copied)
                {
                    warnings.push(e);
                }
            }
        }
    }

    let restart_recommended = !configs_copied.is_empty();

    Ok(KedaiImportReport {
        mode: mode_label.into(),
        backup_path,
        tables_imported,
        rows_imported,
        script_authorization_reset_ids,
        global_prompt_tokens_after: gp_after,
        global_completion_tokens_after: gc_after,
        global_total_tokens_after: gt_after,
        configs_copied,
        files_copied,
        restart_recommended,
        warnings,
    })
}
