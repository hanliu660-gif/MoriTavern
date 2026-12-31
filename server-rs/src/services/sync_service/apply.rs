// 同步快照导入（增量非破坏合并、镜像单向覆盖、回滚快照与孤立媒体清理）。
use super::bundle::{SyncBundle, SyncReport};
use super::media::merge_message_extra_json;
use super::safeguards::{effective_scope, safe_name, snapshot, FileChanges};
use super::SyncScope;
use crate::models::db::Db;
use rusqlite::{params, OptionalExtension};
use serde_json::json;
use std::path::Path;

pub fn prune_orphan_media_scoped(
    data_dir: &Path,
    images_dir: &Path,
    keep_rels: &std::collections::HashSet<String>,
    include_avatars: bool,
    include_gallery: bool,
) -> Result<usize, String> {
    let mut media = super::media::MediaChanges::default();
    let deleted = media.stage_prune(
        data_dir,
        images_dir,
        keep_rels,
        include_avatars,
        include_gallery,
    )?;
    media.commit();
    Ok(deleted)
}
pub fn prune_orphan_media(
    data_dir: &Path,
    images_dir: &Path,
    keep_rels: &std::collections::HashSet<String>,
) -> Result<usize, String> {
    prune_orphan_media_scoped(data_dir, images_dir, keep_rels, true, true)
}

fn merge_usage_and_memory_tx(
    tx: &rusqlite::Transaction<'_>,
    bundle: &SyncBundle,
    apply_usage: bool,
    apply_memory: bool,
    report: &mut SyncReport,
) -> rusqlite::Result<()> {
    if apply_usage {
        if let Some(gu) = &bundle.global_usage {
            let local_gu: Option<(i64, i64, i64, String)> = tx
                .query_row(
                    "SELECT total_prompt, total_completion, total_tokens, updated_at FROM global_usage WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let (lp, lc, lt, lu) = local_gu.unwrap_or((0, 0, 0, String::new()));
            let np = lp.max(gu.total_prompt);
            let nc = lc.max(gu.total_completion);
            let nt = lt.max(gu.total_tokens);
            let nu = if gu.updated_at > lu {
                &gu.updated_at
            } else {
                &lu
            };
            if np != lp || nc != lc || nt != lt {
                tx.execute(
                    "INSERT INTO global_usage (id, total_prompt, total_completion, total_tokens, updated_at)
                     VALUES (1, ?1, ?2, ?3, ?4)
                     ON CONFLICT(id) DO UPDATE SET
                       total_prompt = excluded.total_prompt,
                       total_completion = excluded.total_completion,
                       total_tokens = excluded.total_tokens,
                       updated_at = excluded.updated_at",
                    params![np, nc, nt, nu],
                )?;
                report.usage_synced = true;
            }
        }
        for su in &bundle.session_usage {
            let s_exists: bool = tx
                .query_row(
                    "SELECT 1 FROM sessions WHERE id = ?1",
                    params![&su.session_id],
                    |_| Ok(true),
                )
                .optional()?
                .unwrap_or(false);
            if !s_exists {
                continue;
            }
            let local: Option<(i64, i64, i64, String)> = tx
                .query_row(
                    "SELECT total_prompt, total_completion, total_tokens, updated_at FROM session_usage WHERE session_id = ?1",
                    params![&su.session_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let local_missing = local.is_none();
            let (lp, lc, lt, lu) = local.unwrap_or((0, 0, 0, String::new()));
            let np = lp.max(su.total_prompt);
            let nc = lc.max(su.total_completion);
            let nt = lt.max(su.total_tokens);
            let nu = if su.updated_at > lu {
                &su.updated_at
            } else {
                &lu
            };
            if local_missing || np != lp || nc != lc || nt != lt {
                tx.execute(
                    "INSERT INTO session_usage (session_id, total_prompt, total_completion, total_tokens, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(session_id) DO UPDATE SET
                       total_prompt = excluded.total_prompt,
                       total_completion = excluded.total_completion,
                       total_tokens = excluded.total_tokens,
                       updated_at = excluded.updated_at",
                    params![&su.session_id, np, nc, nt, nu],
                )?;
                report.usage_synced = true;
            }
        }
    }

    if apply_memory {
        for mem in &bundle.memory_entries {
            let exists: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, updated_at FROM memory_entries WHERE character_id = ?1 AND kind = ?2 AND content = ?3 LIMIT 1",
                    params![&mem.character_id, &mem.kind, &mem.content],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match exists {
                None => {
                    tx.execute(
                            "INSERT INTO memory_entries (character_id, source_session_id, kind, content, usage_count, last_usage, selected, created_at, updated_at, pinned)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                            params![
                                &mem.character_id,
                                &mem.source_session_id,
                                &mem.kind,
                                &mem.content,
                                mem.usage_count,
                                &mem.last_usage,
                                mem.selected,
                                &mem.created_at,
                                &mem.updated_at,
                                mem.pinned
                            ],
                        )?;
                    report.memory_merged += 1;
                }
                Some((mid, local_upd)) if mem.updated_at > local_upd => {
                    tx.execute(
                        "UPDATE memory_entries SET usage_count = MAX(usage_count, ?1), last_usage = COALESCE(?2, last_usage), selected = ?3, updated_at = ?4, pinned = ?5 WHERE id = ?6",
                        params![mem.usage_count, &mem.last_usage, mem.selected, &mem.updated_at, mem.pinned, mid],
                    )?;
                }
                _ => {}
            }
        }

        for comp in &bundle.session_compactions {
            if comp.upto_message_index <= 0 {
                continue;
            }
            let target_msg_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM messages WHERE session_id = ?1 ORDER BY id ASC LIMIT 1 OFFSET ?2",
                    params![&comp.session_id, (comp.upto_message_index - 1).max(0)],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(msg_id) = target_msg_id {
                tx.execute(
                    "INSERT INTO session_compactions (session_id, upto_message_id, summary, model, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(session_id, upto_message_id) DO UPDATE SET
                       summary = excluded.summary,
                       model = excluded.model,
                       created_at = excluded.created_at
                     WHERE excluded.created_at > session_compactions.created_at",
                    params![&comp.session_id, msg_id, &comp.summary, &comp.model, &comp.created_at],
                )?;
            }
        }
    }
    Ok(())
}

/// 将远端同步包非破坏性合并进本地数据库与便携配置文件（全量范围，兼容既有调用）。
pub fn apply_sync_bundle(
    db: &Db,
    data_dir: &Path,
    bundle: &SyncBundle,
) -> Result<SyncReport, String> {
    apply_sync_bundle_scoped(db, data_dir, bundle, &SyncScope::full())
}

/// 按 `SyncScope` 过滤非破坏性合并远端同步包。
pub fn apply_sync_bundle_scoped(
    db: &Db,
    data_dir: &Path,
    bundle: &SyncBundle,
    scope: &SyncScope,
) -> Result<SyncReport, String> {
    let scope = effective_scope(bundle, scope, false)?;
    let mut conn = db.write();
    let backup_path = snapshot(data_dir, false)?;
    let mut files = FileChanges::new(data_dir, &backup_path);
    let mut report = SyncReport {
        mode: "merge".to_string(),
        backup_created: true,
        backup_path: Some(backup_path),
        ..Default::default()
    };

    let tx = conn
        .transaction()
        .map_err(|e| format!("开启事务失败: {e}"))?;

    tx.execute_batch("CREATE TABLE IF NOT EXISTS sync_item_versions(kind TEXT NOT NULL,item_id TEXT NOT NULL,digest TEXT NOT NULL,PRIMARY KEY(kind,item_id))").map_err(|e|e.to_string())?;
    let incoming = super::reconcile::preserve_forks(&tx, bundle, &scope)?;
    report.forks = incoming
        .sessions
        .iter()
        .zip(&bundle.sessions)
        .filter(|(a, b)| a.id != b.id && a.id.starts_with("sync-"))
        .count();
    let bundle = incoming.as_ref();
    // 1. 合并角色卡（按 id 增量插入，缺失则新增，保留本地既有；avatar_path 归一化到本机 avatars/）
    if scope.characters_worldbooks {
        for ch in &bundle.characters {
            let local=tx.query_row("SELECT name,chara_name,description,data_raw,derived_json FROM characters WHERE id=?1",[&ch.id],|r|
               Ok(json!([r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?])))
               .optional().map_err(|e|e.to_string())?;
            let remote = json!([
                ch.name,
                ch.chara_name,
                ch.description,
                ch.data_raw,
                ch.derived_json
            ]);
            let changed = super::reconcile::accept_edit(
                &tx,
                &mut files,
                "character",
                &ch.id,
                local,
                remote,
                ch,
            )?;
            let local_avatar = ch
                .avatar_name
                .as_deref()
                .filter(|name| scope.avatars && safe_name(name))
                .map(|name| data_dir.join("avatars").join(name))
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().into_owned());
            if changed {
                let local_file = files.card(&ch.id, &ch.data_raw)?;
                tx.execute(
                    "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                    ON CONFLICT(id) DO UPDATE SET name=excluded.name,chara_name=excluded.chara_name,description=excluded.description,
                    file_path=excluded.file_path,avatar_path=COALESCE(excluded.avatar_path,characters.avatar_path),
                    data_raw=excluded.data_raw,derived_json=excluded.derived_json",
                    params![
                        &ch.id,
                        &ch.name,
                        &ch.chara_name,
                        &ch.description,
                        &local_file,
                        &local_avatar,
                        &ch.data_raw,
                        &ch.created_at,
                        &ch.derived_json
                    ],
                )
                .map_err(|e| format!("合并角色失败: {e}"))?;
                report.script_authorization_reset_ids.push(ch.id.clone());
                report.characters_merged += 1;
            } else if let Some(path) = local_avatar {
                tx.execute("UPDATE characters SET avatar_path=?1 WHERE id=?2 AND (avatar_path IS NULL OR avatar_path='')",params![path,ch.id]).map_err(|e|e.to_string())?;
            }
        }
    }

    mori_core::migration::reset_imported_script_trust(&tx, &report.script_authorization_reset_ids)?;

    // 2. 合并会话与消息：新会话直接插入；同 ID 会话仅在远端更新时间更新（或同时间但消息数更多）时更新
    if scope.chats_and_usage {
        for s in &bundle.sessions {
            let char_exists: bool = tx
                .query_row(
                    "SELECT 1 FROM characters WHERE id = ?1",
                    params![&s.character_id],
                    |_| Ok(true),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .unwrap_or(false);
            if !char_exists {
                report.skipped_sessions += 1;
                continue;
            }
            let local_meta: Option<(String, i64)> = tx
                .query_row(
                    "SELECT s.updated_at, (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id) FROM sessions s WHERE s.id = ?1",
                    params![&s.id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional().map_err(|e|e.to_string())?;

            let should_apply = match local_meta {
                None => true,
                Some((ref local_updated, local_count)) => {
                    s.messages.len() as i64 > local_count
                        || (s.messages.len() as i64 == local_count && &s.updated_at > local_updated)
                }
            };

            let local_msgs: Vec<(i64, String, String, String)> = {
                let mut lstmt = tx
                    .prepare("SELECT id, role, content, extra FROM messages WHERE session_id = ?1 ORDER BY id ASC")
                    .map_err(|e| e.to_string())?;
                let rows = lstmt
                    .query_map(params![&s.id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
            };

            let vars_changed = if bundle.portable.complete && local_msgs.len() <= s.messages.len() {
                let previous = if local_meta.is_some() {
                    let mut stmt = tx
                        .prepare("SELECT key,value FROM session_vars WHERE session_id=?1")
                        .map_err(|e| e.to_string())?;
                    let vars = stmt
                        .query_map([&s.id], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                        })
                        .map_err(|e| e.to_string())?
                        .collect::<Result<std::collections::BTreeMap<_, _>, _>>()
                        .map_err(|e| e.to_string())?;
                    let av = tx
                        .query_row(
                            "SELECT data_raw FROM session_assistant_vars WHERE session_id=?1",
                            [&s.id],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()
                        .map_err(|e| e.to_string())?;
                    Some(json!([vars, av]))
                } else {
                    None
                };
                let incoming = json!([s.session_vars, s.assistant_vars]);
                super::reconcile::accept_edit(
                    &tx,
                    &mut files,
                    "vars",
                    &s.id,
                    previous,
                    incoming.clone(),
                    &incoming,
                )?
            } else {
                should_apply
            };
            if should_apply {
                tx.execute(
                    "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET title = excluded.title, updated_at = excluded.updated_at",
                    params![&s.id, &s.character_id, &s.title, &s.created_at, &s.updated_at],
                )
                .map_err(|e| format!("合并会话失败: {e}"))?;
                // 保留共同前缀的本地行号，避免压缩、变量和分支引用失效。
                for (idx, m) in s.messages.iter().enumerate() {
                    if let Some((id, _, _, old)) = local_msgs.get(idx) {
                        let (value, changed) = merge_message_extra_json(old, &m.extra, true);
                        if changed {
                            tx.execute(
                                "UPDATE messages SET extra=?1 WHERE id=?2",
                                params![value, id],
                            )
                            .map_err(|e| e.to_string())?;
                        }
                        continue;
                    }
                    let merged_extra = &m.extra;
                    tx.execute(
                        "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![&s.id, &m.role, &m.content, &merged_extra, &m.created_at],
                    )
                    .map_err(|e| format!("合并消息失败: {e}"))?;
                    report.messages_merged += 1;
                }
                report.sessions_merged += 1;
            } else if !local_msgs.is_empty() {
                let mut extra_updated = false;
                for (idx, m) in s.messages.iter().enumerate() {
                    if m.extra.trim().is_empty() || m.extra.trim() == "{}" {
                        continue;
                    }
                    let matched = local_msgs
                        .get(idx)
                        .filter(|(_, r, c, _)| *r == m.role && *c == m.content)
                        .or_else(|| {
                            local_msgs
                                .iter()
                                .find(|(_, r, c, _)| *r == m.role && *c == m.content)
                        });
                    if let Some((lid, _, _, lextra)) = matched {
                        let (merged_extra, changed) =
                            merge_message_extra_json(lextra, &m.extra, false);
                        if changed {
                            tx.execute(
                                "UPDATE messages SET extra = ?1 WHERE id = ?2",
                                params![&merged_extra, lid],
                            )
                            .map_err(|e| e.to_string())?;
                            extra_updated = true;
                            report.messages_merged += 1;
                        }
                    }
                }
                if extra_updated {
                    report.sessions_merged += 1;
                }
            }
            if vars_changed {
                if bundle.portable.complete {
                    tx.execute("DELETE FROM session_vars WHERE session_id=?1", [&s.id])
                        .map_err(|e| e.to_string())?;
                    tx.execute(
                        "DELETE FROM session_assistant_vars WHERE session_id=?1",
                        [&s.id],
                    )
                    .map_err(|e| e.to_string())?;
                }
                for (k, v) in &s.session_vars {
                    tx.execute(
                        "INSERT INTO session_vars (session_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(session_id, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                        params![&s.id, k, v, &s.updated_at],
                    )
                    .map_err(|e| e.to_string())?;
                }
                if let Some(av) = &s.assistant_vars {
                    tx.execute(
                        "INSERT INTO session_assistant_vars (session_id, data_raw, updated_at) VALUES (?1, ?2, ?3)
                         ON CONFLICT(session_id) DO UPDATE SET data_raw = excluded.data_raw, updated_at = excluded.updated_at",
                        params![&s.id, av, &s.updated_at],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
    }

    // 3. 合并世界书（按 id 增量）
    if scope.characters_worldbooks {
        for wb in &bundle.world_books {
            if let Some(cid) = &wb.character_id {
                let ok: bool = tx
                    .query_row(
                        "SELECT 1 FROM characters WHERE id = ?1",
                        params![cid],
                        |_| Ok(true),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                    .unwrap_or(false);
                if !ok {
                    continue;
                }
            }
            let local=tx.query_row("SELECT name,character_id,enabled,source,entry_count,data_raw FROM world_books WHERE id=?1",[&wb.id],|r|
               Ok(json!([r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,i64>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?,r.get::<_,String>(5)?])))
               .optional().map_err(|e|e.to_string())?;
            if !super::reconcile::accept_edit(
                &tx,
                &mut files,
                "worldbook",
                &wb.id,
                local,
                json!([
                    wb.name,
                    wb.character_id,
                    wb.enabled,
                    wb.source,
                    wb.entry_count,
                    wb.data_raw
                ]),
                wb,
            )? {
                continue;
            }
            let inserted = tx
                .execute(
                    "INSERT INTO world_books (id, name, character_id, enabled, source, entry_count, data_raw, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                    ON CONFLICT(id) DO UPDATE SET name=excluded.name,character_id=excluded.character_id,enabled=excluded.enabled,source=excluded.source,entry_count=excluded.entry_count,data_raw=excluded.data_raw",
                    params![
                        &wb.id,
                        &wb.name,
                        &wb.character_id,
                        wb.enabled,
                        &wb.source,
                        wb.entry_count,
                        &wb.data_raw,
                        &wb.created_at
                    ],
                )
                .map_err(|e| format!("合并世界书失败: {e}"))?;
            if inserted > 0 {
                report.world_books_merged += 1;
            }
        }
    }

    // 4. 合并快速回复与用户脚本
    if scope.configs {
        for qr in &bundle.quick_replies {
            let updated = tx
                .query_row(
                    "SELECT updated_at FROM quick_replies WHERE name=?1",
                    [&qr.name],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if updated.is_none_or(|time| qr.updated_at > time) {
                tx.execute("DELETE FROM quick_replies WHERE name=?1", [&qr.name])
                    .map_err(|e| e.to_string())?;
                tx.execute(
                    "INSERT INTO quick_replies (name, label, content, enabled, position, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![&qr.name, &qr.label, &qr.content, qr.enabled, qr.position, qr.sort_order, &qr.created_at, &qr.updated_at],
                ).map_err(|e|e.to_string())?;
            }
        }

        for sc in &bundle.user_scripts {
            tx.execute(
                "INSERT INTO user_scripts (id, scope, owner_id, data_json, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(scope, owner_id) DO UPDATE SET data_json = excluded.data_json, updated_at = excluded.updated_at WHERE excluded.updated_at > user_scripts.updated_at",
                params![&sc.id, &sc.scope, &sc.owner_id, &sc.data_json, &sc.updated_at],
            ).map_err(|e|e.to_string())?;
        }
    }

    // 5. 合并累计用量与长期记忆/会话压缩
    merge_usage_and_memory_tx(
        &tx,
        bundle,
        scope.chats_and_usage,
        scope.memory,
        &mut report,
    )
    .map_err(|e| format!("同步用量或记忆失败：{e}"))?;

    files.finish(tx, bundle, &scope, false, &mut report)?;
    Ok(report)
}

/// 单向严格镜像（Mirror Mode）：以源端 `bundle` 为唯一真相，在单一事务内严格对齐本地库与便携配置。
/// - 源端已删除的角色卡 / 会话 / 世界书 / 快速回复 / 用户脚本 / 便携配置将同步在本地删除；
/// - 执行前自动落盘带时间戳的 `backups/pre-mirror-*.db` 快照；
/// - 严格隔离 `settings.json` / `image_gen.json` / `sync.json` 等含本机加密 API Key 的文件。
pub fn apply_sync_bundle_mirror(
    db: &Db,
    data_dir: &Path,
    bundle: &SyncBundle,
) -> Result<SyncReport, String> {
    apply_sync_bundle_mirror_scoped(db, data_dir, bundle, &SyncScope::full())
}

pub fn apply_sync_bundle_mirror_scoped(
    db: &Db,
    data_dir: &Path,
    bundle: &SyncBundle,
    scope: &SyncScope,
) -> Result<SyncReport, String> {
    use std::collections::HashSet;
    let scope = effective_scope(bundle, scope, true)?;
    let mut conn = db.write();
    let backup_path = snapshot(data_dir, true)?;
    let mut files = FileChanges::new(data_dir, &backup_path);
    let mut report = SyncReport {
        mode: "mirror".to_string(),
        backup_created: true,
        backup_path: Some(backup_path),
        ..Default::default()
    };

    let keep_chars: HashSet<&str> = bundle.characters.iter().map(|c| c.id.as_str()).collect();
    let keep_sessions: HashSet<&str> = bundle.sessions.iter().map(|s| s.id.as_str()).collect();
    let keep_wbs: HashSet<&str> = bundle.world_books.iter().map(|w| w.id.as_str()).collect();
    let keep_qrs: HashSet<&str> = bundle
        .quick_replies
        .iter()
        .map(|q| q.name.as_str())
        .collect();
    let keep_scripts: HashSet<&str> = bundle.user_scripts.iter().map(|u| u.id.as_str()).collect();

    let tx = conn
        .transaction()
        .map_err(|e| format!("开启镜像事务失败: {e}"))?;

    // 1. 删除源端不存在的会话、世界书、快速回复、脚本与角色（仅删差集，保留存活会话的本地用量统计）
    if scope.chats_and_usage {
        // 旧版资料不在同步范围内。仅实际存在的外键级联可能改写旧记录时拦截。
        let mutates_archive: bool = tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_list('agent_subtasks', 'main')
             WHERE [table]='sessions' AND [from]='session_id' AND ([to]='id' OR [to] IS NULL)
             AND on_delete IN ('CASCADE','SET NULL','SET DEFAULT'))",
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("检查旧版资料关联失败: {e}"))?;
        let existing_sessions: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM sessions")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        for sid in existing_sessions {
            if !keep_sessions.contains(sid.as_str()) {
                if mutates_archive
                    && tx
                        .query_row(
                            "SELECT EXISTS (SELECT 1 FROM main.agent_subtasks WHERE session_id=?1)",
                            [&sid],
                            |row| row.get::<_, bool>(0),
                        )
                        .map_err(|e| format!("核对旧版会话关联失败: {e}"))?
                {
                    return Err("本次镜像会连带删除旧版资料，请改用合并或先导出备份".into());
                }
                if !scope.memory
                    && tx
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM session_compactions WHERE session_id=?1)",
                            [&sid],
                            |r| r.get::<_, bool>(0),
                        )
                        .map_err(|e| e.to_string())?
                {
                    return Err("移除会话会影响未勾选的摘要，请改用普通合并或同时选择记忆".into());
                }
                tx.execute("DELETE FROM scope_variables WHERE (scope='chat' AND scope_id=?1) OR (scope='message' AND scope_id IN (SELECT CAST(id AS TEXT) FROM messages WHERE session_id=?1))",[&sid]).map_err(|e|e.to_string())?;
                tx.execute("DELETE FROM kaleido_state WHERE session_id=?1", [&sid])
                    .map_err(|e| e.to_string())?;
                tx.execute("DELETE FROM kaleido_changelog WHERE session_id=?1", [&sid])
                    .map_err(|e| e.to_string())?;
                tx.execute("DELETE FROM sessions WHERE id = ?1", params![&sid])
                    .map_err(|e| format!("镜像清理旧会话失败: {e}"))?;
                report.sessions_deleted += 1;
            }
        }
    }
    if scope.characters_worldbooks {
        let existing_wbs: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM world_books")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        for wid in existing_wbs {
            if !keep_wbs.contains(wid.as_str()) {
                tx.execute("DELETE FROM world_books WHERE id = ?1", params![&wid])
                    .map_err(|e| format!("镜像清理旧世界书失败: {e}"))?;
                report.world_books_deleted += 1;
            }
        }
    }
    if scope.configs {
        let existing_qrs: Vec<String> = {
            let mut st = tx
                .prepare("SELECT name FROM quick_replies")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        for name in existing_qrs {
            if !keep_qrs.contains(name.as_str()) {
                tx.execute("DELETE FROM quick_replies WHERE name = ?1", params![&name])
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    if scope.configs {
        let existing_scripts: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM user_scripts")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        for uid in existing_scripts {
            if !keep_scripts.contains(uid.as_str()) {
                tx.execute("DELETE FROM user_scripts WHERE id = ?1", params![&uid])
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    if scope.characters_worldbooks && scope.chats_and_usage && scope.memory {
        let existing_chars: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM characters")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        for cid in existing_chars {
            if !keep_chars.contains(cid.as_str()) {
                tx.execute("DELETE FROM characters WHERE id = ?1", params![&cid])
                    .map_err(|e| format!("镜像清理旧角色失败: {e}"))?;
                report.script_authorization_reset_ids.push(cid);
                report.characters_deleted += 1;
            }
        }
    }

    // 2. 以源端为准全量 Upsert 角色卡
    for ch in bundle
        .characters
        .iter()
        .filter(|_| scope.characters_worldbooks)
    {
        let local_avatar = ch
            .avatar_name
            .as_deref()
            .filter(|name| scope.avatars && safe_name(name))
            .map(|name| data_dir.join("avatars").join(name))
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned());
        let local_file = files.card(&ch.id, &ch.data_raw)?;
        tx.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               chara_name = excluded.chara_name,
               description = excluded.description,
               file_path = excluded.file_path,
               avatar_path = CASE WHEN ?10 THEN excluded.avatar_path ELSE characters.avatar_path END,
               data_raw = excluded.data_raw,
               derived_json = excluded.derived_json",
            params![
                &ch.id,
                &ch.name,
                &ch.chara_name,
                &ch.description,
                &local_file,
                &local_avatar,
                &ch.data_raw,
                &ch.created_at,
                &ch.derived_json,scope.avatars
            ],
        )
        .map_err(|e| format!("镜像写入角色失败: {e}"))?;
        report.script_authorization_reset_ids.push(ch.id.clone());
        report.characters_merged += 1;
    }

    mori_core::migration::reset_imported_script_trust(&tx, &report.script_authorization_reset_ids)?;

    // 3. 以源端为准全量对齐会话、消息与变量
    for s in bundle.sessions.iter().filter(|_| scope.chats_and_usage) {
        if !tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM characters WHERE id=?1)",
                [&s.character_id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?
        {
            return Err("接收端缺少会话所属角色，请同时选择角色同步".into());
        }
        tx.execute(
            "INSERT INTO sessions (id, character_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               character_id = excluded.character_id,
               title = excluded.title,
               updated_at = excluded.updated_at",
            params![
                &s.id,
                &s.character_id,
                &s.title,
                &s.created_at,
                &s.updated_at
            ],
        )
        .map_err(|e| format!("镜像写入会话失败: {e}"))?;
        // 未选记忆时不能移除摘要依赖的行。仅保留未改变的消息前缀，遇到不兼容的摘要就整笔回滚。
        let mut common = 0;
        let mut last_id = 0_i64;
        {
            let mut query = tx
                .prepare("SELECT id,role,content FROM messages WHERE session_id=?1 ORDER BY id")
                .map_err(|e| e.to_string())?;
            let mut rows = query.query([&s.id]).map_err(|e| e.to_string())?;
            for msg in &s.messages {
                let Some(row) = rows.next().map_err(|e| e.to_string())? else {
                    break;
                };
                if row.get::<_, String>(1).map_err(|e| e.to_string())? != msg.role
                    || row.get::<_, String>(2).map_err(|e| e.to_string())? != msg.content
                {
                    break;
                }
                last_id = row.get(0).map_err(|e| e.to_string())?;
                tx.execute(
                    "UPDATE messages SET extra=?1,created_at=?2 WHERE id=?3",
                    params![msg.extra, msg.created_at, last_id],
                )
                .map_err(|e| e.to_string())?;
                common += 1;
            }
        }
        if !scope.memory && tx.query_row("SELECT EXISTS(SELECT 1 FROM session_compactions WHERE session_id=?1 AND upto_message_id>?2)",params![s.id,last_id],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())? {
            return Err("镜像将改写未选择的摘要所引用的消息，请同时选择记忆或使用普通合并".into());
        }
        tx.execute("DELETE FROM scope_variables WHERE scope='message' AND scope_id IN (SELECT CAST(id AS TEXT) FROM messages WHERE session_id=?1 AND id>?2)",params![s.id,last_id]).map_err(|e|e.to_string())?;
        if scope.memory {
            tx.execute(
                "DELETE FROM session_compactions WHERE session_id=?1",
                [&s.id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute(
            "DELETE FROM messages WHERE session_id=?1 AND id>?2",
            params![s.id, last_id],
        )
        .map_err(|e| e.to_string())?;
        for m in s.messages.iter().skip(common) {
            tx.execute(
                "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![&s.id, &m.role, &m.content, &m.extra, &m.created_at],
            )
            .map_err(|e| format!("镜像写入消息失败: {e}"))?;
            report.messages_merged += 1;
        }
        tx.execute(
            "DELETE FROM session_vars WHERE session_id = ?1",
            params![&s.id],
        )
        .map_err(|e| e.to_string())?;
        for (k, v) in &s.session_vars {
            tx.execute(
                "INSERT INTO session_vars (session_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![&s.id, k, v, &s.updated_at],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute(
            "DELETE FROM session_assistant_vars WHERE session_id = ?1",
            params![&s.id],
        )
        .map_err(|e| e.to_string())?;
        if let Some(av) = &s.assistant_vars {
            tx.execute(
                "INSERT INTO session_assistant_vars (session_id, data_raw, updated_at) VALUES (?1, ?2, ?3)",
                params![&s.id, av, &s.updated_at],
            )
            .map_err(|e| e.to_string())?;
        }
        report.sessions_merged += 1;
    }

    // 4. 以源端为准对齐世界书
    for wb in bundle
        .world_books
        .iter()
        .filter(|_| scope.characters_worldbooks)
    {
        if let Some(cid) = &wb.character_id {
            if !keep_chars.contains(cid.as_str()) {
                continue;
            }
        }
        tx.execute(
            "INSERT INTO world_books (id, name, character_id, enabled, source, entry_count, data_raw, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               character_id = excluded.character_id,
               enabled = excluded.enabled,
               source = excluded.source,
               entry_count = excluded.entry_count,
               data_raw = excluded.data_raw",
            params![
                &wb.id,
                &wb.name,
                &wb.character_id,
                wb.enabled,
                &wb.source,
                wb.entry_count,
                &wb.data_raw,
                &wb.created_at
            ],
        )
        .map_err(|e| format!("镜像写入世界书失败: {e}"))?;
        report.world_books_merged += 1;
    }

    // 5. 对齐快速回复与用户脚本
    for qr in bundle.quick_replies.iter().filter(|_| scope.configs) {
        tx.execute(
            "DELETE FROM quick_replies WHERE name = ?1",
            params![&qr.name],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO quick_replies (name, label, content, enabled, position, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![&qr.name, &qr.label, &qr.content, qr.enabled, qr.position, qr.sort_order, &qr.created_at, &qr.updated_at],
        ).map_err(|e|e.to_string())?;
    }
    for sc in bundle.user_scripts.iter().filter(|_| scope.configs) {
        tx.execute(
            "INSERT INTO user_scripts (id, scope, owner_id, data_json, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(scope, owner_id) DO UPDATE SET id = excluded.id, data_json = excluded.data_json, updated_at = excluded.updated_at",
            params![&sc.id, &sc.scope, &sc.owner_id, &sc.data_json, &sc.updated_at],
        ).map_err(|e|e.to_string())?;
    }

    // 5b. 镜像同步也同步合入累计用量与长期记忆
    merge_usage_and_memory_tx(
        &tx,
        bundle,
        scope.chats_and_usage,
        scope.memory,
        &mut report,
    )
    .map_err(|e| format!("同步用量或记忆失败：{e}"))?;

    files.finish(tx, bundle, &scope, true, &mut report)?;
    Ok(report)
}
