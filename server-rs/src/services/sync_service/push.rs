// 推送前合并对端独有记录。两台设备的 SQLite 行号没有可比性，先统一到本次快照。
use super::{
    media::sha256_hex,
    portable::{merge_index, merge_json},
    SyncBundle, SyncScope,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

fn append_unique<T, K: Eq + std::hash::Hash>(
    local: &mut Vec<T>,
    remote: &mut Vec<T>,
    key: impl Fn(&T) -> K,
) {
    let mut seen: HashSet<_> = local.iter().map(&key).collect();
    local.extend(remote.drain(..).filter(|x| seen.insert(key(x))));
}
fn parse(s: &str) -> Result<Value, String> {
    serde_json::from_str(s).map_err(|_| "远端配置不完整，已停止发布".into())
}

impl SyncBundle {
    pub(super) fn merge_remote(&mut self, old: &mut Self, scope: &SyncScope) -> Result<(), String> {
        if scope.characters_worldbooks {
            append_unique(&mut self.characters, &mut old.characters, |v| v.id.clone());
            append_unique(&mut self.world_books, &mut old.world_books, |v| {
                v.id.clone()
            });
            for (cid, files) in std::mem::take(&mut old.portable.files) {
                let ours = self.portable.files.entry(cid).or_default();
                for (mut path, raw) in files {
                    if ours.get(&path).is_some_and(|content| content != &raw) {
                        path.push_str(&format!(".sync-{}", &sha256_hex(raw.as_bytes())[..12]));
                    }
                    ours.entry(path).or_insert(raw);
                }
            }
        }
        if scope.chats_and_usage {
            self.merge_threads(old)?;
            for (sid, raw) in std::mem::take(&mut old.portable.phone) {
                let slot = self
                    .portable
                    .phone
                    .entry(sid)
                    .or_insert_with(|| raw.clone());
                if *slot != raw {
                    let mut dst = parse(slot)?;
                    let src = parse(&raw)?;
                    if let (Some(dst), Some(src)) = (dst.as_object_mut(), src.as_object()) {
                        for (k, v) in src {
                            if let (Some(Value::Array(rows)), Some(more)) =
                                (dst.get_mut(k), v.as_array())
                            {
                                for item in more {
                                    if !rows.contains(item) {
                                        rows.push(item.clone());
                                    }
                                }
                            } else {
                                dst.entry(k).or_insert_with(|| v.clone());
                            }
                        }
                    }
                    *slot = dst.to_string();
                }
            }
            for (sid, c) in std::mem::take(&mut old.portable.contracts) {
                if !self.portable.contracts.contains_key(&sid) {
                    if let Some(changes) = old.portable.changes.remove(&sid) {
                        self.portable.changes.insert(sid.clone(), changes);
                    }
                    self.portable.contracts.insert(sid, c);
                }
            }
            append_unique(&mut self.session_usage, &mut old.session_usage, |v| {
                v.session_id.clone()
            });
            if let Some(gu) = old.global_usage.take() {
                if let Some(l) = self.global_usage.as_mut() {
                    l.total_prompt = l.total_prompt.max(gu.total_prompt);
                    l.total_completion = l.total_completion.max(gu.total_completion);
                    l.total_tokens = l.total_tokens.max(gu.total_tokens);
                } else {
                    self.global_usage = Some(gu);
                }
            }
        }
        if scope.memory {
            append_unique(&mut self.memory_entries, &mut old.memory_entries, |v| {
                (v.character_id.clone(), v.kind.clone(), v.content.clone())
            });
            append_unique(
                &mut self.session_compactions,
                &mut old.session_compactions,
                |v| (v.session_id.clone(), v.upto_message_index),
            );
        }
        if scope.configs {
            if self.portable.sampling.is_empty() {
                self.portable.sampling = std::mem::take(&mut old.portable.sampling);
            }
            append_unique(&mut self.quick_replies, &mut old.quick_replies, |v| {
                v.name.clone()
            });
            append_unique(&mut self.user_scripts, &mut old.user_scripts, |v| {
                (v.scope.clone(), v.owner_id.clone())
            });
            for (k, v) in std::mem::take(&mut old.config_files) {
                if !super::catalog::configs().any(|file| file == k) {
                    continue;
                }
                if k == "branch_meta.json" && !scope.chats_and_usage {
                    self.config_files.insert(k, v);
                    continue;
                }
                let slot = self.config_files.entry(k).or_insert_with(|| v.clone());
                if *slot != v {
                    let mut dst = parse(slot)?;
                    merge_json(&mut dst, parse(&v)?);
                    *slot = dst.to_string();
                }
            }
            for (id, v) in std::mem::take(&mut old.portable.presets) {
                let slot = self
                    .portable
                    .presets
                    .entry(id.clone())
                    .or_insert_with(|| v.clone());
                if id == "index" && *slot != v {
                    *slot = merge_index(slot, &v, &[])?;
                }
            }
        }
        let (mut vars, rest) = std::mem::take(&mut old.portable.variables)
            .into_iter()
            .partition(|v| super::portable::category(&v.scope, scope));
        old.portable.variables = rest;
        append_unique(&mut self.portable.variables, &mut vars, |v| {
            (v.scope.clone(), v.id.clone())
        });
        Ok(())
    }

    fn merge_threads(&mut self, old: &mut Self) -> Result<(), String> {
        let mut next = self
            .sessions
            .iter()
            .flat_map(|s| &s.messages)
            .filter_map(|m| m.source_id)
            .max()
            .unwrap_or(0);
        let mut mapping = BTreeMap::new();
        // 分叉与拉取共用编号和引用换算。先处理原会话，避免回传的分支先被重复插入。
        let common: Vec<_> = old
            .sessions
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let ours = self.sessions.iter().find(|x| x.id == s.id)?;
                let len = if ours.character_id != s.character_id {
                    0
                } else {
                    ours.messages
                        .iter()
                        .zip(&s.messages)
                        .position(|(l, r)| l.role != r.role || l.content != r.content)?
                        + 1
                };
                Some((i, ours, len))
            })
            .collect();
        for (i, ours, len) in common {
            if old.sessions[i].id != ours.id {
                continue;
            }
            let prefix: Vec<_> = ours
                .messages
                .iter()
                .take(len)
                .map(|m| (m.role.clone(), m.content.clone()))
                .collect();
            let alias = super::reconcile::fork_id(&ours.id, &ours.character_id, &prefix)?;
            old.split_thread(i, len, &alias)?;
        }
        for mut s in std::mem::take(&mut old.sessions) {
            let idx = self.sessions.iter().position(|x| x.id == s.id);
            for (pos, msg) in s.messages.iter_mut().enumerate() {
                let target = match idx
                    .and_then(|i| self.sessions[i].messages.get(pos))
                    .and_then(|m| m.source_id)
                {
                    Some(id) => id,
                    None => {
                        next = next.checked_add(1).ok_or("消息编号超出范围")?;
                        next
                    }
                };
                if let Some(from) = msg.source_id {
                    if mapping.insert(from, (s.id.clone(), target)).is_some() {
                        return Err("远端消息编号重复".into());
                    }
                }
                msg.source_id = Some(target);
            }
            if let Some(i) = idx {
                let l = &mut self.sessions[i];
                for (ours, theirs) in l.messages.iter_mut().zip(&mut s.messages) {
                    ours.extra =
                        super::merge_message_extra_json(&ours.extra, &theirs.extra, false).0;
                    theirs.extra.clone_from(&ours.extra);
                }
                if s.messages.len() > l.messages.len()
                    || (s.messages.len() == l.messages.len() && s.updated_at > l.updated_at)
                {
                    *l = s;
                }
            } else {
                self.sessions.push(s);
            }
        }
        for v in &mut old.portable.variables {
            if v.scope == "message" {
                let Some((_, id)) = v.id.parse().ok().and_then(|x| mapping.get(&x)) else {
                    return Err("远端变量缺少对应消息".into());
                };
                v.id = id.to_string();
            }
        }
        if let Some(raw) = old.config_files.get_mut("branch_meta.json") {
            let mut val = parse(raw)?;
            for meta in val.as_object_mut().ok_or("分支清单格式错误")?.values_mut() {
                if let Some(n) = meta["fork_from_message_id"].as_i64() {
                    let id = mapping
                        .get(&n)
                        .filter(|(sid, _)| Some(sid.as_str()) == meta["parent_session_id"].as_str())
                        .map(|(_, id)| *id);
                    meta["fork_from_message_id"] = Value::from(id);
                }
            }
            *raw = val.to_string();
        }
        Ok(())
    }
}

// 镜像只勾选会话时，旧配置仍采用上次快照的消息编号。只换算同一条消息，不能猜测分支落点。
impl SyncBundle {
    pub(super) fn remap_retained_branches(&self, old: &mut Self) -> Result<(), String> {
        let Some(raw) = old.config_files.get_mut("branch_meta.json") else {
            return Ok(());
        };
        let mut map = parse(raw)?;
        for row in map.as_object_mut().ok_or("分支清单格式错误")?.values_mut() {
            let Some(source) = row["fork_from_message_id"].as_i64() else {
                continue;
            };
            let error = "镜像会破坏未勾选的分支起点，请同时选择配置或使用合并";
            let parent = row["parent_session_id"].as_str().ok_or(error)?;
            let before = old.sessions.iter().find(|s| s.id == parent).ok_or(error)?;
            let after = self
                .sessions
                .iter()
                .find(|s| s.id == parent && s.character_id == before.character_id)
                .ok_or(error)?;
            let pos = before
                .messages
                .iter()
                .position(|m| m.source_id == Some(source))
                .ok_or(error)?;
            let matching = after.messages.get(..=pos).ok_or(error)?;
            if matching
                .iter()
                .zip(&before.messages)
                .any(|(a, b)| a.role != b.role || a.content != b.content)
            {
                return Err(error.into());
            }
            row["fork_from_message_id"] = Value::from(matching[pos].source_id.ok_or(error)?);
        }
        *raw = map.to_string();
        Ok(())
    }

    // 单向推送不改变本机的启用项。发布前单独保留远端同编号的不同版本，写入失败则停止发布。
    pub(super) fn prepare_push(
        &mut self,
        old: Self,
        scope: &SyncScope,
        mirror: bool,
        root: &std::path::Path,
    ) -> Result<usize, String> {
        if mirror {
            self.retain_unselected(old, scope, true)?;
            return Ok(0);
        }
        let mut copies = 0;
        let mut protect = |kind: &str, id: &str, record: Value| -> Result<(), String> {
            let bytes = serde_json::to_vec(&serde_json::json!({"type":kind,"id":id,"data":record}))
                .map_err(|e| e.to_string())?;
            let dest = root.join(format!(
                "backups/sync-conflicts/remote-{kind}-{}.json",
                sha256_hex(&bytes)
            ));
            super::safeguards::check_path(root, &dest)?;
            if !dest.try_exists().map_err(|e| e.to_string())? {
                crate::utils::fs_atomic::write_atomic(&dest, &bytes)
                    .map_err(|_| "无法保存远端差异副本，已停止推送")?;
                copies += 1;
            } else if std::fs::read(&dest).map_err(|_| "无法检查远端差异副本")? != bytes {
                return Err("远端差异副本校验失败，已停止推送".into());
            }
            Ok(())
        };
        if scope.configs {
            for (kind, local, remote) in [
                ("preset", &self.portable.presets, &old.portable.presets),
                ("config", &self.config_files, &old.config_files),
            ] {
                for (id, raw) in remote {
                    if kind == "config" && !super::catalog::configs().any(|name| name == id) {
                        continue;
                    }
                    if let Some(ours) = local.get(id) {
                        if ours != raw && parse(ours)? != parse(raw)? {
                            protect(kind, id, parse(raw)?)?;
                        }
                    }
                }
            }
            if !self.portable.sampling.is_empty()
                && !old.portable.sampling.is_empty()
                && self.portable.sampling != old.portable.sampling
            {
                protect(
                    "sampling",
                    "defaults",
                    serde_json::json!(old.portable.sampling),
                )?;
            }
            for r in &old.quick_replies {
                if self.quick_replies.iter().any(|l| {
                    l.name == r.name
                        && (l.content != r.content || l.label != r.label || l.enabled != r.enabled)
                }) {
                    protect("reply", &r.name, serde_json::json!(r))?;
                }
            }
            for r in &old.user_scripts {
                if self.user_scripts.iter().any(|l| {
                    l.scope == r.scope && l.owner_id == r.owner_id && l.data_json != r.data_json
                }) {
                    protect("script", &r.id, serde_json::json!(r))?;
                }
            }
        }
        if scope.characters_worldbooks {
            for r in &old.characters {
                if self.characters.iter().any(|l| {
                    l.id == r.id
                        && (l.data_raw != r.data_raw
                            || l.name != r.name
                            || l.description != r.description
                            || l.derived_json != r.derived_json
                            || l.chara_name != r.chara_name)
                }) {
                    protect("character", &r.id, serde_json::json!(r))?;
                }
            }
            for r in &old.world_books {
                if self.world_books.iter().any(|l| {
                    l.id == r.id
                        && (l.data_raw != r.data_raw
                            || l.name != r.name
                            || l.enabled != r.enabled
                            || l.character_id != r.character_id)
                }) {
                    protect("world", &r.id, serde_json::json!(r))?;
                }
            }
        }
        if scope.chats_and_usage {
            for r in &old.sessions {
                if self.sessions.iter().any(|l| {
                    l.id == r.id
                        && (l.session_vars != r.session_vars
                            || l.assistant_vars != r.assistant_vars)
                }) {
                    protect(
                        "vars",
                        &r.id,
                        serde_json::json!([r.session_vars, r.assistant_vars]),
                    )?;
                }
            }
            for (id, remote) in &old.portable.contracts {
                if let Some(local) = self.portable.contracts.get(id) {
                    if local != remote {
                        protect(
                            "contract",
                            id,
                            serde_json::json!([remote, old.portable.changes.get(id)]),
                        )?;
                    }
                }
            }
        }
        self.retain_unselected(old, scope, false)?;
        Ok(copies)
    }
}
