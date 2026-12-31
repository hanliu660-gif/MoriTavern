// 便携资料清单。仅列举业务文件和业务列，设备连接、脚本授权和运行目录不参与传输。
use super::{
    safeguards::{safe_name, FileChanges},
    SyncBundle, SyncCharacter, SyncScope, SyncSession,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Portable {
    pub complete: bool,
    pub sampling: BTreeMap<String, Value>,
    pub presets: BTreeMap<String, String>,
    pub phone: BTreeMap<String, String>,
    pub files: BTreeMap<String, BTreeMap<String, String>>,
    pub variables: Vec<Variable>,
    pub contracts: BTreeMap<String, Contract>,
    pub changes: BTreeMap<String, Vec<Change>>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Variable {
    pub(super) scope: String,
    pub(super) id: String,
    raw: String,
    updated: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Contract {
    version: i64,
    data: String,
    meta: String,
    seq: i64,
    hash: String,
    updated: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    seq: i64,
    turn: i64,
    entry: String,
    created: String,
}

pub(super) fn category(s: &str, scope: &SyncScope) -> bool {
    match s {
        "message" | "chat" => scope.chats_and_usage,
        "character" => scope.characters_worldbooks,
        "global" | "script" | "extension" | "preset" => scope.configs,
        _ => false,
    }
}
fn read_json(path: &Path) -> Result<Option<String>, String> {
    if path.is_symlink() || path.parent().is_some_and(Path::is_symlink) {
        return Err("同步目录不支持链接文件".into());
    }
    match fs::read_to_string(path) {
        Ok(s) => {
            serde_json::from_str::<Value>(&s).map_err(|_| "资料 JSON 格式有误，请检查后同步")?;
            Ok(Some(s))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("读取同步资料失败：{e}")),
    }
}
fn phone_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
fn preset_ids(index: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(index).map_err(|_| "无效的预设索引")?;
    let mut ids = Vec::new();
    for item in value["items"].as_array().ok_or("预设索引缺少内容列表")? {
        let id = item["id"]
            .as_str()
            .filter(|s| safe_name(s) && !s.eq_ignore_ascii_case("index"))
            .ok_or("预设编号无效")?;
        if ids.iter().any(|item| item == id) {
            return Err("预设编号重复".into());
        }
        ids.push(id.to_owned());
    }
    if value["active_id"]
        .as_str()
        .is_some_and(|a| !ids.iter().any(|id| id == a))
    {
        return Err("激活的预设不在索引中".into());
    }
    if let Some(bindings) = value["character_bindings"].as_object() {
        if bindings
            .values()
            .any(|v| !ids.iter().any(|id| Some(id.as_str()) == v.as_str()))
        {
            return Err("单卡绑定指向缺失的预设".into());
        }
    }
    Ok(ids)
}
fn collect_files(
    base: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    if dir.is_symlink() {
        return Err("角色文件目录不支持符号链接".into());
    }
    if !dir.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        if ty.is_symlink() {
            return Err("角色文件含有符号链接".into());
        }
        if ty.is_dir() {
            collect_files(base, &entry.path(), out)?;
        }
        if !ty.is_file() {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(base)
            .map_err(|e| e.to_string())?
            .to_str()
            .ok_or("角色文件名无效")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        if !rel.split('/').all(safe_name) {
            return Err("角色文件名无效".into());
        }
        out.insert(
            rel,
            STANDARD.encode(fs::read(path).map_err(|e| e.to_string())?),
        );
    }
    Ok(())
}
impl Portable {
    pub fn export(
        conn: &Connection,
        root: &Path,
        scope: &SyncScope,
        sessions: &[SyncSession],
        chars: &[SyncCharacter],
    ) -> Result<Self, String> {
        let mut p = Self {
            complete: true,
            ..Self::default()
        };
        if scope.configs {
            p.sampling = sampling(root)?;
            let dir = root.join("presets");
            if let Some(index) = read_json(&dir.join("index.json"))? {
                for id in preset_ids(&index)? {
                    let body = read_json(&dir.join(format!("{id}.json")))?
                        .ok_or("预设正文缺失，已中止同步")?;
                    p.presets.insert(id, body);
                }
                p.presets.insert("index".into(), index);
            }
        }
        for ch in chars {
            if !safe_name(&ch.id) || root.join("character_files").is_symlink() {
                return Err("角色文件路径无效".into());
            }
            let base = root.join("character_files").join(&ch.id);
            let mut files = BTreeMap::new();
            collect_files(&base, &base, &mut files)?;
            if !files.is_empty() {
                p.files.insert(ch.id.clone(), files);
            }
        }
        for s in sessions {
            if phone_id(&s.id) {
                if let Some(data) = read_json(&root.join(format!("phone_sim/{}.json", s.id)))? {
                    p.phone.insert(s.id.clone(), data);
                }
            }
        }
        p.export_rows(conn, scope, sessions)
            .map_err(|e| format!("读取角色状态失败：{e}"))?;
        Ok(p)
    }
    fn export_rows(
        &mut self,
        db: &Connection,
        scope: &SyncScope,
        sessions: &[SyncSession],
    ) -> rusqlite::Result<()> {
        let mut st =
            db.prepare("SELECT scope,scope_id,data_raw,updated_at FROM scope_variables")?;
        for row in st.query_map([], |r| {
            Ok(Variable {
                scope: r.get(0)?,
                id: r.get(1)?,
                raw: r.get(2)?,
                updated: r.get(3)?,
            })
        })? {
            let var = row?;
            if category(&var.scope, scope) {
                self.variables.push(var);
            }
        }
        if !scope.chats_and_usage {
            return Ok(());
        }
        let ids: std::collections::HashSet<_> = sessions.iter().map(|s| s.id.as_str()).collect();
        let mut st=db.prepare("SELECT session_id,contract_version,stat_data,meta_json,revision_seq,revision_hash,updated_at FROM kaleido_state")?;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Contract {
                    version: r.get(1)?,
                    data: r.get(2)?,
                    meta: r.get(3)?,
                    seq: r.get(4)?,
                    hash: r.get(5)?,
                    updated: r.get(6)?,
                },
            ))
        })? {
            let (sid, data) = row?;
            if ids.contains(sid.as_str()) {
                self.contracts.insert(sid, data);
            }
        }
        let mut st=db.prepare("SELECT session_id,seq,turn_id,entry_json,created_at FROM kaleido_changelog ORDER BY seq")?;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Change {
                    seq: r.get(1)?,
                    turn: r.get(2)?,
                    entry: r.get(3)?,
                    created: r.get(4)?,
                },
            ))
        })? {
            let (sid, change) = row?;
            if ids.contains(sid.as_str()) {
                self.changes.entry(sid).or_default().push(change);
            }
        }
        Ok(())
    }

    pub fn retain_unselected(&mut self, other: Self, scope: &SyncScope) {
        if !scope.configs {
            self.presets = other.presets;
            self.sampling = other.sampling;
        }
        if !scope.characters_worldbooks {
            self.files = other.files;
        }
        if !scope.chats_and_usage {
            self.phone = other.phone;
            self.contracts = other.contracts;
            self.changes = other.changes;
        }
        self.complete &= other.complete;
        self.variables.extend(
            other
                .variables
                .into_iter()
                .filter(|v| !category(&v.scope, scope)),
        );
    }
}

pub(super) type MessageMap = BTreeMap<i64, (String, i64)>;
pub(super) fn message_ids(
    db: &Connection,
    b: &SyncBundle,
    scope: &SyncScope,
) -> Result<MessageMap, String> {
    let mut result = MessageMap::new();
    if !scope.chats_and_usage {
        return Ok(result);
    }
    let mut st = db
        .prepare("SELECT id,role,content FROM messages WHERE session_id=?1 ORDER BY id")
        .map_err(|e| e.to_string())?;
    for session in &b.sessions {
        let rows = st
            .query_map([&session.id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (msg, row) in session.messages.iter().zip(rows) {
            let (id, role, content) = row.map_err(|e| e.to_string())?;
            if msg.role == role && msg.content == content {
                if let Some(source) = msg.source_id {
                    result.insert(source, (session.id.clone(), id));
                }
            }
        }
    }
    Ok(result)
}

pub(super) fn apply_rows(
    db: &Connection,
    b: &SyncBundle,
    scope: &SyncScope,
    ids: &MessageMap,
    mirror: bool,
) -> rusqlite::Result<()> {
    let p = &b.portable;
    // 只有完整镜像可以把源端的缺失视作删除。未选作用域和不可识别的扩展保留原样。
    if mirror && p.complete {
        if scope.chats_and_usage {
            db.execute(
                "DELETE FROM scope_variables WHERE scope IN ('message','chat')",
                [],
            )?;
            db.execute("DELETE FROM kaleido_changelog", [])?;
            db.execute("DELETE FROM kaleido_state", [])?;
        }
        if scope.configs {
            db.execute("DELETE FROM scope_variables WHERE scope IN ('global','script','extension','preset')", [])?;
        }
        if scope.characters_worldbooks {
            db.execute("DELETE FROM scope_variables WHERE scope='character'", [])?;
        }
    }
    for v in &p.variables {
        if !category(&v.scope, scope) {
            continue;
        }
        let id = match v.scope.as_str() {
            "message" => match v.id.parse().ok().and_then(|m| ids.get(&m)) {
                Some((_, n)) => n.to_string(),
                None if mirror => return Err(rusqlite::Error::InvalidQuery),
                None => continue,
            },
            "chat"
                if !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)",
                    [&v.id],
                    |r| r.get::<_, bool>(0),
                )? =>
            {
                continue
            }
            _ => v.id.clone(),
        };
        db.execute("INSERT INTO scope_variables(scope,scope_id,data_raw,updated_at) VALUES(?1,?2,?3,?4)
            ON CONFLICT(scope,scope_id) DO UPDATE SET data_raw=excluded.data_raw,updated_at=excluded.updated_at
            WHERE ?5 OR excluded.updated_at>scope_variables.updated_at",params![v.scope,id,v.raw,v.updated,mirror])?;
    }
    if !scope.chats_and_usage {
        return Ok(());
    }
    for (sid, c) in &p.contracts {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)",
            [sid],
            |r| r.get::<_, bool>(0),
        )? {
            continue;
        }
        let changed=db.execute("INSERT INTO kaleido_state(session_id,contract_version,stat_data,meta_json,revision_seq,revision_hash,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(session_id) DO UPDATE SET contract_version=excluded.contract_version,
         stat_data=excluded.stat_data,meta_json=excluded.meta_json,revision_seq=excluded.revision_seq,revision_hash=excluded.revision_hash,updated_at=excluded.updated_at
         WHERE ?8 OR excluded.updated_at>kaleido_state.updated_at",params![sid,c.version,c.data,c.meta,c.seq,c.hash,c.updated,mirror])?;
        if changed == 0 {
            continue;
        }
        // 接受整份契约后按原序重建对应日志，避免旧序号与本地其他会话冲突。
        db.execute("DELETE FROM kaleido_changelog WHERE session_id=?1", [sid])?;
        let mut last = 0;
        for change in p.changes.get(sid).into_iter().flatten() {
            let mut entry: Value =
                serde_json::from_str(&change.entry).map_err(|_| rusqlite::Error::InvalidQuery)?;
            if let Some(obj) = entry.as_object_mut() {
                obj.remove("seq");
            }
            let raw = entry.to_string();
            db.execute("INSERT INTO kaleido_changelog(session_id,turn_id,entry_json,created_at) VALUES(?1,?2,?3,?4)",params![sid,change.turn,raw,change.created])?;
            last = db.last_insert_rowid();
            db.execute("UPDATE kaleido_changelog SET entry_json=json_set(entry_json,'$.seq',seq) WHERE seq=?1",[last])?;
        }
        // 与契约服务持久化的版本指纹保持一致。
        let data: Value =
            serde_json::from_str(&c.data).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let key = format!("{}{}{}", data, c.version, last);
        let hash = key.bytes().fold(0xcbf29ce484222325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        db.execute(
            "UPDATE kaleido_state SET revision_seq=?1, revision_hash=?2 WHERE session_id=?3",
            params![last, format!("{hash:016x}"), sid],
        )?;
    }
    Ok(())
}

fn json(s: &str) -> Result<Value, String> {
    serde_json::from_str(s).map_err(|_| "同步配置格式有误".into())
}
pub(super) fn merge_index(
    local: &str,
    remote: &str,
    accepted: &[String],
) -> Result<String, String> {
    let mut merged = json(local)?;
    let other = json(remote)?;

    let list = merged["items"].as_array_mut().ok_or("本机预设索引不完整")?;
    for row in other["items"].as_array().ok_or("预设索引不完整")? {
        if let Some(existing) = list.iter_mut().find(|x| x["id"] == row["id"]) {
            if !accepted.iter().any(|id| row["id"] == id.as_str()) {
                continue;
            }
            *existing = row.clone();
        } else {
            list.push(row.clone());
        }
    }
    if merged["active_id"].is_null() && merged["selection_explicit"] != true {
        merged["active_id"] = other["active_id"].clone();
        merged["selection_explicit"] = Value::Bool(other["selection_explicit"] == true);
    }
    if let Some(map) = other["character_bindings"].as_object() {
        for (ch, id) in map {
            if merged["character_bindings"][ch].is_null() {
                merged["character_bindings"][ch] = id.clone();
            }
        }
    }
    Ok(merged.to_string())
}
pub(super) fn merge_json(local: &mut Value, remote: Value) {
    if let (Some(dst), Value::Object(src)) = (local.as_object_mut(), remote) {
        for (k, v) in src {
            if let Some(old) = dst.get_mut(&k) {
                merge_json(old, v);
            } else {
                dst.insert(k, v);
            }
        }
    }
}
impl FileChanges<'_> {
    pub(super) fn restore_files(
        &mut self,
        db: &Connection,
        b: &SyncBundle,
        scope: &SyncScope,
        ids: &MessageMap,
        mirror: bool,
    ) -> Result<usize, String> {
        let mut count = 0;
        let p = &b.portable;
        if scope.configs {
            if !p.sampling.is_empty() {
                let chosen = checked_sampling(&serde_json::json!(p.sampling))?;
                if chosen != p.sampling {
                    return Err("同步包包含不支持的生成参数".into());
                }
                let current = sampling(self.root)?;
                let previous = (!current.is_empty()).then(|| serde_json::json!(current));
                if mirror
                    || super::reconcile::accept_edit(
                        db,
                        self,
                        "sampling",
                        "defaults",
                        previous,
                        serde_json::json!(chosen),
                        &chosen,
                    )?
                {
                    let (file, mut data) = match read_json(&self.root.join("settings.json"))? {
                        Some(raw) => ("settings.json", json(&raw)?),
                        None => ("sync_sampling.json", serde_json::json!({})),
                    };
                    data.as_object_mut()
                        .ok_or("本机设置格式不正确")?
                        .extend(chosen);
                    count += self.write(file, Some(data.to_string().as_bytes()))? as usize;
                }
            }
            if let Some(index) = p.presets.get("index") {
                let all = preset_ids(index)?;
                for id in &all {
                    let body = json(p.presets.get(id).ok_or("缺少预设正文")?)?;
                    if body["id"].as_str() != Some(id) || !body["document"].is_object() {
                        return Err("预设正文与索引不一致".into());
                    }
                }
                let local = read_json(&self.root.join("presets/index.json"))?;
                let mut updates = Vec::new();
                for id in &all {
                    let file = format!("presets/{id}.json");
                    let before = read_json(&self.root.join(&file))?
                        .as_deref()
                        .map(json)
                        .transpose()?;
                    let body = json(&p.presets[id])?;
                    if mirror
                        || super::reconcile::accept_edit(
                            db,
                            self,
                            "preset",
                            id,
                            before,
                            body.clone(),
                            &body,
                        )?
                    {
                        count += self.write(&file, Some(p.presets[id].as_bytes()))? as usize;
                        updates.push(id.clone());
                    }
                }
                let mut out = index.clone();
                if !mirror {
                    let old = local.as_deref().map(json).transpose()?;
                    let incoming = json(index)?;
                    let accepted = super::reconcile::accept_edit(
                        db,
                        self,
                        "library",
                        "index",
                        old.clone(),
                        incoming.clone(),
                        &incoming,
                    )?;
                    if let Some(local) = &local {
                        if !accepted
                            || !preset_ids(local)?.iter().all(|id| all.contains(id))
                            || all.iter().any(|id| {
                                !updates.contains(id)
                                    && old
                                        .as_ref()
                                        .is_some_and(|v| v["items"] != incoming["items"])
                            })
                        {
                            out = merge_index(local, index, &updates)?;
                            if accepted {
                                let mut v = json(&out)?;
                                v["active_id"] = incoming["active_id"].clone();
                                v["selection_explicit"] =
                                    Value::Bool(incoming["selection_explicit"] == true);
                                v["character_bindings"] = incoming["character_bindings"].clone();
                                out = v.to_string();
                            }
                        }
                    }
                } else if p.complete {
                    if let Some(local) = &local {
                        for id in preset_ids(local)? {
                            if !all.contains(&id) {
                                count += self.write(&format!("presets/{id}.json"), None)? as usize;
                            }
                        }
                    }
                }
                preset_ids(&out)?;
                count += self.write("presets/index.json", Some(out.as_bytes()))? as usize;
            } else if mirror && p.complete {
                if let Some(local) = read_json(&self.root.join("presets/index.json"))? {
                    for id in preset_ids(&local)? {
                        count += self.write(&format!("presets/{id}.json"), None)? as usize;
                    }
                    count += self.write("presets/index.json", None)? as usize;
                }
            }
            for name in super::catalog::configs() {
                if name == "branch_meta.json" && !scope.chats_and_usage {
                    continue;
                }
                let Some(raw) = b.config_files.get(name) else {
                    if mirror {
                        count += self.write(name, None)? as usize;
                    }
                    continue;
                };
                let mut value = json(raw)?;
                if name == "branch_meta.json" {
                    for meta in value
                        .as_object_mut()
                        .ok_or("分支清单格式错误")?
                        .values_mut()
                    {
                        if !meta.is_object() {
                            return Err("分支关系格式错误".into());
                        }
                        let mapped = meta["fork_from_message_id"]
                            .as_i64()
                            .and_then(|m| ids.get(&m))
                            .filter(|(s, _)| Some(s.as_str()) == meta["parent_session_id"].as_str())
                            .map(|(_, n)| *n);
                        meta["fork_from_message_id"] = Value::from(mapped);
                    }
                }
                let local = read_json(&self.root.join(name))?
                    .as_deref()
                    .map(json)
                    .transpose()?;
                if !mirror
                    && !super::reconcile::accept_edit(
                        db,
                        self,
                        "config",
                        name,
                        local.clone(),
                        value.clone(),
                        &value,
                    )?
                {
                    if let Some(mut old) = local {
                        // 已编辑的本机值优先，首次相遇时补入双方独有的键。
                        merge_json(&mut old, value);
                        value = old;
                    }
                }
                if name == "prompt_floors.json" && value["active_preset_id"].is_string() {
                    if let Some(index) = read_json(&self.root.join("presets/index.json"))? {
                        preset_ids(&index)?;
                        let library = json(&index)?;
                        // 显式选择保存在索引里，不将所选正文写回旧档。
                        if let Some(id) = library["active_id"]
                            .as_str()
                            .filter(|_| library["selection_explicit"] != true)
                        {
                            let entry = read_json(&self.root.join(format!("presets/{id}.json")))?
                                .ok_or("激活预设缺少正文")?;
                            value["active_preset_id"] = Value::from(id);
                            value["st_preset"] = json(&entry)?["document"].clone();
                        }
                    }
                }
                let text = if value == json(raw)? {
                    raw.clone()
                } else {
                    value.to_string()
                };
                count += self.write(name, Some(text.as_bytes()))? as usize;
            }
        }
        if scope.chats_and_usage {
            if mirror && p.complete {
                for session in &b.sessions {
                    if phone_id(&session.id) && !p.phone.contains_key(&session.id) {
                        count +=
                            self.write(&format!("phone_sim/{}.json", session.id), None)? as usize;
                    }
                }
            }
            for (sid, raw) in &p.phone {
                if !phone_id(sid) {
                    return Err("小手机会话编号无效".into());
                }
                if !db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)",
                        [sid],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(|e| e.to_string())?
                {
                    continue;
                }
                let rel = format!("phone_sim/{sid}.json");
                let mut value = json(raw)?;
                if !mirror {
                    if let Some(local) = read_json(&self.root.join(&rel))? {
                        let mut base = json(&local)?;
                        if let (Some(dst), Some(src)) = (base.as_object_mut(), value.as_object()) {
                            for (k, v) in src {
                                if let (Some(Value::Array(items)), Some(more)) =
                                    (dst.get_mut(k), v.as_array())
                                {
                                    for m in more {
                                        if !items.iter().any(|i| {
                                            i == m || (!m["id"].is_null() && i["id"] == m["id"])
                                        }) {
                                            items.push(m.clone());
                                        }
                                    }
                                } else {
                                    dst.entry(k.clone()).or_insert_with(|| v.clone());
                                }
                            }
                        }
                        value = base;
                    }
                }
                count += self.write(&rel, Some(value.to_string().as_bytes()))? as usize;
            }
        }
        if scope.characters_worldbooks {
            if mirror && p.complete {
                for ch in &b.characters {
                    if !safe_name(&ch.id) {
                        return Err("无效的角色编号".into());
                    }
                    let base = self.root.join("character_files").join(&ch.id);
                    super::safeguards::check_path(self.root, &base)?;
                    let mut existing = BTreeMap::new();
                    collect_files(&base, &base, &mut existing)?;
                    for path in existing.keys() {
                        if !p
                            .files
                            .get(&ch.id)
                            .is_some_and(|files| files.contains_key(path))
                        {
                            count += self
                                .write(&format!("character_files/{}/{path}", ch.id), None)?
                                as usize;
                        }
                    }
                }
            }
            for (cid, files) in &p.files {
                if !safe_name(cid) || !b.characters.iter().any(|c| &c.id == cid) {
                    return Err("角色文件缺少所属角色".into());
                }
                for (path, raw) in files {
                    if !path.split('/').all(safe_name) {
                        return Err("角色文件路径无效".into());
                    }
                    let bytes = STANDARD.decode(raw).map_err(|_| "角色附件格式有误")?;
                    let mut rel = format!("character_files/{cid}/{path}");
                    super::safeguards::check_path(self.root, &self.root.join(&rel))?;
                    if !mirror && self.root.join(&rel).exists() {
                        if fs::read(self.root.join(&rel)).map_err(|e| e.to_string())? == bytes {
                            continue;
                        }
                        rel.push_str(&format!(
                            ".sync-{}",
                            &super::media::sha256_hex(&bytes)[..12]
                        ));
                    }
                    count += self.write(&rel, Some(&bytes))? as usize;
                }
            }
        }
        Ok(count)
    }
}
impl Portable {
    pub fn move_session(&mut self, from: &str, to: &str) {
        if let Some(d) = self.phone.remove(from) {
            self.phone.insert(to.to_owned(), d);
        }
        if let Some(d) = self.contracts.remove(from) {
            self.contracts.insert(to.to_owned(), d);
        }
        if let Some(d) = self.changes.remove(from) {
            self.changes.insert(to.to_owned(), d);
        }
        for var in &mut self.variables {
            if var.scope == "chat" && var.id == from {
                var.id = to.to_owned();
            }
        }
    }
}

// 不传输原始设置。仅接受与设置接口取值范围一致的四个数字。
fn checked_sampling(v: &Value) -> Result<BTreeMap<String, Value>, String> {
    let mut out = BTreeMap::new();
    for (key, min, max) in [
        ("default_temperature", 0., 2.),
        ("default_top_p", 0., 1.),
        ("default_max_tokens", 1., 131072.),
        ("max_context_tokens", 4096., 2097152.),
    ] {
        if let Some(n) = v.get(key) {
            if !n.as_f64().is_some_and(|x| (min..=max).contains(&x)) || (min > 0. && !n.is_u64()) {
                return Err("生成参数无效，请检查后重试".into());
            }
            out.insert(key.to_owned(), n.clone());
        }
    }
    Ok(out)
}

pub fn sampling(root: &Path) -> Result<BTreeMap<String, Value>, String> {
    for name in ["settings.json", "sync_sampling.json"] {
        if let Some(raw) = read_json(&root.join(name))? {
            return checked_sampling(&json(&raw)?);
        }
    }
    Ok(BTreeMap::new())
}
