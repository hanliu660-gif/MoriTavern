// 任务 usage / llm_calls / messages / subtasks 仓储写入与查询（自 db.rs 拆分，纯代码移动）。
use super::*;

/// 按字符截断(中文安全,不切 char 边界;调用追踪摘要用)
fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// 任务消息行映射(批次 R2):role/kind 原样透传(CHECK 约束由建表保证;
/// 读取侧宽容,旧行默认 kind='normal' 由迁移 DEFAULT 兜底)。
fn row_to_task_message(row: &rusqlite::Row) -> rusqlite::Result<TaskMessageRecord> {
    Ok(TaskMessageRecord {
        id: row.get(0)?,
        task_id: row.get(1)?,
        role: row.get(2)?,
        kind: row.get(3)?,
        content: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn row_to_subtask(row: &rusqlite::Row) -> rusqlite::Result<TaskSubtaskRecord> {
    let status: String = row.get(4)?;
    Ok(TaskSubtaskRecord {
        id: row.get(0)?,
        task_id: row.get(1)?,
        name: row.get(2)?,
        instruction: row.get(3)?,
        // DB 读取容错:未知值记 warn 回退 Pending,不 panic 不丢行
        status: TaskSubtaskStatus::from_str_lossy(&status),
        result: row.get(5)?,
        error: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        finished_at: row.get(9)?,
    })
}

impl TaskService {
    // ===== 任务 usage(WP4)=====

    /// 任务模式 usage 落库:每次 LLM 调用(规划/步骤/汇总)写一行 task_usage。
    /// model 取合并设置后的有效模型(与设置页口径一致;启动日志 env model 可能失真,见 WP6)。
    /// pub(crate):任务引擎(task_engine)六模式执行器统一经本出口落 usage(批次 4.3b;
    /// phase 对齐 legacy 口径:planner/agent/subagent/step/audit/summary,面板按 task_id 求和)。
    pub(crate) fn record_usage(
        &self,
        task_id: &str,
        phase: &str,
        step_index: Option<usize>,
        out: &TaskGenOutput,
    ) {
        Self::blocking(|| {
            let model = self.task_settings().model;
            let detail = format!(
                "已记录 {phase} 阶段 token 用量(prompt {} / completion {})",
                out.prompt_tokens, out.completion_tokens
            );
            let conn = self.db.write();
            // PRODCAP-1:usage 行 + 事件行**同事务**,提交后广播。失败语义与合并前
            // 对齐「用法行有没有落库」:落库失败 → warn 留痕、不发事件(事件与行同进同退)。
            let tx = match conn.unchecked_transaction() {
                Ok(tx) => tx,
                Err(e) => {
                    tracing::warn!(
                        op = "task_usage transaction",
                        error = e.to_string(),
                        "任务 usage 落库失败"
                    );
                    return;
                }
            };
            let result = tx.execute(
                "INSERT INTO task_usage (id, task_id, phase, step_index, model, prompt_tokens, completion_tokens, reasoning_tokens, created_at)              VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    Uuid::new_v4().to_string(),
                    task_id,
                    phase,
                    step_index.map(|i| i as i64),
                    model,
                    out.prompt_tokens,
                    out.completion_tokens,
                    out.reasoning_tokens,
                    now_iso(),
                ],
            );
            if let Err(e) = result {
                tracing::warn!(
                    op = "task_usage insert",
                    error = e.to_string(),
                    "任务 usage 落库失败"
                );
                return; // tx 未提交 → 回滚
            }
            let seq_at = match Self::persist_event(
                &tx,
                task_id,
                TaskEventKind::Usage,
                None,
                None,
                Some(detail.as_str()),
                None,
                None,
                None,
            ) {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(
                        op = "task_usage event",
                        error = e,
                        "任务 usage 落库失败(事件行)"
                    );
                    return; // 行与事件同回滚
                }
            };
            if let Err(e) = tx.commit() {
                tracing::warn!(
                    op = "task_usage commit",
                    error = e.to_string(),
                    "任务 usage 落库失败(提交)"
                );
                return;
            }
            self.broadcast_event(Self::task_event_payload(
                task_id,
                TaskEventKind::Usage,
                None,
                None,
                Some(detail),
                None,
                None,
                None,
                Some(seq_at.0),
                Some(seq_at.1),
            ));
        })
    }

    // ===== 任务 LLM 调用追踪(批次 3)=====

    /// 任务侧每次 LLM 调用落一行 task_llm_calls(提示词/响应摘要 + 耗时 + 状态);
    /// 写库成功后发射 kind=llm_call 事件(WP4 纪律:仅 DB 写入成功后发射)。
    /// out 为 None 表示调用失败(超时/上游错误),token 记 0。
    /// finish_reason(可观测性问题①):取自 TaskGenOutput(流式 Finish 块聚合),
    /// None/空 = 未知,落库为 ''(旧行兼容);事件同步携带('' 省略字段)。
    /// 摘要截断:每条消息 role + 正文截 800 字符,整体 4000;响应截 2000。
    /// pub(crate):任务引擎(task_engine)solo 等执行器同样经本统一出口落调用追踪。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_llm_call(
        &self,
        task_id: &str,
        phase: &str,
        step_index: Option<usize>,
        model: &str,
        messages: &[LlmMessage],
        response: &str,
        out: Option<&TaskGenOutput>,
        elapsed: Duration,
        status: &str,
    ) {
        Self::blocking(|| {
            let mut prompt_summary = String::new();
            for m in messages {
                if !prompt_summary.is_empty() {
                    prompt_summary.push('\n');
                }
                prompt_summary.push_str(&m.role);
                prompt_summary.push_str(": ");
                prompt_summary.push_str(&truncate_chars(&m.content, 800));
            }
            let (p, c, r) = out
                .map(|o| (o.prompt_tokens, o.completion_tokens, o.reasoning_tokens))
                .unwrap_or((0, 0, 0));
            // finish_reason:None(失败/工具循环旧路径/上游未下发)与 Some(空串)统一落 ''
            let finish_reason = out.and_then(|o| o.finish_reason.as_deref()).unwrap_or("");
            let step = step_index
                .map(|i| format!(" #{}", i + 1))
                .unwrap_or_default();
            // phase/step_index 随事件透出(批次 R4):前端据此清对应流式缓冲
            let detail = format!("{phase}{step} · {model} · {} tokens", p + c);
            let conn = self.db.write();
            // PRODCAP-1:调用行 + 事件行**同事务**,提交后广播;失败语义对齐合并前
            // (落库失败 → warn 留痕、不发事件)
            let tx = match conn.unchecked_transaction() {
                Ok(tx) => tx,
                Err(e) => {
                    tracing::warn!(
                        op = "task_llm_calls transaction",
                        error = e.to_string(),
                        "任务 LLM 调用追踪落库失败"
                    );
                    return;
                }
            };
            let result = tx.execute(
                "INSERT INTO task_llm_calls (id, task_id, phase, step_index, model, prompt_summary, response_summary, prompt_tokens, completion_tokens, reasoning_tokens, elapsed_ms, status, created_at, finish_reason) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    Uuid::new_v4().to_string(),
                    task_id,
                    phase,
                    step_index.map(|i| i as i64),
                    model,
                    truncate_chars(&prompt_summary, 4000),
                    truncate_chars(response, 2000),
                    p,
                    c,
                    r,
                    elapsed.as_millis() as i64,
                    status,
                    now_iso(),
                    finish_reason,
                ],
            );
            if let Err(e) = result {
                tracing::warn!(
                    op = "task_llm_calls insert",
                    error = e.to_string(),
                    "任务 LLM 调用追踪落库失败"
                );
                return; // tx 未提交 → 回滚
            }
            let fr = finish_reason.to_string();
            let (seq, at) = match Self::persist_event(
                &tx,
                task_id,
                TaskEventKind::LlmCall,
                None,
                None,
                Some(detail.as_str()),
                Some(fr.as_str()),
                Some(phase),
                step_index,
            ) {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(
                        op = "task_llm_calls event",
                        error = e,
                        "任务 LLM 调用追踪落库失败(事件行)"
                    );
                    return; // 行与事件同回滚
                }
            };
            if let Err(e) = tx.commit() {
                tracing::warn!(
                    op = "task_llm_calls commit",
                    error = e.to_string(),
                    "任务 LLM 调用追踪落库失败(提交)"
                );
                return;
            }
            let finish_reason = fr;
            let finish_reason = if finish_reason.is_empty() {
                None
            } else {
                Some(finish_reason)
            };
            self.broadcast_event(Self::task_event_payload(
                task_id,
                TaskEventKind::LlmCall,
                None,
                None,
                Some(detail),
                finish_reason,
                Some(phase.to_string()),
                step_index,
                Some(seq),
                Some(at),
            ));
        })
    }

    /// 截断自愈留痕批量落库(问题①的单一实现):solo.rs 与 custom.rs 各自复用过
    /// 一段逐行同构的循环,现收拢于此——被截断的那次调用补落一行 status=error
    /// (response_summary 标注触发原因与重发预算),并补落其 usage。
    ///
    /// 为何要补 usage:被截断那次同样消耗 token,只记最终行会让 usage_total
    /// 少于调用明细求和(2026-09-10 实测修复口径)。
    /// 调用情况面板据此看到完整「截断 → 提高预算重发」链路,实际调用次数可考。
    ///
    /// 批次 4.2:入参为 task_core 中性 DTO `TruncationHeal`(不再引用 agents 层
    /// SelfHealRecord),转换在 task_engine 边界完成(见 task_engine::executor::to_self_heals)。
    pub(crate) fn record_self_heals(
        &self,
        task_id: &str,
        phase: &str,
        step_index: Option<usize>,
        model: &str,
        messages: &[LlmMessage],
        self_heals: &[crate::services::task_core::TruncationHeal],
    ) {
        for heal in self_heals {
            let heal_out = TaskGenOutput {
                text: String::new(),
                finish_reason: heal.finish_reason.clone(),
                prompt_tokens: heal.prompt_tokens,
                completion_tokens: heal.completion_tokens,
                reasoning_tokens: 0,
                reasoning_chars: 0,
                tool_calls: Vec::new(),
                dropped_tool_calls: 0,
            };
            self.record_llm_call(
                task_id,
                phase,
                step_index,
                model,
                messages,
                &format!(
                    "(截断自愈){},使用输出上限 {} 重试",
                    heal.note, heal.retried_max_tokens
                ),
                Some(&heal_out),
                Duration::ZERO,
                "error",
            );
            self.record_usage(task_id, phase, step_index, &heal_out);
        }
    }

    /// 调用追踪全量拉取(「调用情况」面板打开/事件重连时补拉),按发生顺序升序。
    pub(crate) fn list_llm_calls(&self, task_id: &str) -> Vec<TaskLlmCallRecord> {
        let Some(conn) = read_or_log(&self.db, "任务调用追踪 read") else {
            return Vec::new();
        };
        let mut stmt = match conn.prepare_cached(
            "SELECT id, task_id, phase, step_index, model, prompt_summary, response_summary, prompt_tokens, completion_tokens, reasoning_tokens, elapsed_ms, status, created_at, finish_reason \
                 FROM task_llm_calls WHERE task_id = ?1 ORDER BY created_at ASC, rowid ASC",
        ) {
            Ok(s) => s,
            Err(e) => return log_query_failure("任务调用追踪 prepare", e),
        };
        let query = stmt.query_map(params![task_id], |row| {
            Ok(TaskLlmCallRecord {
                id: row.get(0)?,
                task_id: row.get(1)?,
                phase: row.get(2)?,
                step_index: row.get(3)?,
                model: row.get(4)?,
                prompt_summary: row.get(5)?,
                response_summary: row.get(6)?,
                prompt_tokens: row.get(7)?,
                completion_tokens: row.get(8)?,
                reasoning_tokens: row.get(9)?,
                elapsed_ms: row.get(10)?,
                status: row.get(11)?,
                created_at: row.get(12)?,
                // 列由迁移保证存在(NOT NULL DEFAULT '');旧行读出 '' = 未知
                finish_reason: row.get(13)?,
            })
        });
        match query {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => log_query_failure("任务调用追踪 query_map", e),
        }
    }

    // ===== 任务消息(批次 R2:followup 追加指令 / plan_chat 规划对话) =====

    /// 任务消息落库:用户追加指令/规划对话的双方发言持久化(task_messages 表)。
    /// 落库成功即返回记录;不发射事件——消息增量经 status/plan 事件驱动前端
    /// 重拉详情(GET 响应携带 messages 全量)对齐,不引入新事件 kind。
    pub(crate) fn add_task_message(
        &self,
        task_id: &str,
        role: &str,
        kind: &str,
        content: &str,
    ) -> Result<TaskMessageRecord, String> {
        Self::blocking(|| {
            let record = TaskMessageRecord {
                id: Uuid::new_v4().to_string(),
                task_id: task_id.to_string(),
                role: role.to_string(),
                kind: kind.to_string(),
                content: content.to_string(),
                created_at: now_iso(),
            };
            let conn = self.db.write();
            conn.execute(
                "INSERT INTO task_messages (id, task_id, role, kind, content, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    record.id,
                    record.task_id,
                    record.role,
                    record.kind,
                    record.content,
                    record.created_at
                ],
            )
            .map_err(|e| format!("任务消息落库失败: {e}"))?;
            Ok(record)
        })
    }

    /// 任务消息全量列表(详情响应 messages 字段),按发生顺序升序
    /// (created_at 同毫秒时 rowid 兜底,与调用追踪同口径)。
    pub(crate) fn list_task_messages(&self, task_id: &str) -> Vec<TaskMessageRecord> {
        let Some(conn) = read_or_log(&self.db, "任务消息 read") else {
            return Vec::new();
        };
        let mut stmt = match conn.prepare_cached(
            "SELECT id, task_id, role, kind, content, created_at \
                 FROM task_messages WHERE task_id = ?1 ORDER BY created_at ASC, rowid ASC",
        ) {
            Ok(s) => s,
            Err(e) => return log_query_failure("任务消息 prepare", e),
        };
        // query_map 结果先绑定局部变量再 match(与 list_llm_calls 同口径):
        // 尾表达式直接 match 会触发 E0597(MappedRows 借用 stmt 的临时值 drop 顺序)
        let query = stmt.query_map(params![task_id], row_to_task_message);
        match query {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => log_query_failure("任务消息 query_map", e),
        }
    }

    /// 第 N 次追加的序号:kind=followup 的 user 消息计数。
    /// 约定在用户指令落库之后调用,返回值含本条在内(首轮追加 = 1)。
    pub(crate) fn followup_count(&self, task_id: &str) -> usize {
        let Some(conn) = read_or_log(&self.db, "追加计数 read") else {
            return 0;
        };
        conn.query_row(
            "SELECT COUNT(*) FROM task_messages WHERE task_id = ?1 AND kind = 'followup' AND role = 'user'",
            params![task_id],
            |row| row.get::<_, i64>(0),
        )
        .map(|n| n as usize)
        .unwrap_or(0)
    }

    // ===== 子任务 =====

    pub(crate) fn create_subtask(
        &self,
        task_id: &str,
        name: &str,
        instruction: &str,
    ) -> Result<String, String> {
        Self::blocking(|| {
            let id = Uuid::new_v4().to_string();
            let now = now_iso();
            let detail = format!("子任务「{name}」开始执行");
            let conn = self.db.write();
            // PRODCAP-1:事实行 + 事件行**同事务**;失败按既有语义报 Err(不静默丢)
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| format!("创建子任务失败(事务开启): {e}"))?;
            tx.execute(
                "INSERT INTO task_subtasks (id, task_id, name, instruction, status, result, error, created_at, updated_at, finished_at) \
                 VALUES (?1, ?2, ?3, ?4, 'running', '', '', ?5, ?5, '')",
                params![id, task_id, name, instruction, now],
            )
            .map_err(|e| format!("创建子任务失败: {e}"))?;
            let (seq, at) = Self::persist_event(
                &tx,
                task_id,
                TaskEventKind::Subtask,
                None,
                None,
                Some(detail.as_str()),
                None,
                None,
                None,
            )
            .map_err(|e| format!("创建子任务失败(事件落库): {e}"))?;
            tx.commit()
                .map_err(|e| format!("创建子任务失败(提交): {e}"))?;
            self.broadcast_event(Self::task_event_payload(
                task_id,
                TaskEventKind::Subtask,
                None,
                None,
                Some(detail),
                None,
                None,
                None,
                Some(seq),
                Some(at),
            ));
            Ok(id)
        })
    }

    pub(crate) fn set_subtask_status(
        &self,
        id: &str,
        status: TaskSubtaskStatus,
        result: Option<&str>,
        error: Option<&str>,
    ) -> bool {
        Self::blocking(|| {
            let conn = self.db.write();
            // 保持未提供字段不变:先读旧值(顺带取 task_id 供事件发射,避免额外查库)
            // finished_at 一并读出:终态只记首次(见下),不能无条件 now_iso() 覆盖
            let existing = conn
                .query_row(
                    "SELECT task_id, result, error, finished_at FROM task_subtasks WHERE id = ?1",
                    params![id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    },
                )
                .optional()
                .ok()
                .flatten();
            let (task_id, res, err, finished) = existing
                .map(|(t, r, e, f)| (Some(t), r, e, f))
                .unwrap_or((None, String::new(), String::new(), String::new()));
            let res = result.map(|s| s.to_string()).unwrap_or(res);
            let err = error.map(|s| s.to_string()).unwrap_or(err);
            // 首次进入终态才记 finished_at;pending/running 保持空串,重复置终态不改写首值
            let finished_at = if status.is_terminal() && finished.is_empty() {
                now_iso()
            } else {
                finished
            };
            // PRODCAP-1:事实写 + 事件落库同事务,提交后广播;task_id 缺失的子任务不发事件
            self.exec_with_event(
                &conn,
                task_id.as_deref(),
                "UPDATE task_subtasks SET status = ?1, result = ?2, error = ?3, updated_at = ?4, finished_at = ?5 WHERE id = ?6",
                params![status.as_str(), res, err, now_iso(), finished_at, id],
                TaskEventKind::Subtask,
                None,
                None,
                Some(format!("子任务状态更新为 {}", status.as_str())),
            )
        })
    }

    /// 子任务列表(读路径合并,可观测性问题⑤):DB(task_subtasks 表,legacy
    /// 逐步执行的子任务) + agent_subtask_service 内存覆盖层(multi/team 经 agentgo
    /// 排出的子 agent,task:{id} / task:{id}:main:{n} 虚拟 session 记录,批次 4.3b
    /// 起因 FK 守卫不落 agent_subtasks 表)。同一 id 覆盖层优先;合并后按
    /// created_at 升序(+id 字典序兜底,与同毫秒创建的团队子 agent 排序稳定)。
    /// 既定取舍:覆盖层随进程存活,重启后内存记录丢失,subtasks 仅剩 DB 行可见
    ///(multi/team 子 agent 为进程内执行单元,重启即中断,无持久化价值)。
    pub(super) fn list_subtasks(&self, task_id: &str) -> Vec<TaskSubtaskRecord> {
        // 覆盖层记录先收(task: 前缀虚拟 session 全部子 agent);
        // AgentSubtaskRecord → TaskSubtaskRecord 形状映射(status 走容错解析)
        let overlay: Vec<TaskSubtaskRecord> = self
            .agent_subtasks
            .list_by_session_prefix(&format!("task:{task_id}"))
            .into_iter()
            .map(|r| TaskSubtaskRecord {
                id: r.id,
                task_id: task_id.to_string(),
                name: r.name,
                instruction: r.instruction,
                status: TaskSubtaskStatus::from_str_lossy(&r.status),
                result: r.result,
                error: r.error,
                created_at: r.created_at,
                updated_at: r.updated_at,
                finished_at: r.finished_at,
            })
            .collect();
        let overlay_ids: std::collections::HashSet<String> =
            overlay.iter().map(|r| r.id.clone()).collect();

        let mut out = overlay;
        let Some(conn) = read_or_log(&self.db, "子任务列表 read") else {
            return out;
        };
        let mut stmt = match conn.prepare_cached(
            "SELECT id, task_id, name, instruction, status, result, error, created_at, updated_at, finished_at \
                 FROM task_subtasks WHERE task_id = ?1 ORDER BY created_at ASC",
        ) {
            Ok(s) => s,
            Err(e) => return log_query_failure("子任务列表 prepare", e),
        };
        let query = stmt.query_map(params![task_id], row_to_subtask);
        match query {
            Ok(rows) => {
                // 同一 id 覆盖层优先:DB 行与覆盖层冲突时丢弃 DB 行
                out.extend(
                    rows.filter_map(|r| r.ok())
                        .filter(|r| !overlay_ids.contains(r.id.as_str())),
                );
            }
            Err(e) => return log_query_failure("子任务列表 query_map", e),
        }
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        out
    }
}
