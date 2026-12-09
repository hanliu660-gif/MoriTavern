// 同步快照导入（增量非破坏合并、镜像单向覆盖、回滚快照与孤立媒体清理）。
use super::bundle::{SyncBundle, SyncReport};
use super::media::{
    merge_message_extra_json, resolve_existing_media_path, scan_media_manifest_scoped,
};
use super::{SyncScope, SYNCABLE_CONFIG_FILES};
use crate::models::db::Db;
use crate::utils::fs_atomic::write_atomic;
use rusqlite::params;
use std::path::Path;

/// 在拉取合并前打一份滚动本地备份，确保任何异常都可一键恢复。
fn create_pre_sync_backup(data_dir: &Path) -> Option<String> {
    let src = data_dir.join("kedai.db");
    if !src.is_file() {
        return None;
    }
    let backup_dir = data_dir.join("backups");
    if std::fs::create_dir_all(&backup_dir).is_err() {
        return None;
    }
    let dst = backup_dir.join("pre-sync-latest.db");
    if std::fs::copy(&src, &dst).is_ok() {
        Some("backups/pre-sync-latest.db".to_string())
    } else {
        None
    }
}

/// 在镜像覆盖前打一份带时间戳的独立快照，防止多次镜像把上一次回滚点冲掉。
fn create_pre_mirror_backup(data_dir: &Path) -> Option<String> {
    let src = data_dir.join("kedai.db");
    if !src.is_file() {
        return None;
    }
    let backup_dir = data_dir.join("backups");
    if std::fs::create_dir_all(&backup_dir).is_err() {
        return None;
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let filename = format!("pre-mirror-{stamp}.db");
    let dst = backup_dir.join(&filename);
    let _ = std::fs::copy(&src, backup_dir.join("pre-sync-latest.db"));
    if std::fs::copy(&src, &dst).is_ok() {
        Some(format!("backups/{filename}"))
    } else {
        None
    }
}

/// 镜像模式下清理本地不在源端清单中的孤立头像与生图文件（按开关严格限制目录）。
pub fn prune_orphan_media_scoped(
    data_dir: &Path,
    images_dir: &Path,
    keep_rels: &std::collections::HashSet<String>,
    include_avatars: bool,
    include_gallery: bool,
) -> usize {
    let local_manifest =
        scan_media_manifest_scoped(data_dir, images_dir, "", include_avatars, include_gallery);
    let mut deleted = 0usize;
    for rel in local_manifest.media.keys() {
        if keep_rels.contains(rel) {
            continue;
        }
        if let Ok(path) = resolve_existing_media_path(data_dir, images_dir, rel) {
            if std::fs::remove_file(&path).is_ok() {
                deleted += 1;
            }
        }
    }
    deleted
}

/// 镜像模式下清理本地全部孤立媒体（兼容既有局域网调用）。
pub fn prune_orphan_media(
    data_dir: &Path,
    images_dir: &Path,
    keep_rels: &std::collections::HashSet<String>,
) -> usize {
    prune_orphan_media_scoped(data_dir, images_dir, keep_rels, true, true)
}

fn merge_usage_and_memory_tx(
    tx: &rusqlite::Transaction<'_>,
    bundle: &SyncBundle,
    apply_usage: bool,
    apply_memory: bool,
    report: &mut SyncReport,
) {
    if apply_usage {
        if let Some(gu) = &bundle.global_usage {
            let local_gu: Option<(i64, i64, i64, String)> = tx
                .query_row(
                    "SELECT total_prompt, total_completion, total_tokens, updated_at FROM global_usage WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .ok();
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
                let _ = tx.execute(
                    "INSERT INTO global_usage (id, total_prompt, total_completion, total_tokens, updated_at)
                     VALUES (1, ?1, ?2, ?3, ?4)
                     ON CONFLICT(id) DO UPDATE SET
                       total_prompt = excluded.total_prompt,
                       total_completion = excluded.total_completion,
                       total_tokens = excluded.total_tokens,
                       updated_at = excluded.updated_at",
                    params![np, nc, nt, nu],
                );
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
                .ok();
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
                let _ = tx.execute(
                    "INSERT INTO session_usage (session_id, total_prompt, total_completion, total_tokens, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(session_id) DO UPDATE SET
                       total_prompt = excluded.total_prompt,
                       total_completion = excluded.total_completion,
                       total_tokens = excluded.total_tokens,
                       updated_at = excluded.updated_at",
                    params![&su.session_id, np, nc, nt, nu],
                );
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
                .ok();
            match exists {
                None => {
                    if tx
                        .execute(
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
                        )
                        .is_ok()
                    {
                        report.memory_merged += 1;
                    }
                }
                Some((mid, local_upd)) if mem.updated_at > local_upd => {
                    let _ = tx.execute(
                        "UPDATE memory_entries SET usage_count = MAX(usage_count, ?1), last_usage = COALESCE(?2, last_usage), selected = ?3, updated_at = ?4, pinned = ?5 WHERE id = ?6",
                        params![mem.usage_count, &mem.last_usage, mem.selected, &mem.updated_at, mem.pinned, mid],
                    );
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
                .ok();
            if let Some(msg_id) = target_msg_id {
                let _ = tx.execute(
                    "INSERT INTO session_compactions (session_id, upto_message_id, summary, model, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(session_id, upto_message_id) DO UPDATE SET
                       summary = excluded.summary,
                       model = excluded.model,
                       created_at = excluded.created_at
                     WHERE excluded.created_at > session_compactions.created_at",
                    params![&comp.session_id, msg_id, &comp.summary, &comp.model, &comp.created_at],
                );
            }
        }
    }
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
    let backup_path = create_pre_sync_backup(data_dir);
    let mut report = SyncReport {
        mode: "merge".to_string(),
        backup_created: backup_path.is_some(),
        backup_path,
        ..Default::default()
    };

    let mut conn = db.write();
    let tx = conn
        .transaction()
        .map_err(|e| format!("开启事务失败: {e}"))?;

    // 1. 合并角色卡（按 id 增量插入，缺失则新增，保留本地既有；avatar_path 归一化到本机 avatars/）
    if scope.characters_worldbooks {
        for ch in &bundle.characters {
            let exists: bool = tx
                .query_row(
                    "SELECT 1 FROM characters WHERE id = ?1",
                    params![&ch.id],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            let local_avatar = ch
                .avatar_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|name| {
                    data_dir
                        .join("avatars")
                        .join(name)
                        .to_string_lossy()
                        .to_string()
                });
            if !exists {
                let local_file = data_dir
                    .join("characters")
                    .join(format!("{}.json", ch.id))
                    .to_string_lossy()
                    .to_string();
                tx.execute(
                    "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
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
                report.characters_merged += 1;
            }
        }
    }

    // 2. 合并会话与消息：新会话直接插入；同 ID 会话仅在远端更新时间更新（或同时间但消息数更多）时更新
    if scope.chats_and_usage {
        for s in &bundle.sessions {
            let char_exists: bool = tx
                .query_row(
                    "SELECT 1 FROM characters WHERE id = ?1",
                    params![&s.character_id],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            if !char_exists {
                continue;
            }
            let local_meta: Option<(String, i64)> = tx
                .query_row(
                    "SELECT s.updated_at, (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id) FROM sessions s WHERE s.id = ?1",
                    params![&s.id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();

            let should_apply = match local_meta {
                None => true,
                Some((local_updated, local_count)) => {
                    s.updated_at > local_updated
                        || (s.updated_at == local_updated
                            && (s.messages.len() as i64) > local_count)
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
                rows.flatten().collect()
            };

            if should_apply {
                tx.execute(
                    "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET title = excluded.title, updated_at = excluded.updated_at",
                    params![&s.id, &s.character_id, &s.title, &s.created_at, &s.updated_at],
                )
                .map_err(|e| format!("合并会话失败: {e}"))?;
                tx.execute("DELETE FROM messages WHERE session_id = ?1", params![&s.id])
                    .map_err(|e| e.to_string())?;
                for (idx, m) in s.messages.iter().enumerate() {
                    let local_extra = local_msgs
                        .get(idx)
                        .filter(|(_, r, c, _)| *r == m.role && *c == m.content)
                        .or_else(|| {
                            local_msgs
                                .iter()
                                .find(|(_, r, c, _)| *r == m.role && *c == m.content)
                        })
                        .map(|(_, _, _, e)| e.as_str())
                        .unwrap_or("{}");
                    let (merged_extra, _) = merge_message_extra_json(local_extra, &m.extra, true);
                    tx.execute(
                        "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![&s.id, &m.role, &m.content, &merged_extra, &m.created_at],
                    )
                    .map_err(|e| format!("合并消息失败: {e}"))?;
                    report.messages_merged += 1;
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
                            let _ = tx.execute(
                                "UPDATE messages SET extra = ?1 WHERE id = ?2",
                                params![&merged_extra, lid],
                            );
                            extra_updated = true;
                            report.messages_merged += 1;
                        }
                    }
                }
                if extra_updated {
                    report.sessions_merged += 1;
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
                    .unwrap_or(false);
                if !ok {
                    continue;
                }
            }
            let inserted = tx
                .execute(
                    "INSERT OR IGNORE INTO world_books (id, name, character_id, enabled, source, entry_count, data_raw, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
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
            let exists: bool = tx
                .query_row(
                    "SELECT 1 FROM quick_replies WHERE name = ?1",
                    params![&qr.name],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            if !exists {
                let _ = tx.execute(
                    "INSERT INTO quick_replies (name, label, content, enabled, position, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![&qr.name, &qr.label, &qr.content, qr.enabled, qr.position, qr.sort_order, &qr.created_at, &qr.updated_at],
                );
            }
        }

        for sc in &bundle.user_scripts {
            let _ = tx.execute(
                "INSERT INTO user_scripts (id, scope, owner_id, data_json, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(scope, owner_id) DO UPDATE SET data_json = excluded.data_json, updated_at = excluded.updated_at WHERE excluded.updated_at > user_scripts.updated_at",
                params![&sc.id, &sc.scope, &sc.owner_id, &sc.data_json, &sc.updated_at],
            );
        }
    }

    // 5. 合并累计用量与长期记忆/会话压缩
    merge_usage_and_memory_tx(
        &tx,
        bundle,
        scope.chats_and_usage,
        scope.memory,
        &mut report,
    );

    tx.commit().map_err(|e| format!("提交同步事务失败: {e}"))?;
    drop(conn);

    // 6. 合并白名单安全 JSON 配置文件
    if scope.configs {
        for (name, content) in &bundle.config_files {
            if !SYNCABLE_CONFIG_FILES.contains(&name.as_str()) {
                continue;
            }
            let target = data_dir.join(name);
            let same = std::fs::read_to_string(&target)
                .ok()
                .is_some_and(|cur| cur == *content);
            if !same {
                write_atomic(&target, content.as_bytes())
                    .map_err(|e| format!("写入 {name} 失败: {e}"))?;
                report.configs_updated += 1;
            }
        }
    }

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
    use std::collections::HashSet;

    let backup_path = create_pre_mirror_backup(data_dir);
    let mut report = SyncReport {
        mode: "mirror".to_string(),
        backup_created: backup_path.is_some(),
        backup_path,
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

    let mut conn = db.write();
    let tx = conn
        .transaction()
        .map_err(|e| format!("开启镜像事务失败: {e}"))?;

    // 1. 删除源端不存在的会话、世界书、快速回复、脚本与角色（仅删差集，保留存活会话的本地用量统计）
    {
        let existing_sessions: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM sessions")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for sid in existing_sessions {
            if !keep_sessions.contains(sid.as_str()) {
                tx.execute("DELETE FROM sessions WHERE id = ?1", params![&sid])
                    .map_err(|e| format!("镜像清理旧会话失败: {e}"))?;
                report.sessions_deleted += 1;
            }
        }
    }
    {
        let existing_wbs: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM world_books")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for wid in existing_wbs {
            if !keep_wbs.contains(wid.as_str()) {
                tx.execute("DELETE FROM world_books WHERE id = ?1", params![&wid])
                    .map_err(|e| format!("镜像清理旧世界书失败: {e}"))?;
                report.world_books_deleted += 1;
            }
        }
    }
    {
        let existing_qrs: Vec<String> = {
            let mut st = tx
                .prepare("SELECT name FROM quick_replies")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for name in existing_qrs {
            if !keep_qrs.contains(name.as_str()) {
                let _ = tx.execute("DELETE FROM quick_replies WHERE name = ?1", params![&name]);
            }
        }
    }
    {
        let existing_scripts: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM user_scripts")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for uid in existing_scripts {
            if !keep_scripts.contains(uid.as_str()) {
                let _ = tx.execute("DELETE FROM user_scripts WHERE id = ?1", params![&uid]);
            }
        }
    }
    {
        let existing_chars: Vec<String> = {
            let mut st = tx
                .prepare("SELECT id FROM characters")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for cid in existing_chars {
            if !keep_chars.contains(cid.as_str()) {
                tx.execute("DELETE FROM characters WHERE id = ?1", params![&cid])
                    .map_err(|e| format!("镜像清理旧角色失败: {e}"))?;
                report.characters_deleted += 1;
            }
        }
    }

    // 2. 以源端为准全量 Upsert 角色卡
    for ch in &bundle.characters {
        let local_avatar = ch
            .avatar_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|name| {
                data_dir
                    .join("avatars")
                    .join(name)
                    .to_string_lossy()
                    .to_string()
            });
        let local_file = data_dir
            .join("characters")
            .join(format!("{}.json", ch.id))
            .to_string_lossy()
            .to_string();
        tx.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               chara_name = excluded.chara_name,
               description = excluded.description,
               avatar_path = excluded.avatar_path,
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
                &ch.derived_json
            ],
        )
        .map_err(|e| format!("镜像写入角色失败: {e}"))?;
        report.characters_merged += 1;
    }

    // 3. 以源端为准全量对齐会话、消息与变量
    for s in &bundle.sessions {
        if !keep_chars.contains(s.character_id.as_str()) {
            continue;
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
        tx.execute("DELETE FROM messages WHERE session_id = ?1", params![&s.id])
            .map_err(|e| e.to_string())?;
        for m in &s.messages {
            tx.execute(
                "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![&s.id, &m.role, &m.content, &m.extra, &m.created_at],
            )
            .map_err(|e| format!("镜像写入消息失败: {e}"))?;
            report.messages_merged += 1;
        }
        let _ = tx.execute(
            "DELETE FROM session_vars WHERE session_id = ?1",
            params![&s.id],
        );
        for (k, v) in &s.session_vars {
            tx.execute(
                "INSERT INTO session_vars (session_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![&s.id, k, v, &s.updated_at],
            )
            .map_err(|e| e.to_string())?;
        }
        let _ = tx.execute(
            "DELETE FROM session_assistant_vars WHERE session_id = ?1",
            params![&s.id],
        );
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
    for wb in &bundle.world_books {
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
    for qr in &bundle.quick_replies {
        let _ = tx.execute(
            "DELETE FROM quick_replies WHERE name = ?1",
            params![&qr.name],
        );
        let _ = tx.execute(
            "INSERT INTO quick_replies (name, label, content, enabled, position, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![&qr.name, &qr.label, &qr.content, qr.enabled, qr.position, qr.sort_order, &qr.created_at, &qr.updated_at],
        );
    }
    for sc in &bundle.user_scripts {
        let _ = tx.execute(
            "INSERT INTO user_scripts (id, scope, owner_id, data_json, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(scope, owner_id) DO UPDATE SET id = excluded.id, data_json = excluded.data_json, updated_at = excluded.updated_at",
            params![&sc.id, &sc.scope, &sc.owner_id, &sc.data_json, &sc.updated_at],
        );
    }

    // 5b. 镜像同步也同步合入累计用量与长期记忆
    merge_usage_and_memory_tx(&tx, bundle, true, true, &mut report);

    tx.commit().map_err(|e| format!("提交镜像事务失败: {e}"))?;
    drop(conn);

    // 6. 对齐白名单便携配置（源端缺失则移除本地对应白名单文件；绝不碰 API Key 文件）
    for file in SYNCABLE_CONFIG_FILES {
        let target = data_dir.join(file);
        if let Some(content) = bundle.config_files.get(*file) {
            let same = std::fs::read_to_string(&target)
                .ok()
                .is_some_and(|cur| cur == *content);
            if !same {
                write_atomic(&target, content.as_bytes())
                    .map_err(|e| format!("写入 {file} 失败: {e}"))?;
                report.configs_updated += 1;
            }
        } else if target.is_file() && std::fs::remove_file(&target).is_ok() {
            report.configs_updated += 1;
        }
    }

    Ok(report)
}
