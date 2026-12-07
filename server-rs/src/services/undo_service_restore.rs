// 撤销回退、全批预检与逆操作应用（自 undo_service.rs 拆分，纯代码移动）。
use super::*;

impl UndoService {
    /// 回退(批 D-2 语义 = 「回到所选快照**之前**的状态」):
    /// 取目标及其**同会话后续全部快照**(按 seq 界定的确定顺序),逆序(新→旧)
    /// 逐条应用逆操作——数据整体回到目标时点,而不是只撤销所选一条却删掉后续恢复依据。
    ///
    /// 安全性:
    /// - 全批**预检**在前:任一条 payload 损坏/路径非法/截断标志即拒绝整批,
    ///   不修改任何文件、不删除任何快照;
    /// - 中途失败:保留**全部**快照(逆操作各自幂等,修复原因后原样重试即可,
    ///   重放已执行过的逆操作是无害的);
    /// - 全部成功:按**精确 id 列表**清理已处理快照(不再用 `created_at >=` 扫删,
    ///   同毫秒的其它快照不再被误伤、批外新快照不受影响)。
    ///
    /// 返回 Ok(None) = 快照不存在(404 语义);Ok(Some(回执));Err = 失败(500 语义)。
    pub fn restore(&self, id: &str) -> Result<Option<RestoreReceipt>, String> {
        // 串行化并发/重复回退:两个请求同时读到同一批快照会交错写文件与删行
        let _gate = self.restore_gate.lock().unwrap_or_else(|e| e.into_inner());
        // 1) 目标 + 选批(seq >= 目标;新→旧)
        let Some((session_id, batch)) = self.load_restore_batch(id)? else {
            return Ok(None);
        };
        // 1b) 同会话生成互斥(codex 复审 P1-1):原子 try-lock——API 的 is_active
        // 预检只是快速失败路径,此处才是与「生成注册」真正互斥的判据。
        let session_lock = self.session_lock(&session_id);
        let _generation_guard = match session_lock.try_lock() {
            Ok(g) => g,
            Err(_) => return Err(RESTORE_BUSY_MESSAGE.to_string()),
        };
        // 2) 预检整批 + 解析 payload(不通过则零改动零删除)
        let mut steps: Vec<RestoreStep> = Vec::with_capacity(batch.len());
        for item in &batch {
            let payload = precheck_payload(&item.id, &item.payload_raw)
                .map_err(|e| format!("预检未通过,未做任何修改:{e}"))?;
            steps.push(RestoreStep {
                id: item.id.clone(),
                label: item.label.clone(),
                payload,
            });
        }
        // character_id 以会话记录为权威(文件区/记忆恢复需要)
        let character_id = self
            .sessions
            .get(&session_id)
            .map(|s| s.character_id)
            .ok_or_else(|| "会话不存在,无法回退".to_string())?;
        // 3) 逆序应用(新→旧):整批一起回到目标时点
        let total = steps.len();
        for (done, step) in steps.iter().enumerate() {
            if let Err(e) = self.apply_inverse(&session_id, &character_id, &step.payload) {
                return Err(format!(
                    "已恢复 {done}/{total} 条更新的快照(逆操作幂等,可修复原因后原样重试);\
                     处理「{}」时失败:{e}。快照记录已保留",
                    step.label
                ));
            }
        }
        // 4) 全部成功:按精确 id 列表清理已处理快照(批外新快照不受影响)。
        //    codex 复审 P2-1:清理放进**单事务**——中途任一 DELETE 失败即整体回滚,
        //    不出现「删了一半又回 500」的中间态(逆操作幂等,整批可原样重试)。
        {
            let mut conn = self.db.write();
            let tx = conn
                .transaction()
                .map_err(|e| format!("开启回退清理事务失败: {e}"))?;
            for step in &steps {
                tx.execute("DELETE FROM undo_snapshots WHERE id = ?1", params![step.id])
                    .map_err(|e| format!("清理回退快照失败: {e}"))?;
            }
            tx.commit()
                .map_err(|e| format!("提交回退清理事务失败: {e}"))?;
        }
        // steps 新→旧,末元素即本次点击的目标快照
        let target_label = steps.last().map(|s| s.label.clone()).unwrap_or_default();
        Ok(Some(RestoreReceipt {
            label: target_label,
            restored_count: total,
        }))
    }

    /// 读取目标及同会话 `seq >= 目标` 的全部快照(新→旧);
    /// 目标不存在返回 Ok(None)。payload 保持原文本,由 restore 统一预检/解析。
    fn load_restore_batch(&self, id: &str) -> Result<Option<(String, Vec<RestoreItem>)>, String> {
        let conn = self.db.read().map_err(|e| e.to_string())?;
        let target = conn
            .query_row(
                "SELECT session_id, COALESCE(seq, rowid) FROM undo_snapshots WHERE id = ?1",
                params![id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(|e| format!("读取回退快照失败: {e}"))?;
        let Some((session_id, target_seq)) = target else {
            return Ok(None);
        };
        let mut stmt = conn
            .prepare(
                "SELECT id, label, payload FROM undo_snapshots
                 WHERE session_id = ?1 AND COALESCE(seq, rowid) >= ?2
                 ORDER BY COALESCE(seq, rowid) DESC",
            )
            .map_err(|e| format!("读取回退快照批失败: {e}"))?;
        let rows = stmt
            .query_map(params![session_id, target_seq], |row| {
                Ok(RestoreItem {
                    id: row.get(0)?,
                    label: row.get(1)?,
                    payload_raw: row.get(2)?,
                })
            })
            .map_err(|e| format!("遍历回退快照批失败: {e}"))?;
        let batch: Vec<RestoreItem> = rows.filter_map(|r| r.ok()).collect();
        Ok(Some((session_id, batch)))
    }

    /// 按 payload kind 分派逆操作;数组类负载一律逆序(后执行的先撤销)
    fn apply_inverse(
        &self,
        session_id: &str,
        character_id: &str,
        payload: &Value,
    ) -> Result<(), String> {
        match payload.get("kind").and_then(|v| v.as_str()) {
            Some("files") => {
                let entries = payload
                    .get("entries")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                for entry in entries.iter().rev() {
                    self.restore_file_entry(character_id, entry)?;
                }
                Ok(())
            }
            Some("bubble_insert") => {
                let Some(mid) = payload.get("message_id").and_then(|v| v.as_i64()) else {
                    return Err("快照缺少气泡 id,无法回退".into());
                };
                // 幂等删除:Ok(false)= 行本来就不存在(已被 truncate/手动删除);
                // SQL 失败必须上抛——宽松 delete_message 吞错会让 restore 误报成功。
                self.sessions
                    .try_delete_message(session_id, mid)
                    .map_err(|e| format!("删除气泡 #{mid} 失败: {e}"))?;
                Ok(())
            }
            Some("replace") => {
                let files = payload
                    .get("files")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                for entry in files.iter().rev() {
                    self.restore_file_entry(character_id, entry)?;
                }
                let bubbles = payload
                    .get("bubbles")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                for row in bubbles.iter().rev() {
                    self.restore_bubble_row(session_id, row)?;
                }
                Ok(())
            }
            Some("vars") => {
                let before = payload
                    .get("before")
                    .and_then(|v| v.as_str())
                    .unwrap_or("{}");
                let vars = crate::parsing::assistant::AssistantVars::from_json(before);
                // 与 update_variables 工具同路径:只写 session_assistant_vars,不同步镜像
                self.sessions
                    .save_assistant_vars(session_id, &vars)
                    .map_err(|e| format!("恢复变量树失败: {e}"))?;
                Ok(())
            }
            Some("memory_insert") => {
                let Some(mid) = payload.get("inserted_id").and_then(|v| v.as_i64()) else {
                    return Err("快照缺少记忆 id,无法回退".into());
                };
                self.memory
                    .try_delete(mid)
                    .map_err(|e| format!("删除记忆 #{mid} 失败: {e}"))?;
                Ok(())
            }
            Some("worldbook_update") => undo_worldbook::apply_inverse(
                &self.db,
                self.world_books.get().map(Arc::as_ref),
                payload,
            ),
            _ => Err("未知快照类型,无法回退".into()),
        }
    }

    /// 文件逆操作:old 有值 → 写回原内容;old=null + file → 删除;old=null + dir → 删空目录
    fn restore_file_entry(&self, character_id: &str, entry: &Value) -> Result<(), String> {
        let rel = entry
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "快照缺文件路径".to_string())?;
        let rel = safe_rel_path(rel)?; // 防御:payload 内路径理应合法
        if entry.get("truncated").and_then(|v| v.as_bool()) == Some(true) {
            return Err(format!("文件 {rel} 原始内容超过 256KB,快照不完整,无法回退"));
        }
        let full = self.file_root(character_id).join(&rel);
        match entry.get("old") {
            Some(Value::String(old)) => {
                if let Some(parent) = full.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("恢复文件 {rel} 时创建目录失败: {e}"))?;
                }
                std::fs::write(&full, old).map_err(|e| format!("恢复文件 {rel} 失败: {e}"))?;
                Ok(())
            }
            _ => {
                let is_dir = entry.get("entry_type").and_then(|v| v.as_str()) == Some("dir");
                if is_dir {
                    // 只删空目录:目录内若有后续内容(回退后用户/工具新写入),保守保留
                    match std::fs::remove_dir(&full) {
                        Ok(_) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(_) => {}
                    }
                    Ok(())
                } else {
                    match std::fs::remove_file(&full) {
                        Ok(_) => Ok(()),
                        // 幂等:文件可能已不存在(单项执行失败/后续被删)
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(e) => Err(format!("删除文件 {rel} 失败: {e}")),
                    }
                }
            }
        }
    }

    /// 气泡逆操作:行还在 → UPDATE 回旧 content/extra;行已被删 → 整行插回(含原 id)。
    /// 直接走 SQL 而非 SessionService::update_message(编辑语义会附加 edited 标记;
    /// 整行恢复要求 content+extra 逐字节回到执行前)。
    fn restore_bubble_row(&self, session_id: &str, row: &Value) -> Result<(), String> {
        let Some(before) = row.get("before").filter(|b| !b.is_null()) else {
            return Ok(()); // 执行前行已不存在(该单项已失败),无状态变化
        };
        let id = before
            .get("id")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| "快照缺气泡 id".to_string())?;
        let content = before
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let extra_str = before
            .get("extra")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "{}".to_string());
        if self.sessions.get_message(session_id, id).is_some() {
            let conn = self.db.write();
            let affected = conn
                .execute(
                    "UPDATE messages SET content = ?1, extra = ?2 WHERE session_id = ?3 AND id = ?4",
                    params![content, extra_str, session_id, id],
                )
                .map_err(|e| format!("恢复气泡 #{id} 失败: {e}"))?;
            // 预检查到 UPDATE 之间行被并发删除:不得静默当作成功(快照随后会被清理)。
            // 返回错误保留快照;重试时会走「行不存在 → 插回」分支。
            if affected == 0 {
                return Err(format!("恢复气泡 #{id} 失败:消息行在恢复期间消失,请重试"));
            }
        } else {
            let role = before
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("assistant");
            let created_at = before
                .get("created_at")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(now_iso);
            let conn = self.db.write();
            // 显式 id 插回(sqlite_sequence 不受影响,后续插入仍取 max+1)
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content, extra, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, session_id, role, content, extra_str, created_at],
            )
            .map_err(|e| format!("插回气泡 #{id} 失败: {e}"))?;
        }
        Ok(())
    }
}

/// 恢复批中的一条(raw 形态:payload 尚未解析)
struct RestoreItem {
    id: String,
    label: String,
    payload_raw: String,
}

/// 恢复批中的一条(已过预检、payload 已解析)
struct RestoreStep {
    id: String,
    label: String,
    payload: Value,
}

/// 恢复前预检(批 D-2):逐条校验 payload 完整性与可恢复性,返回解析后的 payload。
/// 任一条失败 → 调用方拒绝整批(不修改任何文件,也不删除任何快照)。
/// 覆盖报告 §七 建议 3 的检查面:payload 可解析、kind 合法、文件路径、
/// 256KB 截断标志、气泡/记忆必要字段、变量树 JSON 基线。
fn precheck_payload(snapshot_id: &str, payload_raw: &str) -> Result<Value, String> {
    let payload: Value = serde_json::from_str(payload_raw)
        .map_err(|e| format!("快照 {snapshot_id} 数据损坏,无法回退: {e}"))?;
    match payload.get("kind").and_then(|v| v.as_str()) {
        Some("files") => {
            let entries = payload
                .get("entries")
                .and_then(|v| v.as_array())
                .ok_or_else(|| format!("快照 {snapshot_id} 缺 entries 数组"))?;
            for entry in entries {
                precheck_file_entry(snapshot_id, entry)?;
            }
        }
        Some("replace") => {
            let files = payload
                .get("files")
                .and_then(|v| v.as_array())
                .ok_or_else(|| format!("快照 {snapshot_id} 缺 files 数组"))?;
            for entry in files {
                precheck_file_entry(snapshot_id, entry)?;
            }
            let bubbles = payload
                .get("bubbles")
                .and_then(|v| v.as_array())
                .ok_or_else(|| format!("快照 {snapshot_id} 缺 bubbles 数组"))?;
            for row in bubbles {
                let rid = row
                    .get("id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| format!("快照 {snapshot_id} 气泡记录缺 id"))?;
                // codex 复审 P1-3(二轮加严):before 的读取面与 restore_bubble_row 一一
                // 对应——缺字段会走「默认值」静默改写(缺 content 写空串、缺 extra 写
                // {}),before.id 与外层 id 不一致会把内容覆写到别的消息行,都必须拒绝。
                match row.get("before") {
                    Some(Value::Null) => {}
                    Some(Value::Object(o)) => {
                        if o.get("content").and_then(|v| v.as_str()).is_none() {
                            return Err(format!(
                                "快照 {snapshot_id} 气泡 #{rid} 的 before.content 缺失或非字符串"
                            ));
                        }
                        if o.get("role").and_then(|v| v.as_str()).is_none() {
                            return Err(format!(
                                "快照 {snapshot_id} 气泡 #{rid} 的 before.role 缺失或非字符串"
                            ));
                        }
                        // UNDOFIX2-L4:role 必须在 messages.role 的 CHECK 白名单内。
                        // 旧实现只校验「是字符串」,`role:"tool"` 能过预检,却在 INSERT 时
                        // 违反 CHECK → 恢复中途失败且重试仍失败。
                        match o.get("role").and_then(|v| v.as_str()) {
                            Some("user") | Some("assistant") | Some("system") => {}
                            Some(other) => {
                                return Err(format!(
                                    "快照 {snapshot_id} 气泡 #{rid} 的 before.role 非法({other}),\
                                     只允许 user/assistant/system"
                                ));
                            }
                            None => unreachable!("上一段已确认 role 为字符串"),
                        }
                        if o.get("created_at").and_then(|v| v.as_str()).is_none() {
                            return Err(format!(
                                "快照 {snapshot_id} 气泡 #{rid} 的 before.created_at 缺失或非字符串"
                            ));
                        }
                        // extra 类型不设限(历史导入可能存非对象 JSON,原样回写不失真),
                        // 但必须**在场**——缺席会被 restore 写成 "{}"。
                        if o.get("extra").is_none() {
                            return Err(format!(
                                "快照 {snapshot_id} 气泡 #{rid} 的 before.extra 缺失"
                            ));
                        }
                        if o.get("id").and_then(|v| v.as_i64()) != Some(rid) {
                            return Err(format!(
                                "快照 {snapshot_id} 气泡 #{rid} 的 before.id 与外层 id 不一致"
                            ));
                        }
                    }
                    _ => {
                        return Err(format!(
                            "快照 {snapshot_id} 气泡 #{rid} 的 before 缺失或类型非法(应为对象或 null)"
                        ));
                    }
                }
            }
        }
        Some("bubble_insert") => {
            payload
                .get("message_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| format!("快照 {snapshot_id} 缺气泡 id,无法回退"))?;
        }
        Some("vars") => {
            let before = payload
                .get("before")
                .and_then(|v| v.as_str())
                .ok_or_else(|| format!("快照 {snapshot_id} 缺变量树基线"))?;
            serde_json::from_str::<Value>(before)
                .map_err(|e| format!("快照 {snapshot_id} 变量树基线损坏: {e}"))?;
        }
        Some("memory_insert") => {
            payload
                .get("inserted_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| format!("快照 {snapshot_id} 缺记忆 id,无法回退"))?;
        }
        Some("worldbook_update") => undo_worldbook::precheck(snapshot_id, &payload)?,
        Some(other) => return Err(format!("快照 {snapshot_id} 类型未知({other}),无法回退")),
        None => return Err(format!("快照 {snapshot_id} 缺类型字段,无法回退")),
    }
    Ok(payload)
}

