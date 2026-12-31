//! 单聊删除、群聊删除和群转单聊共用一条提交路径。
//! 群配置保存在 JSON，正文保存在 SQLite。先暂存可回放的旧群配置，
//! 再提交数据库。若在两步之间退出，启动时以数据库最终归属完成恢复。
use super::{GroupChatConfig, GroupChatService};
use crate::models::db::{now_iso, Db};
use crate::services::session_service::SessionService;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct PendingClose {
    group: GroupChatConfig,
    next_owner: Option<String>,
}

#[derive(Debug)]
pub(crate) enum CloseError {
    Missing,
    InvalidMember,
    Storage(String),
}

impl From<rusqlite::Error> for CloseError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Storage(e.to_string())
    }
}

impl GroupChatService {
    pub(crate) fn recover_close(&mut self, db: &Db) -> Result<(), String> {
        let Some(ref pending) = self.store.pending_close else {
            return Ok(());
        };
        let owner: Option<String> = db
            .write()
            .query_row(
                "SELECT character_id FROM sessions WHERE id=?1",
                [&pending.group.session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if owner.is_some() && owner != pending.next_owner {
            self.store
                .groups
                .insert(pending.group.session_id.clone(), pending.group.clone());
        }
        self.store.pending_close = None;
        self.save()
    }

    pub(crate) fn close_session(
        &mut self,
        db: &Db,
        sid: &str,
        group_only: bool,
        delete: bool,
        keep: Option<&str>,
    ) -> Result<Option<String>, CloseError> {
        let group = self.get(sid);
        if group_only && group.is_none() {
            return Err(CloseError::Missing);
        }
        let mut conn = db.write();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let owner: String = tx
            .query_row(
                "SELECT character_id FROM sessions WHERE id=?1",
                [sid],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(CloseError::Missing)?;
        let next = if delete {
            SessionService::delete_in_transaction(&tx, sid)?;
            None
        } else {
            let Some(config) = &group else {
                return Err(CloseError::Missing);
            };
            let chosen = keep.unwrap_or(&owner);
            if !config.member_ids.iter().any(|id| id == chosen)
                || !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM characters WHERE id=?1)",
                    [chosen],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Err(CloseError::InvalidMember);
            }
            if chosen != owner
                && tx.execute(
                    "UPDATE sessions SET character_id=?1, updated_at=?2 WHERE id=?3",
                    params![chosen, now_iso(), sid],
                )? != 1
            {
                return Err(CloseError::Missing);
            }
            Some(chosen.to_owned())
        };
        let Some(old) = group else {
            tx.commit()?;
            return Ok(next);
        };
        self.store.groups.remove(sid);
        // 已归属到所选角色时，唯一的实际更新是原子替换群配置。
        let changed = next.as_deref() != Some(owner.as_str());
        if changed {
            self.store.pending_close = Some(PendingClose {
                group: old.clone(),
                next_owner: next.clone(),
            });
        }
        if let Err(e) = self.save() {
            self.store.pending_close = None;
            self.store.groups.insert(sid.to_owned(), old);
            return Err(CloseError::Storage(e));
        }
        if let Err(e) = tx.commit() {
            self.store.pending_close = None;
            self.store.groups.insert(sid.to_owned(), old);
            self.save().map_err(CloseError::Storage)?;
            return Err(e.into());
        }
        if self.store.pending_close.take().is_some() && self.save().is_err() {
            // 提交已经完成，磁盘还有恢复标记，重启后可按最终归属清掉。
            tracing::warn!("群聊变更已保存，恢复标记将在下次打开资料时清理");
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    fn setup() -> (TempDataDir, Db, GroupChatService, GroupChatConfig) {
        let dir = TempDataDir::new("session-close");
        let db = Db::open(&dir.join("kedai.db"), &dir).unwrap();
        db.write().execute_batch("
            INSERT INTO characters(id,name,chara_name,description,file_path,data_raw,created_at)
                VALUES('a','A','A','','a','{}',''),('b','B','B','','b','{}','');
            INSERT INTO sessions(id,character_id,title,created_at,updated_at) VALUES('s','a','test','','');
            INSERT INTO messages(id,session_id,role,content,created_at) VALUES(1,'s','assistant','test','');
            INSERT INTO scope_variables VALUES('message','1','{}',''),('chat','s','{}','');
        ").unwrap();
        let mut service = GroupChatService::load(&dir);
        let group = service
            .upsert(
                serde_json::from_value(serde_json::json!({
                    "session_id":"s","member_ids":["a","b"],"name":"test"
                }))
                .unwrap(),
            )
            .unwrap();
        (dir, db, service, group)
    }

    #[test]
    fn failed_delete_preserves_group_variables_and_messages() {
        let (dir, db, mut groups, _) = setup();
        db.write().execute_batch("CREATE TRIGGER fault BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
        assert!(matches!(
            groups.close_session(&db, "s", true, true, None),
            Err(CloseError::Storage(_))
        ));
        assert!(groups.get("s").is_some());
        assert!(GroupChatService::load(&dir).get("s").is_some());
        assert_eq!(
            db.write()
                .query_row("SELECT COUNT(*) FROM scope_variables", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            db.write()
                .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn restart_recovers_only_uncommitted_group_change() {
        for committed in [false, true] {
            let (dir, db, mut groups, group) = setup();
            groups.store.groups.remove("s");
            groups.store.pending_close = Some(PendingClose {
                group,
                next_owner: Some("b".into()),
            });
            groups.save().unwrap();
            if committed {
                db.write()
                    .execute("UPDATE sessions SET character_id='b' WHERE id='s'", [])
                    .unwrap();
            }
            let mut loaded = GroupChatService::load(&dir);
            loaded.recover_close(&db).unwrap();
            assert_eq!(loaded.get("s").is_some(), !committed);
            assert!(GroupChatService::load(&dir).store.pending_close.is_none());
        }
    }

    #[test]
    fn failed_config_save_rolls_back_session_and_speaker() {
        let (_dir, db, mut groups, _) = setup();
        groups.data_dir = groups.data_dir.join(super::super::GROUP_CHATS_FILE);
        assert!(groups.set_next_speaker("s", Some("b".into())).is_err());
        assert!(groups.get("s").unwrap().next_speaker_id.is_none());
        assert!(groups
            .close_session(&db, "s", true, false, Some("b"))
            .is_err());
        assert!(groups.get("s").is_some());
        assert_eq!(
            db.write()
                .query_row(
                    "SELECT character_id FROM sessions WHERE id='s'",
                    [],
                    |row| row.get::<_, String>(0)
                )
                .unwrap(),
            "a"
        );
    }
}
