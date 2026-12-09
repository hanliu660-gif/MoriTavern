// 同步快照导出（按 SyncScope 导出角色/会话/世界书/记忆/用量与便携配置）。
use super::bundle::{
    SyncBundle, SyncCharacter, SyncGlobalUsage, SyncMemoryEntry, SyncMessage, SyncQuickReply,
    SyncSession, SyncSessionCompaction, SyncSessionUsage, SyncUserScript, SyncWorldBook,
};
use super::{SyncScope, SYNCABLE_CONFIG_FILES};
use crate::models::db::Db;
use rusqlite::params;
use std::collections::BTreeMap;
use std::path::Path;

/// 从本地 SQLite 与便携配置文件导出完整同步快照包（兼容既有全量调用）。
pub fn export_sync_bundle(
    db: &Db,
    data_dir: &Path,
    device_name: &str,
) -> Result<SyncBundle, String> {
    export_sync_bundle_scoped(db, data_dir, device_name, &SyncScope::full())
}

/// 按 `SyncScope` 自定义范围导出同步快照包（支持累计 Token、长期记忆、会话压缩与便携配置）。
pub fn export_sync_bundle_scoped(
    db: &Db,
    data_dir: &Path,
    device_name: &str,
    scope: &SyncScope,
) -> Result<SyncBundle, String> {
    let conn = db.read().map_err(|e| format!("读取数据库失败: {e}"))?;

    let mut characters = Vec::new();
    if scope.characters_worldbooks {
        let mut stmt = conn
            .prepare(
                "SELECT id, name, chara_name, description, avatar_path, data_raw, created_at, derived_json FROM characters",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let raw_avatar: Option<String> = r.get(4)?;
                let avatar_name = raw_avatar.and_then(|p| {
                    p.rsplit(['/', '\\'])
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                });
                Ok(SyncCharacter {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    chara_name: r.get(2)?,
                    description: r.get(3)?,
                    avatar_name,
                    data_raw: r.get(5)?,
                    created_at: r.get(6)?,
                    derived_json: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            characters.push(row);
        }
    }

    let mut sessions = Vec::new();
    let mut global_usage = None;
    let mut session_usage = Vec::new();
    if scope.chats_and_usage {
        let mut s_stmt = conn
            .prepare("SELECT id, character_id, title, created_at, updated_at FROM sessions")
            .map_err(|e| e.to_string())?;
        let s_rows: Vec<(String, String, String, String, String)> = s_stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();

        let mut m_stmt = conn
            .prepare("SELECT role, content, extra, created_at FROM messages WHERE session_id = ?1 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let mut v_stmt = conn
            .prepare("SELECT key, value FROM session_vars WHERE session_id = ?1")
            .map_err(|e| e.to_string())?;
        let mut av_stmt = conn
            .prepare("SELECT data_raw FROM session_assistant_vars WHERE session_id = ?1")
            .map_err(|e| e.to_string())?;

        for (id, character_id, title, created_at, updated_at) in s_rows {
            let messages: Vec<SyncMessage> = m_stmt
                .query_map(params![&id], |r| {
                    Ok(SyncMessage {
                        role: r.get(0)?,
                        content: r.get(1)?,
                        extra: r.get(2)?,
                        created_at: r.get(3)?,
                    })
                })
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            let mut session_vars = BTreeMap::new();
            if let Ok(vr) = v_stmt.query_map(params![&id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for (k, v) in vr.flatten() {
                    session_vars.insert(k, v);
                }
            }
            let assistant_vars: Option<String> = av_stmt.query_row(params![&id], |r| r.get(0)).ok();
            sessions.push(SyncSession {
                id,
                character_id,
                title,
                created_at,
                updated_at,
                messages,
                session_vars,
                assistant_vars,
            });
        }

        global_usage = conn
            .query_row(
                "SELECT total_prompt, total_completion, total_tokens, updated_at FROM global_usage WHERE id = 1",
                [],
                |r| {
                    Ok(SyncGlobalUsage {
                        total_prompt: r.get(0)?,
                        total_completion: r.get(1)?,
                        total_tokens: r.get(2)?,
                        updated_at: r.get(3)?,
                    })
                },
            )
            .ok();

        if let Ok(mut u_stmt) = conn.prepare(
            "SELECT session_id, total_prompt, total_completion, total_tokens, updated_at FROM session_usage",
        ) {
            if let Ok(rows) = u_stmt.query_map([], |r| {
                Ok(SyncSessionUsage {
                    session_id: r.get(0)?,
                    total_prompt: r.get(1)?,
                    total_completion: r.get(2)?,
                    total_tokens: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            }) {
                for row in rows.flatten() {
                    session_usage.push(row);
                }
            }
        }
    }

    let mut world_books = Vec::new();
    if scope.characters_worldbooks {
        let mut stmt = conn
            .prepare("SELECT id, name, character_id, enabled, source, entry_count, data_raw, created_at FROM world_books")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncWorldBook {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    character_id: r.get(2)?,
                    enabled: r.get(3)?,
                    source: r.get(4)?,
                    entry_count: r.get(5)?,
                    data_raw: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            world_books.push(row);
        }
    }

    let mut quick_replies = Vec::new();
    let mut user_scripts = Vec::new();
    let mut config_files = BTreeMap::new();
    if scope.configs {
        let mut stmt = conn
            .prepare("SELECT name, label, content, enabled, position, sort_order, created_at, updated_at FROM quick_replies")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncQuickReply {
                    name: r.get(0)?,
                    label: r.get(1)?,
                    content: r.get(2)?,
                    enabled: r.get(3)?,
                    position: r.get(4)?,
                    sort_order: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            quick_replies.push(row);
        }

        let mut sc_stmt = conn
            .prepare("SELECT id, scope, owner_id, data_json, updated_at FROM user_scripts")
            .map_err(|e| e.to_string())?;
        let sc_rows = sc_stmt
            .query_map([], |r| {
                Ok(SyncUserScript {
                    id: r.get(0)?,
                    scope: r.get(1)?,
                    owner_id: r.get(2)?,
                    data_json: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in sc_rows.flatten() {
            user_scripts.push(row);
        }

        for file in SYNCABLE_CONFIG_FILES {
            let p = data_dir.join(file);
            if let Ok(content) = std::fs::read_to_string(&p) {
                if !content.trim().is_empty() {
                    config_files.insert((*file).to_string(), content);
                }
            }
        }
    }

    let mut memory_entries = Vec::new();
    let mut session_compactions = Vec::new();
    if scope.memory {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT character_id, source_session_id, kind, content, usage_count, last_usage, selected, created_at, updated_at, pinned FROM memory_entries ORDER BY id ASC",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok(SyncMemoryEntry {
                    character_id: r.get(0)?,
                    source_session_id: r.get(1)?,
                    kind: r.get(2)?,
                    content: r.get(3)?,
                    usage_count: r.get(4)?,
                    last_usage: r.get(5)?,
                    selected: r.get(6)?,
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                    pinned: r.get(9)?,
                })
            }) {
                for row in rows.flatten() {
                    memory_entries.push(row);
                }
            }
        }
        if let Ok(mut stmt) = conn.prepare(
            "SELECT sc.session_id,
                    (SELECT COUNT(*) FROM messages m WHERE m.session_id = sc.session_id AND m.id <= sc.upto_message_id),
                    sc.summary, sc.model, sc.created_at
             FROM session_compactions sc",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok(SyncSessionCompaction {
                    session_id: r.get(0)?,
                    upto_message_index: r.get(1)?,
                    summary: r.get(2)?,
                    model: r.get(3)?,
                    created_at: r.get(4)?,
                })
            }) {
                for row in rows.flatten() {
                    session_compactions.push(row);
                }
            }
        }
    }

    Ok(SyncBundle {
        schema_version: 2,
        exported_at: chrono::Utc::now().to_rfc3339(),
        device_name: device_name.to_string(),
        included_scope: Some(scope.clone()),
        characters,
        sessions,
        world_books,
        quick_replies,
        user_scripts,
        config_files,
        global_usage,
        session_usage,
        memory_entries,
        session_compactions,
    })
}
