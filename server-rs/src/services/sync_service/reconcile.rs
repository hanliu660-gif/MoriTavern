// 会话以消息序列判断是否分叉。时间戳只决定元数据，不允许新时间戳截断另一端的续写。
use super::{media::sha256_hex, SyncBundle, SyncScope};
use rusqlite::Connection;
use serde_json::Value;
use std::borrow::Cow;

pub(super) fn preserve_forks<'a>(
    db: &Connection,
    b: &'a SyncBundle,
    scope: &SyncScope,
) -> Result<Cow<'a, SyncBundle>, String> {
    let mut incoming = Cow::Borrowed(b);
    if !scope.chats_and_usage {
        return Ok(incoming);
    }
    use rusqlite::OptionalExtension;
    let mut owner = db
        .prepare("SELECT character_id FROM sessions WHERE id=?1")
        .map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT role,content FROM messages WHERE session_id=?1 ORDER BY id")
        .map_err(|e| e.to_string())?;
    for (idx, s) in b.sessions.iter().enumerate() {
        if incoming.sessions[idx].id != s.id {
            continue;
        }
        let Some(character) = owner
            .query_row([&s.id], |r| r.get::<_, String>(0))
            .optional()
            .map_err(|e| e.to_string())?
        else {
            continue;
        };
        let mut local = stmt.query([&s.id]).map_err(|e| e.to_string())?;
        let mut prefix = Vec::new();
        let mut divergent = character != s.character_id;
        if !divergent {
            for m in &s.messages {
                let Some(row) = local.next().map_err(|e| e.to_string())? else {
                    break;
                };
                let role = row.get::<_, String>(0).map_err(|e| e.to_string())?;
                let content = row.get::<_, String>(1).map_err(|e| e.to_string())?;
                divergent = role != m.role || content != m.content;
                prefix.push((role, content));
                if divergent {
                    break;
                }
            }
        }
        if divergent {
            let ours = fork_id(&s.id, &character, &prefix)?;
            incoming.to_mut().split_thread(idx, prefix.len(), &ours)?;
        }
    }
    Ok(incoming)
}

// 只取共同前缀和第一条分歧消息。同一分支继续写入后，编号仍保持不变。
pub(super) fn fork_id(
    id: &str,
    character: &str,
    prefix: &[(String, String)],
) -> Result<String, String> {
    let hash =
        sha256_hex(&serde_json::to_vec(&(id, character, prefix)).map_err(|e| e.to_string())?);
    Ok(format!("sync-{}", &hash[..32]))
}

impl SyncBundle {
    pub(super) fn split_thread(
        &mut self,
        idx: usize,
        len: usize,
        ours: &str,
    ) -> Result<(), String> {
        let s = &self.sessions[idx];
        let from = s.id.clone();
        let prefix: Vec<_> = s
            .messages
            .iter()
            .take(len)
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect();
        let id = fork_id(&from, &s.character_id, &prefix)?;
        if self.sessions.iter().any(|s| s.id == id) {
            return Err("会话分支编号冲突，已停止覆盖".into());
        }
        self.sessions[idx].id = id.clone();
        self.sessions[idx].title.push_str("（同步分支）");
        self.move_references(&from, &id)?;
        // 对端已经收过我方分支时，将它映回本机原会话，避免每轮产生重复副本。
        if let Some(other) = self.sessions.iter_mut().find(|s| s.id == ours) {
            other.id = from.clone();
            if let Some(title) = other.title.strip_suffix("（同步分支）") {
                other.title = title.to_owned();
            }
            self.move_references(ours, &from)?;
        }
        Ok(())
    }
}

impl SyncScope {
    pub fn includes_media(&self, rel: &str) -> bool {
        (self.avatars && rel.starts_with("avatars/"))
            || (self.gallery_images && rel.starts_with("images/"))
    }
    pub fn with_media(&self, enabled: bool) -> Self {
        Self {
            avatars: enabled && self.avatars,
            gallery_images: enabled && self.gallery_images,
            ..self.clone()
        }
    }
}

impl SyncBundle {
    pub(super) fn move_references(&mut self, from: &str, id: &str) -> Result<(), String> {
        for u in &mut self.session_usage {
            if u.session_id == from {
                u.session_id = id.to_owned();
            }
        }
        for c in &mut self.session_compactions {
            if c.session_id == from {
                c.session_id = id.to_owned();
            }
        }
        for m in &mut self.memory_entries {
            if m.source_session_id.as_deref() == Some(from) {
                m.source_session_id = Some(id.to_owned());
            }
        }
        self.portable.move_session(from, id);
        for name in ["branch_meta.json", "author_notes.json"] {
            if let Some(raw) = self.config_files.get_mut(name) {
                let mut json: Value = serde_json::from_str(raw).map_err(|_| "会话配置格式错误")?;
                if let Some(map) = json.as_object_mut() {
                    if let Some(row) = map.remove(from) {
                        map.insert(id.to_owned(), row);
                    }
                    if name == "branch_meta.json" {
                        for row in map.values_mut() {
                            if row["parent_session_id"] == from {
                                row["parent_session_id"] = Value::String(id.to_owned());
                            }
                        }
                    }
                }
                *raw = json.to_string();
            }
        }
        Ok(())
    }

    // 单向推送也要先带回未选范围。保留来源端声明的缺失范围，防止下一台镜像误删。
    pub(super) fn retain_unselected(
        &mut self,
        mut old: Self,
        scope: &SyncScope,
        mirror: bool,
    ) -> Result<(), String> {
        if old.schema_version > self.schema_version {
            return Err("远端快照版本较新，已停止覆盖".into());
        }
        if mirror && old.included_scope.is_none() {
            return Err("旧远端快照未声明同步范围，请先合并后再使用镜像".into());
        }
        // 老端可能保留已退役的工作流等配置，未选配置时也只能转发允许的配置。
        old.config_files
            .retain(|key, _| super::catalog::configs().any(|name| name == key));
        if !scope.chats_and_usage && scope.configs {
            if let Some(branches) = old.config_files.remove("branch_meta.json") {
                self.config_files
                    .insert("branch_meta.json".into(), branches);
            }
        }
        if mirror && scope.chats_and_usage && !scope.configs {
            self.remap_retained_branches(&mut old)?;
        }
        if !mirror {
            self.merge_remote(&mut old, scope)?;
        }
        let sent = old.included_scope.unwrap_or(SyncScope {
            characters_worldbooks: !old.characters.is_empty() || !old.world_books.is_empty(),
            chats_and_usage: !old.sessions.is_empty(),
            configs: !old.config_files.is_empty()
                || !old.quick_replies.is_empty()
                || !old.user_scripts.is_empty(),
            memory: !old.memory_entries.is_empty() || !old.session_compactions.is_empty(),
            avatars: false,
            gallery_images: false,
        });
        self.included_scope = Some(SyncScope {
            characters_worldbooks: scope.characters_worldbooks || sent.characters_worldbooks,
            chats_and_usage: scope.chats_and_usage || sent.chats_and_usage,
            configs: scope.configs || sent.configs,
            memory: scope.memory || sent.memory,
            avatars: scope.avatars || sent.avatars,
            gallery_images: scope.gallery_images || sent.gallery_images,
        });
        if !scope.characters_worldbooks {
            self.characters = old.characters;
            self.world_books = old.world_books;
        }
        if !scope.chats_and_usage {
            self.sessions = old.sessions;
            self.global_usage = old.global_usage;
            self.session_usage = old.session_usage;
        }
        if !scope.memory {
            self.memory_entries = old.memory_entries;
            self.session_compactions = old.session_compactions;
        }
        if !scope.configs {
            self.config_files = old.config_files;
            self.quick_replies = old.quick_replies;
            self.user_scripts = old.user_scripts;
        }
        // 全部便携资料都由本端完整导出时，可将旧版远端升级为可镜像的快照。
        if (!sent.configs || scope.configs)
            && (!sent.characters_worldbooks || scope.characters_worldbooks)
            && (!sent.chats_and_usage || scope.chats_and_usage)
        {
            old.portable.complete = true;
        }
        self.portable.retain_unselected(old.portable, scope);
        Ok(())
    }
}

// 本机只记录上次共同版本的摘要。两端均已改动时留下两份，避免用设备时钟猜测胜者。
pub(super) fn accept_edit<T: serde::Serialize>(
    tx: &Connection,
    files: &mut super::safeguards::FileChanges<'_>,
    kind: &str,
    id: &str,
    previous: Option<Value>,
    incoming: Value,
    record: &T,
) -> Result<bool, String> {
    use rusqlite::{params, OptionalExtension};
    let hash = sha256_hex(incoming.to_string().as_bytes());
    if let Some(local) = previous {
        let local_hash = sha256_hex(local.to_string().as_bytes());
        let known = tx
            .query_row(
                "SELECT digest FROM sync_item_versions WHERE kind=?1 AND item_id=?2",
                params![kind, id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if local_hash != hash && known.as_ref() != Some(&local_hash) {
            if known.as_ref() != Some(&hash) {
                let value = serde_json::to_vec(record).map_err(|e| e.to_string())?;
                let file = format!("backups/sync-conflicts/{kind}-{}.json", sha256_hex(&value));
                files.write(&file, Some(&value))?;
                files.conflicts += 1;
            }
            return Ok(false);
        }
        if local_hash == hash {
            tx.execute(
                "INSERT OR REPLACE INTO sync_item_versions VALUES(?1,?2,?3)",
                params![kind, id, hash],
            )
            .map_err(|e| e.to_string())?;
            return Ok(false);
        }
    }
    tx.execute(
        "INSERT OR REPLACE INTO sync_item_versions VALUES(?1,?2,?3)",
        params![kind, id, hash],
    )
    .map_err(|e| e.to_string())?;
    Ok(true)
}
