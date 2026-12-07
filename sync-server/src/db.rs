//! 单目录 SQLite + 密文块持久化层（零个人信息、支持 2 分钟 rsync 无痛迁机）。

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: String,
    pub username: String,
    pub kdf_salt: String,
    pub kdf_iters: u32,
    pub auth_salt: String,
    pub auth_verifier: String,
    pub recovery_salt: String,
    pub recovery_verifier: String,
    pub wrapped_vault_key: String,
    pub token_version: i64,
    pub quota_bytes: u64,
    pub current_rev: u64,
    pub snapshot_bytes: u64,
    pub media_bytes: u64,
    pub updated_at: String,
    #[allow(dead_code)]
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InviteRow {
    pub code: String,
    pub quota_bytes: u64,
    pub uses_left: i64,
    pub max_uses: i64,
    pub note: String,
    pub created_at: String,
}

pub struct SyncStore {
    data_dir: PathBuf,
    conn: Mutex<Connection>,
}

impl SyncStore {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(data_dir.join("blobs"))
            .map_err(|e| format!("创建 blobs 目录失败: {e}"))?;
        let db_path = data_dir.join("sync.db");
        let conn = Connection::open(&db_path).map_err(|e| format!("打开 sync.db 失败: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;

             CREATE TABLE IF NOT EXISTS users (
               id                TEXT PRIMARY KEY,
               username          TEXT NOT NULL UNIQUE COLLATE NOCASE,
               kdf_salt          TEXT NOT NULL,
               kdf_iters         INTEGER NOT NULL,
               auth_salt         TEXT NOT NULL,
               auth_verifier     TEXT NOT NULL,
               recovery_salt     TEXT NOT NULL,
               recovery_verifier TEXT NOT NULL,
               wrapped_vault_key TEXT NOT NULL,
               token_version     INTEGER NOT NULL DEFAULT 1,
               quota_bytes       INTEGER NOT NULL,
               current_rev       INTEGER NOT NULL DEFAULT 0,
               snapshot_bytes    INTEGER NOT NULL DEFAULT 0,
               media_bytes       INTEGER NOT NULL DEFAULT 0,
               updated_at        TEXT NOT NULL,
               created_at        TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS invites (
               code        TEXT PRIMARY KEY,
               quota_bytes INTEGER NOT NULL,
               uses_left   INTEGER NOT NULL,
               max_uses    INTEGER NOT NULL,
               note        TEXT NOT NULL DEFAULT '',
               created_at  TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS snapshots (
               user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
               rev        INTEGER NOT NULL,
               size_bytes INTEGER NOT NULL,
               sha256     TEXT NOT NULL,
               created_at TEXT NOT NULL,
               PRIMARY KEY (user_id, rev)
             );

             CREATE TABLE IF NOT EXISTS media_blobs (
               user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
               blind_id   TEXT NOT NULL,
               size_bytes INTEGER NOT NULL,
               updated_at TEXT NOT NULL,
               PRIMARY KEY (user_id, blind_id)
             );",
        )
        .map_err(|e| format!("初始化 sync.db 表结构失败: {e}"))?;

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            conn: Mutex::new(conn),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn snapshot_path(&self, user_id: &str, rev: u64) -> PathBuf {
        self.data_dir
            .join("blobs")
            .join(user_id)
            .join("snapshots")
            .join(format!("rev-{rev}.enc"))
    }

    pub fn media_path(&self, user_id: &str, blind_id: &str) -> PathBuf {
        self.data_dir
            .join("blobs")
            .join(user_id)
            .join("media")
            .join(format!("{blind_id}.enc"))
    }

    pub fn user_blob_dir(&self, user_id: &str) -> PathBuf {
        self.data_dir.join("blobs").join(user_id)
    }

    pub fn write_blob_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建密文目录失败: {e}"))?;
        }
        let tmp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        std::fs::write(&tmp, data).map_err(|e| format!("写入临时密文失败: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("原子替换密文失败: {e}")
        })
    }

    pub fn get_user_by_username(&self, username: &str) -> Result<Option<UserRow>, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT id, username, kdf_salt, kdf_iters, auth_salt, auth_verifier,
                    recovery_salt, recovery_verifier, wrapped_vault_key, token_version,
                    quota_bytes, current_rev, snapshot_bytes, media_bytes, updated_at, created_at
             FROM users WHERE username = ?1",
            params![username],
            row_to_user,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn get_user_by_id(&self, user_id: &str) -> Result<Option<UserRow>, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT id, username, kdf_salt, kdf_iters, auth_salt, auth_verifier,
                    recovery_salt, recovery_verifier, wrapped_vault_key, token_version,
                    quota_bytes, current_rev, snapshot_bytes, media_bytes, updated_at, created_at
             FROM users WHERE id = ?1",
            params![user_id],
            row_to_user,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_user(
        &self,
        username: &str,
        kdf_salt: &str,
        kdf_iters: u32,
        auth_salt: &str,
        auth_verifier: &str,
        recovery_salt: &str,
        recovery_verifier: &str,
        wrapped_vault_key: &str,
        default_quota_bytes: u64,
        invite_code: Option<&str>,
        require_invite: bool,
    ) -> Result<UserRow, String> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        let exists: bool = tx
            .query_row(
                "SELECT 1 FROM users WHERE username = ?1",
                params![username],
                |_| Ok(true),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or(false);
        if exists {
            return Err("用户名已被占用".into());
        }

        let mut quota_bytes = default_quota_bytes;
        let code_trimmed = invite_code.map(str::trim).filter(|s| !s.is_empty());
        if require_invite {
            let Some(code) = code_trimmed else {
                return Err("当前同步节点开启了邀请码注册，请填写有效邀请码".into());
            };
            let inv: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT quota_bytes, uses_left FROM invites WHERE code = ?1",
                    params![code],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some((inv_quota, uses_left)) = inv else {
                return Err("邀请码不存在或已失效".into());
            };
            if uses_left <= 0 {
                return Err("该邀请码已达到使用次数上限".into());
            }
            tx.execute(
                "UPDATE invites SET uses_left = uses_left - 1 WHERE code = ?1",
                params![code],
            )
            .map_err(|e| e.to_string())?;
            quota_bytes = inv_quota.max(0) as u64;
        } else if let Some(code) = code_trimmed {
            // 开放模式下如附带有效邀请码，同样允许继承邀请码定制配额
            let inv: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT quota_bytes, uses_left FROM invites WHERE code = ?1",
                    params![code],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some((inv_quota, uses_left)) = inv {
                if uses_left > 0 {
                    tx.execute(
                        "UPDATE invites SET uses_left = uses_left - 1 WHERE code = ?1",
                        params![code],
                    )
                    .map_err(|e| e.to_string())?;
                    quota_bytes = inv_quota.max(0) as u64;
                }
            }
        }

        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO users (
                id, username, kdf_salt, kdf_iters, auth_salt, auth_verifier,
                recovery_salt, recovery_verifier, wrapped_vault_key,
                token_version, quota_bytes, current_rev, snapshot_bytes, media_bytes,
                updated_at, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, 0, 0, 0, ?11, ?11)",
            params![
                &id,
                username,
                kdf_salt,
                kdf_iters as i64,
                auth_salt,
                auth_verifier,
                recovery_salt,
                recovery_verifier,
                wrapped_vault_key,
                quota_bytes as i64,
                &now
            ],
        )
        .map_err(|e| format!("创建账号失败: {e}"))?;

        tx.commit().map_err(|e| e.to_string())?;

        Ok(UserRow {
            id,
            username: username.to_string(),
            kdf_salt: kdf_salt.to_string(),
            kdf_iters,
            auth_salt: auth_salt.to_string(),
            auth_verifier: auth_verifier.to_string(),
            recovery_salt: recovery_salt.to_string(),
            recovery_verifier: recovery_verifier.to_string(),
            wrapped_vault_key: wrapped_vault_key.to_string(),
            token_version: 1,
            quota_bytes,
            current_rev: 0,
            snapshot_bytes: 0,
            media_bytes: 0,
            updated_at: now.clone(),
            created_at: now,
        })
    }

    pub fn update_credentials(
        &self,
        user_id: &str,
        new_kdf_salt: &str,
        new_kdf_iters: u32,
        new_auth_salt: &str,
        new_auth_verifier: &str,
        new_wrapped_vault_key: &str,
    ) -> Result<UserRow, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE users
             SET kdf_salt = ?1, kdf_iters = ?2, auth_salt = ?3, auth_verifier = ?4,
                 wrapped_vault_key = ?5, token_version = token_version + 1, updated_at = ?6
             WHERE id = ?7",
            params![
                new_kdf_salt,
                new_kdf_iters as i64,
                new_auth_salt,
                new_auth_verifier,
                new_wrapped_vault_key,
                &now,
                user_id
            ],
        )
        .map_err(|e| format!("更新凭证失败: {e}"))?;
        conn.query_row(
            "SELECT id, username, kdf_salt, kdf_iters, auth_salt, auth_verifier,
                    recovery_salt, recovery_verifier, wrapped_vault_key, token_version,
                    quota_bytes, current_rev, snapshot_bytes, media_bytes, updated_at, created_at
             FROM users WHERE id = ?1",
            params![user_id],
            row_to_user,
        )
        .map_err(|e| e.to_string())
    }

    pub fn total_storage_bytes(&self) -> Result<u64, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let snap_sum: i64 = conn
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM snapshots", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let media_sum: i64 = conn
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM media_blobs", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        Ok((snap_sum.max(0) + media_sum.max(0)) as u64)
    }

    pub fn list_media_ids(&self, user_id: &str) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn
            .prepare("SELECT blind_id FROM media_blobs WHERE user_id = ?1 ORDER BY blind_id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![user_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    /// 原子提交新快照版本（带 If-Match 乐观锁、单账号配额 + 全站总盘红线校验、自动保留最近 `keep_snapshots` 代）。
    pub fn commit_snapshot(
        &self,
        user_id: &str,
        expected_rev: u64,
        data: &[u8],
        sha256: &str,
        max_total_bytes: u64,
        keep_snapshots: usize,
    ) -> Result<(u64, u64, u64, Vec<u64>), SnapshotError> {
        let keep = keep_snapshots.max(1);
        let new_size = data.len() as u64;

        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction().map_err(|e| SnapshotError::Internal(e.to_string()))?;

        let (current_rev, quota_bytes, old_snap_bytes, media_bytes): (i64, i64, i64, i64) = tx
            .query_row(
                "SELECT current_rev, quota_bytes, snapshot_bytes, media_bytes FROM users WHERE id = ?1",
                params![user_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|e| SnapshotError::Internal(e.to_string()))?;

        if current_rev as u64 != expected_rev {
            return Err(SnapshotError::Conflict(current_rev as u64));
        }

        // 配额按「最新一代有效快照 + 媒体」计费，避免更新覆盖快照时双倍占用配额
        let effective_used = new_size + media_bytes.max(0) as u64;
        if effective_used > quota_bytes.max(0) as u64 {
            return Err(SnapshotError::QuotaExceeded {
                used: effective_used,
                quota: quota_bytes.max(0) as u64,
            });
        }

        // 全站总盘红线按当前总存储增量估算
        let snap_sum: i64 = tx
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM snapshots", [], |r| r.get(0))
            .map_err(|e| SnapshotError::Internal(e.to_string()))?;
        let media_sum: i64 = tx
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM media_blobs", [], |r| r.get(0))
            .map_err(|e| SnapshotError::Internal(e.to_string()))?;
        let cur_total = (snap_sum.max(0) + media_sum.max(0)) as u64;
        let next_total = cur_total.saturating_sub(old_snap_bytes.max(0) as u64) + new_size;
        if next_total > max_total_bytes {
            return Err(SnapshotError::TotalStorageFull);
        }

        let next_rev = (current_rev as u64) + 1;
        let dest = self.snapshot_path(user_id, next_rev);
        Self::write_blob_atomic(&dest, data).map_err(SnapshotError::Internal)?;

        let now = chrono::Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO snapshots (user_id, rev, size_bytes, sha256, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![user_id, next_rev as i64, new_size as i64, sha256, &now],
        )
        .map_err(|e| SnapshotError::Internal(e.to_string()))?;

        // 裁剪超过 keep 代的旧快照
        let all_revs: Vec<u64> = {
            let mut st = tx
                .prepare("SELECT rev FROM snapshots WHERE user_id = ?1 ORDER BY rev DESC")
                .map_err(|e| SnapshotError::Internal(e.to_string()))?;
            let rows = st
                .query_map(params![user_id], |r| r.get::<_, i64>(0))
                .map_err(|e| SnapshotError::Internal(e.to_string()))?;
            rows.flatten().map(|v| v.max(0) as u64).collect()
        };
        let mut pruned_revs = Vec::new();
        for old_rev in all_revs.into_iter().skip(keep) {
            tx.execute(
                "DELETE FROM snapshots WHERE user_id = ?1 AND rev = ?2",
                params![user_id, old_rev as i64],
            )
            .map_err(|e| SnapshotError::Internal(e.to_string()))?;
            pruned_revs.push(old_rev);
        }

        tx.execute(
            "UPDATE users SET current_rev = ?1, snapshot_bytes = ?2, updated_at = ?3 WHERE id = ?4",
            params![next_rev as i64, new_size as i64, &now, user_id],
        )
        .map_err(|e| SnapshotError::Internal(e.to_string()))?;

        tx.commit().map_err(|e| SnapshotError::Internal(e.to_string()))?;

        // 事务提交后再删被裁剪的旧密文文件
        for old_rev in &pruned_revs {
            let _ = std::fs::remove_file(self.snapshot_path(user_id, *old_rev));
        }

        Ok((next_rev, effective_used, quota_bytes.max(0) as u64, pruned_revs))
    }

    /// 原子上传单个加密媒体块（带单账号配额 + 全站总盘红线校验）。
    pub fn put_media_blob(
        &self,
        user_id: &str,
        blind_id: &str,
        data: &[u8],
        max_total_bytes: u64,
    ) -> Result<(u64, u64), SnapshotError> {
        let new_size = data.len() as u64;
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction().map_err(|e| SnapshotError::Internal(e.to_string()))?;

        let (quota_bytes, snapshot_bytes, media_bytes): (i64, i64, i64) = tx
            .query_row(
                "SELECT quota_bytes, snapshot_bytes, media_bytes FROM users WHERE id = ?1",
                params![user_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|e| SnapshotError::Internal(e.to_string()))?;

        let existing_size: u64 = tx
            .query_row(
                "SELECT size_bytes FROM media_blobs WHERE user_id = ?1 AND blind_id = ?2",
                params![user_id, blind_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(|e| SnapshotError::Internal(e.to_string()))?
            .unwrap_or(0)
            .max(0) as u64;

        let next_media_bytes = (media_bytes.max(0) as u64).saturating_sub(existing_size) + new_size;
        let next_used = snapshot_bytes.max(0) as u64 + next_media_bytes;
        if next_used > quota_bytes.max(0) as u64 {
            return Err(SnapshotError::QuotaExceeded {
                used: next_used,
                quota: quota_bytes.max(0) as u64,
            });
        }

        let snap_sum: i64 = tx
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM snapshots", [], |r| r.get(0))
            .map_err(|e| SnapshotError::Internal(e.to_string()))?;
        let media_sum: i64 = tx
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM media_blobs", [], |r| r.get(0))
            .map_err(|e| SnapshotError::Internal(e.to_string()))?;
        let cur_total = (snap_sum.max(0) + media_sum.max(0)) as u64;
        let next_total = cur_total.saturating_sub(existing_size) + new_size;
        if next_total > max_total_bytes {
            return Err(SnapshotError::TotalStorageFull);
        }

        let dest = self.media_path(user_id, blind_id);
        Self::write_blob_atomic(&dest, data).map_err(SnapshotError::Internal)?;

        let now = chrono::Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO media_blobs (user_id, blind_id, size_bytes, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(user_id, blind_id) DO UPDATE SET size_bytes = excluded.size_bytes, updated_at = excluded.updated_at",
            params![user_id, blind_id, new_size as i64, &now],
        )
        .map_err(|e| SnapshotError::Internal(e.to_string()))?;

        tx.execute(
            "UPDATE users SET media_bytes = ?1, updated_at = ?2 WHERE id = ?3",
            params![next_media_bytes as i64, &now, user_id],
        )
        .map_err(|e| SnapshotError::Internal(e.to_string()))?;

        tx.commit().map_err(|e| SnapshotError::Internal(e.to_string()))?;
        Ok((next_used, quota_bytes.max(0) as u64))
    }

    pub fn delete_media_blob(&self, user_id: &str, blind_id: &str) -> Result<(bool, u64), String> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let deleted = tx
            .execute(
                "DELETE FROM media_blobs WHERE user_id = ?1 AND blind_id = ?2",
                params![user_id, blind_id],
            )
            .map_err(|e| e.to_string())?;
        let media_bytes: i64 = tx
            .query_row(
                "SELECT COALESCE(SUM(size_bytes), 0) FROM media_blobs WHERE user_id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let snap_bytes: i64 = tx
            .query_row(
                "SELECT snapshot_bytes FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE users SET media_bytes = ?1 WHERE id = ?2",
            params![media_bytes, user_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        if deleted > 0 {
            let _ = std::fs::remove_file(self.media_path(user_id, blind_id));
        }
        Ok((deleted > 0, (snap_bytes.max(0) + media_bytes.max(0)) as u64))
    }

    /// 清理不在 `keep_ids` 中的孤立媒体（若 `keep_ids` 为空则清空全部云端媒体）。
    pub fn gc_media_blobs(
        &self,
        user_id: &str,
        keep_ids: &std::collections::HashSet<String>,
    ) -> Result<(usize, u64, u64), String> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let rows: Vec<(String, i64)> = {
            let mut st = tx
                .prepare("SELECT blind_id, size_bytes FROM media_blobs WHERE user_id = ?1")
                .map_err(|e| e.to_string())?;
            let mapped = st
                .query_map(params![user_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| e.to_string())?;
            mapped.flatten().collect()
        };
        let mut to_remove = Vec::new();
        let mut freed = 0u64;
        for (bid, sz) in rows {
            if !keep_ids.contains(&bid) {
                tx.execute(
                    "DELETE FROM media_blobs WHERE user_id = ?1 AND blind_id = ?2",
                    params![user_id, &bid],
                )
                .map_err(|e| e.to_string())?;
                freed += sz.max(0) as u64;
                to_remove.push(bid);
            }
        }
        let media_bytes: i64 = tx
            .query_row(
                "SELECT COALESCE(SUM(size_bytes), 0) FROM media_blobs WHERE user_id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let snap_bytes: i64 = tx
            .query_row(
                "SELECT snapshot_bytes FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE users SET media_bytes = ?1 WHERE id = ?2",
            params![media_bytes, user_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;

        for bid in &to_remove {
            let _ = std::fs::remove_file(self.media_path(user_id, bid));
        }
        Ok((to_remove.len(), freed, (snap_bytes.max(0) + media_bytes.max(0)) as u64))
    }

    // ===== 管理员 CLI 方法 =====

    pub fn create_invite(
        &self,
        code: &str,
        quota_bytes: u64,
        uses: i64,
        note: &str,
    ) -> Result<InviteRow, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO invites (code, quota_bytes, uses_left, max_uses, note, created_at)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5)",
            params![code, quota_bytes as i64, uses, note, &now],
        )
        .map_err(|e| format!("写入邀请码失败: {e}"))?;
        Ok(InviteRow {
            code: code.to_string(),
            quota_bytes,
            uses_left: uses,
            max_uses: uses,
            note: note.to_string(),
            created_at: now,
        })
    }

    pub fn list_invites(&self) -> Result<Vec<InviteRow>, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = conn
            .prepare("SELECT code, quota_bytes, uses_left, max_uses, note, created_at FROM invites ORDER BY created_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| {
                Ok(InviteRow {
                    code: r.get(0)?,
                    quota_bytes: r.get::<_, i64>(1)?.max(0) as u64,
                    uses_left: r.get(2)?,
                    max_uses: r.get(3)?,
                    note: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn set_user_quota(&self, username: &str, quota_bytes: u64) -> Result<bool, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let updated = conn
            .execute(
                "UPDATE users SET quota_bytes = ?1 WHERE username = ?2",
                params![quota_bytes as i64, username],
            )
            .map_err(|e| e.to_string())?;
        Ok(updated > 0)
    }

    pub fn list_users(&self) -> Result<Vec<UserRow>, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = conn
            .prepare(
                "SELECT id, username, kdf_salt, kdf_iters, auth_salt, auth_verifier,
                        recovery_salt, recovery_verifier, wrapped_vault_key, token_version,
                        quota_bytes, current_rev, snapshot_bytes, media_bytes, updated_at, created_at
                 FROM users ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = st.query_map([], row_to_user).map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_user(&self, username: &str) -> Result<bool, String> {
        let user = self.get_user_by_username(username)?;
        let Some(u) = user else {
            return Ok(false);
        };
        {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            conn.execute("DELETE FROM users WHERE id = ?1", params![&u.id])
                .map_err(|e| e.to_string())?;
        }
        let _ = std::fs::remove_dir_all(self.user_blob_dir(&u.id));
        Ok(true)
    }
}

pub enum SnapshotError {
    Conflict(u64),
    QuotaExceeded { used: u64, quota: u64 },
    TotalStorageFull,
    Internal(String),
}

fn row_to_user(r: &rusqlite::Row<'_>) -> rusqlite::Result<UserRow> {
    Ok(UserRow {
        id: r.get(0)?,
        username: r.get(1)?,
        kdf_salt: r.get(2)?,
        kdf_iters: r.get::<_, i64>(3)?.max(100_000) as u32,
        auth_salt: r.get(4)?,
        auth_verifier: r.get(5)?,
        recovery_salt: r.get(6)?,
        recovery_verifier: r.get(7)?,
        wrapped_vault_key: r.get(8)?,
        token_version: r.get(9)?,
        quota_bytes: r.get::<_, i64>(10)?.max(0) as u64,
        current_rev: r.get::<_, i64>(11)?.max(0) as u64,
        snapshot_bytes: r.get::<_, i64>(12)?.max(0) as u64,
        media_bytes: r.get::<_, i64>(13)?.max(0) as u64,
        updated_at: r.get(14)?,
        created_at: r.get(15)?,
    })
}
