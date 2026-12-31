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
        let character_id = self
            .sessions
            .get(&session_id)
            .ok_or_else(|| "会话不存在,无法回退".to_string())?
            .character_id;
        let mut steps: Vec<RestoreStep> = Vec::with_capacity(batch.len());
        for item in &batch {
            let payload = precheck_payload(&item.id, &item.payload_raw)
                .map_err(|e| format!("预检未通过,未做任何修改:{e}"))?;
            if let Some(mid) = payload.get("inserted_id").and_then(Value::as_i64) {
                self.memory
                    .check_undo_owner(mid, &character_id, &session_id)
                    .map_err(|e| format!("预检未通过,未做任何修改:{e}"))?;
            }
            if payload["target_kind"] == "character_book"
                && payload["target_id"].as_str() != Some(character_id.as_str())
            {
                return Err("预检未通过,角色世界书与当前会话不一致".into());
            }
            steps.push(RestoreStep {
                id: item.id.clone(),
                label: item.label.clone(),
                payload,
            });
        }
        // character_id 以会话记录为权威(文件区/记忆恢复需要)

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
                    .undo_insert(mid, character_id, session_id)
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
fn precheck_payload(snapshot_id: &str, payload_raw: &str) -> Result<Value, String> {
    let payload: Value = serde_json::from_str(payload_raw)
        .map_err(|e| format!("快照 {snapshot_id} 数据损坏,无法回退: {e}"))?;
    match payload.get("kind").and_then(|v| v.as_str()) {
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
        Some("files" | "replace" | "bubble_insert") => {
            return Err("快照包含已停用的旧版操作，已保留原始资料".into())
        }
        Some(other) => return Err(format!("快照 {snapshot_id} 类型未知({other}),无法回退")),
        None => return Err(format!("快照 {snapshot_id} 缺类型字段,无法回退")),
    }
    Ok(payload)
}
