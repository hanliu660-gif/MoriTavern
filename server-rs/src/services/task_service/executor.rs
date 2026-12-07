// 后台执行引擎:启动/停止入口(run/stop/followup)、非流式 LLM 调用(generate_text)、
// 规划/步骤/汇总单次生成原语(plan_task/plan_revise/generate_step(_with)/summarize_task(_with))、
// 收尾(finalize_run 及 complete/planned/followup 的守门包装)。
// 执行主体已上 ModeExecutor 缝:legacy 三段式见 task_engine/legacy.rs,
// followup 见 task_engine/followup.rs。
// 批次 4.2:空输出分级重试与规划解析(原 retry_if_empty_output/generate_step_retry/
// plan_task_retry/plan_revise_retry/summarize_task_retry/parse_plan)**算法已上移
// task_engine/retry.rs + task_engine/parse.rs**(任务引擎职责),本文件只保留单次生成原语。
// 自 task_service.rs 拆分迁入,纯代码移动,逻辑不变;依赖经 `use super::*` 取自 mod.rs。
use super::*;
// 执行器终态值(批次 B 依赖倒置):finalize_terminal 按值分派落库
use crate::services::task_core::terminal::TaskTerminal;
// 部分成果兜底(提交 2):终态 result 为空时用已完成步骤的产出拼装(单一出处)
use crate::services::task_core::assemble_from_plan;

impl TaskService {
    // ===== 执行 =====

    /// 原子认领并启动后台执行；重跑清空旧成果，六模式统一由 TaskEngine 派发。
    pub fn run(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let _claim = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        let task = self.get(id).ok_or("任务不存在")?;
        if task.status == TaskStatus::Running || task.status == TaskStatus::Planning {
            return Err("任务已在执行中".into());
        }
        // planned = 计划已产出待批准(plan 模式):重入 run 会推翻待批准计划,须 approve 或 stop
        if task.status == TaskStatus::Planned {
            return Err("计划已产出待批准:请调用 approve 批准续跑,或 stop 放弃".into());
        }
        if !self.reset_task(id) {
            return Err("任务执行认领失败".into());
        }
        let (cancel, token) = self.register_cancel(id);
        let backend: std::sync::Arc<dyn crate::services::task_core::TaskBackend> = self.clone();
        let engine = crate::services::task_engine::TaskEngine::new(backend, self.engine.clone());
        engine.run_mode(&task, cancel, token);
        Ok(())
    }

    /// 批准计划(plan 模式特有):仅 planned 态合法;给了 plan 就替换落库。
    /// 随后置 planning 并 spawn 续跑:已批准计划(steps)随调用传入,由任务引擎
    /// 按 `exec_mode` 选执行器(缺省 ApprovedPlanExecutor 逐步骤执行);
    /// goal 为「目标 + 已批准计划」组合文本,供各步骤/各模式消息作整体上下文。
    ///
    /// `exec_mode`(2026-09-17):用户在批准界面选择的执行方式。非默认方式
    /// (solo/multi/team/custom)会以该模式**自行组织执行**——其中 team/custom
    /// 会用自己的规划/流程重写 tasks.plan(这是模式语义,非缺陷);已批准计划
    /// 始终作为 goal 里的权威上下文下发。
    pub fn approve(
        self: &Arc<Self>,
        id: &str,
        plan: Option<Vec<TaskStep>>,
        exec_mode: crate::models::types::TaskApproveExecMode,
    ) -> Result<(), String> {
        let _claim = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        let task = self.get(id).ok_or("任务不存在")?;
        if task.status != TaskStatus::Planned {
            return Err("仅待批准(planned)状态的任务可批准".into());
        }
        // 自定义流程模式依赖「可用的流程」:提前拒绝,避免批准后任务直接进 error
        //(custom 执行器在 run_inner 首行就要解析流程快照,取不到即整体失败)。
        // 校验与执行期**同一出处**(`resolve_task_flow`:绑定任务用其冻结快照、
        // 未绑定任务按当前流程),故这里只是提前一次干跑,规则不复制;
        // 该调用是纯读(不落快照——落库发生在执行器开跑时,避免批准与执行两个时刻的编排不一致)。
        if matches!(exec_mode, crate::models::types::TaskApproveExecMode::Custom) {
            self.resolve_task_flow(Some(&task))
                .map_err(|e| format!("选择自定义流程执行前需先确认可用流程:{e}"))?;
        }
        // SKY-9-L1:批准续跑是新的一轮交付,上一轮运行期自检结论已过期。
        // 在 set_plan / set_status 发事件之前清空,避免前端收到事件后短暂读到旧结论。
        let _ = self.clear_runtime_issues(id);
        let steps = match plan {
            Some(p) => {
                if p.is_empty() {
                    return Err("批准的计划不能为空数组".into());
                }
                let _ = self.set_plan(id, &p);
                p
            }
            None => {
                if task.plan.is_empty() {
                    return Err("任务尚无计划可批准".into());
                }
                task.plan.clone()
            }
        };
        if !self.set_status(id, TaskStatus::Planning) {
            return Err("任务执行认领失败".into());
        }
        // 批准即让 planned 态的预览 result 失效(提交 2):那条 result 是「待批准的计划清单」,
        // 只在 planned 态有语义。留着它会让续跑的失败/取消兜底因「result 非空」而跳过
        // (salvage_partial_result 的判据),用户手里就只剩一份**计划**被当成「已完成部分的
        // 成果」展示(2026-09-26 真模型 plan/写作 实测命中:某步已完成 560 字,成果卡里却仍是
        // 计划清单)。清空后:续跑成功由汇总文本落 result,失败/取消由兜底写已完成步骤的产出,
        // 两侧都是「真正产出」。只清 result 列,不发事件——紧随其后的 status/plan 写入各自发事件。
        let _ = self.clear_result(id);
        // 续跑的整体上下文:目标 + 已批准计划(编号列表)。
        // 2026-09-10 实测修复(F4):原始目标里可能写了步骤数量(如「三步计划」),
        // 而用户经 plan-chat 修订后计划步数已变——显式要求以已批准计划为准,
        // 否则汇总会沿用原始目标的旧步数描述,出现「标题三步、正文两步」的矛盾。
        let mut goal = format!(
            "用户目标:\n{}\n\n已批准的计划(请按计划执行并产出最终结果;该计划可能经用户修订,\
             步骤数量与内容一律以本清单为准,不要沿用目标描述中的步骤数量):\n",
            task.title
        );
        for (i, s) in steps.iter().enumerate() {
            goal.push_str(&format!("{}. {}:{}\n", i + 1, s.name, s.goal));
        }
        let (cancel, token) = self.register_cancel(id);
        let backend: std::sync::Arc<dyn crate::services::task_core::TaskBackend> = self.clone();
        let engine = crate::services::task_engine::TaskEngine::new(backend, self.engine.clone());
        engine.run_approved(&task, goal, steps, exec_mode, cancel, token);
        Ok(())
    }

    /// 六模式(task_engine)后台执行的成功收尾:仅自己仍是当前执行时写结果终态,
    /// 随后按 token 清理取消条目(与 finalize_run 同款「旧执行让位」语义)。
    /// 首轮产出同时落 assistant 消息(kind=result):任务模式的对话记录区按
    /// user/assistant 逐轮气泡呈现,首轮成果必须是一条完整的 assistant 发言,
    /// 否则用户指令历史里只有 followup 轮次、首轮产出无处可看(实跑问题 1)。
    pub(crate) fn complete_mode_run(
        &self,
        task_id: &str,
        token: u64,
        result: &str,
        status: TaskStatus,
        error: Option<&str>,
    ) {
        if self.is_current_run(task_id, token) {
            // 终态落库是完成路径的唯一事实落点:失败时任务会停在 Running(前端永远转圈),
            // 不能再继续写成果消息/收编子任务掩盖这个事实(2026-10-25 审计 P0)。
            if self.set_result_with_error(task_id, result, status, error) {
                let text = result.trim();
                if !text.is_empty() {
                    let _ = self.add_task_message(task_id, "assistant", "result", text);
                }
                // PRODCAP-3:终态收编未完成子任务(绝不置 done、result 原样;幂等)
                self.end_unfinished_subtasks(
                    task_id,
                    &format!("任务已结束({}),该子任务未完成", status.as_str()),
                );
            } else {
                tracing::error!(task_id, token, "任务终态落库失败(完成路径)");
            }
        }
        self.remove_cancel_if(task_id, token);
    }

    /// 续跑沿用执行 token 守门；合并成果与本轮 kind=followup 消息分开落库。
    pub(crate) fn complete_followup_run(
        &self,
        task_id: &str,
        token: u64,
        msg_text: &str,
        new_result: &str,
        status: TaskStatus,
        error: Option<&str>,
    ) {
        if self.is_current_run(task_id, token) {
            // 消息随终态事件驱动详情刷新，不另发事件。
            let _ = self.add_task_message(task_id, "assistant", "followup", msg_text);
            if self.set_result_with_error(task_id, new_result, status, error) {
                // PRODCAP-3:终态收编未完成子任务(与 complete_mode_run 同口径)
                self.end_unfinished_subtasks(
                    task_id,
                    &format!("任务已结束({}),该子任务未完成", status.as_str()),
                );
            } else {
                tracing::error!(task_id, token, "任务终态落库失败(followup 路径)");
            }
        }
        self.remove_cancel_if(task_id, token);
    }

    /// 六模式(task_engine)后台执行的取消/失败收尾:转调既有 finalize_run,语义不变。
    pub(crate) fn finalize_mode_run(
        &self,
        task_id: &str,
        token: u64,
        ended_by_cancel: bool,
        error: Option<&str>,
    ) {
        finalize_run(self, task_id, token, ended_by_cancel, error);
    }

    /// 当前 token 的计划清单落 result 并清理条目；approve 再登记新轮。
    pub(crate) fn planned_mode_run(&self, task_id: &str, token: u64, result: &str) {
        if self.is_current_run(task_id, token) && !self.set_planned_result(task_id, result) {
            tracing::error!(task_id, token, "计划清单落库失败(planned 路径)");
        }
        self.remove_cancel_if(task_id, token);
    }

    /// 终态收尾与启动/停止串行化；取消优先，旧 token 仍只清理自身。
    pub(crate) fn finalize_terminal(
        &self,
        task_id: &str,
        token: u64,
        terminal: TaskTerminal,
        ended_by_cancel: bool,
    ) {
        let _claim = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        // 自检 await 后取消优先；锁内重读通道，覆盖引擎读取取消值后 stop 的窄窗。
        if ended_by_cancel || self.run_cancelled(task_id, token) {
            self.finalize_mode_run(task_id, token, true, None);
            return;
        }
        match terminal {
            TaskTerminal::Complete {
                result,
                status,
                error,
            } => self.complete_mode_run(task_id, token, &result, status, error.as_deref()),
            TaskTerminal::AwaitApproval { plan_text } => {
                self.planned_mode_run(task_id, token, &plan_text)
            }
            TaskTerminal::Followup {
                msg_text,
                new_result,
                status,
                error,
            } => self.complete_followup_run(
                task_id,
                token,
                &msg_text,
                &new_result,
                status,
                error.as_deref(),
            ),
            TaskTerminal::Failed { error } => {
                self.finalize_mode_run(task_id, token, ended_by_cancel, error.as_deref())
            }
            TaskTerminal::Noop => self.remove_cancel_if(task_id, token),
        }
    }

    /// 终态追加指令(批次 R2a followup;R2b+ 扩 mode):仅 done/partial/error/ended 可追加,
    /// running/planning/planned 由 API 层预检 409(此处复核兜底竞态)。
    /// 用户指令落 task_messages(kind=followup, role=user)→ 任务回 running,
    /// 以「原目标 + 上轮 result + 追加指令」solo 续跑(复用 run_agent_loop 单轮
    /// 工具自循环,不重新规划)→ 产出落 assistant 消息;`mode=append`(默认)以
    /// 「追加 N」段附加进 result,`mode=replace` 用产出整体替换 result(段标「修订 N」),
    /// 以支持「压缩 / 重写 / 改前面」类指令(实测 append 无法表达,压缩后原文仍在)。
    /// 取消/失败语义与 run 对齐:stop 可中断(ended),失败落 error 文本。
    pub fn followup(
        self: &Arc<Self>,
        id: &str,
        content: &str,
        mode: TaskFollowupMode,
    ) -> Result<(), String> {
        let _claim = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        let task = self.get(id).ok_or("任务不存在")?;
        if !matches!(
            task.status,
            TaskStatus::Done | TaskStatus::Partial | TaskStatus::Error | TaskStatus::Ended
        ) {
            return Err(format!(
                "仅终态任务可追加指令(当前:{});执行中请等待或 stop,待批准请走批准/规划对话",
                task.status.as_str()
            ));
        }
        let content = content.trim();
        if content.is_empty() {
            return Err("追加指令不能为空".into());
        }
        // 用户指令先落库(第 N 次追加的 N 含本条:落库后计数即本轮序号)
        self.add_task_message(id, "user", "followup", content)?;
        let followup_no = self.followup_count(id);
        // 续跑上下文:原目标 + 上轮结果 + 追加指令(沿用原执行者身份与世界书,与 solo 同口径;
        // 人设档位已随 TM-SET-2 退役)。
        // replace 模式明确告知以本轮产出作为整体新版结果(旧结果仅作改写素材)。
        let mut goal = format!("用户目标:\n{}\n", task.title);
        if !task.result.trim().is_empty() {
            goal.push_str(&format!("\n已产出的结果:\n{}\n", task.result));
        }
        let tail = if mode == TaskFollowupMode::Replace {
            format!(
                "\n用户修订指令(第 {followup_no} 次修订):\n{content}\n\n\
                 请按修订指令重写整份结果:直接输出修订后的完整结果正文,它将整体替换旧结果,\
                 不要在输出中包含「修订」「追加」等字样的说明。"
            )
        } else {
            format!(
                "\n用户追加指令(第 {followup_no} 次追加):\n{content}\n\n\
                 请按追加指令在前述结果基础上继续,直接产出本轮追加的结果正文。"
            )
        };
        goal.push_str(&tail);
        let prev_partial = task.status == TaskStatus::Partial;
        let prev_result = task.result.clone();
        // 认领临界区内登记新 token 后再写 running，旧轮收尾不能插入。
        // SKY-9-L1:追加指令是新的一轮交付,上一轮运行期自检结论已过期。
        // 在写 status 事件之前清空,避免前端收到事件后短暂读到旧结论;
        // followup 不做文件交付门槛(可只回答文字),故本轮也不会重跑运行期自检。
        let _ = self.clear_runtime_issues(id);
        let (cancel, token) = self.register_cancel(id);
        if !self.set_status(id, TaskStatus::Running) {
            self.remove_cancel_if(id, token);
            return Err("任务执行认领失败".into());
        }
        // 经任务引擎派发 followup 执行器(统一派发点;收尾由执行器返回
        // TaskTerminal::Followup,引擎 finalize_terminal 转调 complete_followup_run)
        let backend: std::sync::Arc<dyn crate::services::task_core::TaskBackend> = self.clone();
        let engine = crate::services::task_engine::TaskEngine::new(backend, self.engine.clone());
        engine.run_followup(
            &task,
            goal,
            crate::services::task_engine::followup::FollowupParams {
                instruction: content.to_string(),
                followup_no,
                prev_result,
                prev_partial,
                mode,
            },
            cancel,
            token,
        );
        Ok(())
    }

    /// planned 计划修订：await 前认领，await 后按 token 提交；两段均与批准/停止互斥。
    /// LLM 调用不持 lifecycle 锁；停止或新轮接管后不覆盖计划。
    pub async fn plan_chat(
        self: &Arc<Self>,
        id: &str,
        message: &str,
    ) -> Result<Vec<TaskStep>, String> {
        let message = message.trim();
        if message.is_empty() {
            return Err("反馈内容不能为空".into());
        }
        let (task, history, cancel, token) = {
            let _claim = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            let task = self.get(id).ok_or("任务不存在")?;
            if task.status != TaskStatus::Planned {
                return Err(format!(
                    "仅待批准(planned)状态的任务可进行规划对话(当前:{})",
                    task.status.as_str()
                ));
            }
            // 历史先于本轮落库读取(本轮反馈单独成段,不重复进历史段)
            let history: Vec<TaskMessageRecord> = self
                .list_task_messages(id)
                .into_iter()
                .filter(|m| m.kind == "plan_chat")
                .collect();
            self.add_task_message(id, "user", "plan_chat", message)?;
            let (cancel, token) = self.register_cancel(id);
            (task, history, cancel, token)
        };
        // 侦察作用域(D1):与执行期同源解析(绑定工作区 → 该目录;未绑定 → 无)。
        // 修订是只读侦察,目录不可用时降级为「无作用域」而不是拒绝修订——口径同
        // plan_task 的「侦察失败不沉规划」。
        let scope = crate::tools::workspace_guard::scope_for_task(task.workspace.as_deref())
            .ok()
            .flatten();
        // 批次 4.2:重试/解析算法已上移 task_engine::retry(任务引擎职责)
        let revised = match crate::services::task_engine::retry::plan_revise_retry(
            self.as_ref(),
            &task,
            &history,
            message,
            &cancel,
            scope,
            crate::services::task_core::prompt_consts::StepCapability::ToolLoop,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                self.remove_cancel_if(id, token);
                return Err(e);
            }
        };
        let (steps, out) = revised;
        self.record_usage(id, "planner", None, &out);
        // await 已结束；校验归属与提交计划必须处于同一个短锁区。
        let _claim = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        let cancelled = *cancel.borrow();
        if cancelled || !self.is_current_run(id, token) {
            self.remove_cancel_if(id, token);
            return Err("任务已停止".into());
        }
        let _ = self.set_plan(id, &steps);
        // planned 态 result 语义 = 待批准计划清单:随修订同步刷新(批准区预览即新计划)
        let mut listing = format!("计划已修订,共 {} 步:", steps.len());
        for (i, s) in steps.iter().enumerate() {
            listing.push_str(&format!("\n{}. {}:{}", i + 1, s.name, s.goal));
        }
        let _ = self.set_planned_result(id, &listing);
        // assistant 修订说明落库:共 N 步 + 步骤名清单(截 200 字符防膨胀)
        let names = steps
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join("、");
        let names: String = names.chars().take(200).collect();
        let _ = self.add_task_message(
            id,
            "assistant",
            "plan_chat",
            &format!("计划已修订,共 {} 步:{}", steps.len(), names),
        );
        // 重发批准请求:计划已变,需用户重新审阅批准(前端经此事件刷新批准区)
        self.emit_event(
            TaskEventKind::ApprovalRequired,
            id,
            None,
            Some(TaskStatus::Planned),
            Some("计划已修订,待批准".into()),
        );
        self.remove_cancel_if(id, token);
        Ok(steps)
    }

    /// 停止:标记 ended + 发取消信号 + 结束未完成的子任务。
    /// 不再立即移除取消条目——由后台任务退出时按 token 清理,避免删掉
    /// 「stop 后立即重跑」的新执行条目。
    /// 六模式(multi/team)主 agent 经 agentgo 排出的子 agent 一并结束
    ///(task:{id} 前缀虚拟 session 的内存记录),防 stop 后残留孤儿后台任务。
    pub fn stop(&self, id: &str) -> bool {
        self.finish_ended(id, None)
    }

    /// 以 ended 收尾的**唯一实现**(提交 3 · D7):用户点 stop(`reason = None`)与
    /// 空闲看守自动收尾(`reason = Some("空闲超时自动收尾:…")`)必须走同一条路径——
    /// 两条各写一份必然漂移(谁先补成果、谁发取消、子任务怎么收)。
    ///
    /// 顺序:部分成果兜底(提交 2)→ 置 ended → 补原因(只写 error 列)→ 发取消信号 →
    /// 结束未完成子任务。原因用 `set_error_only` 而非 `set_error`:后者会把状态改成
    /// error,而这里语义是**正常收尾**(与 stop 同源),status 必须是 ended。
    /// `reason = None`(用户主动停止)不写 error 列——「用户停了」不需要解释。
    pub(super) fn finish_ended(&self, id: &str, reason: Option<&str>) -> bool {
        let _claim = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        // 部分成果兜底(提交 2):先把已完成步骤的产出写进 result,再置 ended——
        // 终态一可见就已带成果,不出现「点了停止、成果还没落库」的空窗;
        // 执行器随后收尾时因 result 非空自动跳过(同一判据,幂等)。
        salvage_partial_result(self, id);
        let changed = self.set_status(id, TaskStatus::Ended);
        if let Some(r) = reason {
            // 终态已是 ended:这里只补「为什么结束」(写库成功后发 status 事件,detail 带原因)
            self.set_error_only(id, r);
        }
        self.signal_cancel(id);
        // 终态收编:先 DB 子任务表(PRODCAP-3 核心),再中断 agentgo 后台子 agent
        //(D7 既有语义:stop/空闲自愈时真中断在跑的子 agent,防 stop 后残留继续烧 token)
        self.end_unfinished_subtasks(id, "任务已结束(ended),该子任务未完成");
        self.agent_subtasks
            .end_by_session_prefix(&format!("task:{id}"));
        changed
    }

    /// 终态收编未完成子任务(PRODCAP-3):把该任务在**子任务表(task_subtasks)**里仍挂
    /// `pending`/`running` 的行统一置 `ended`(error 记原因、`finished_at` 记首次终态时刻)
    /// ——**只收编、不伪造**:绝不置 `done`、`result` 原样保留;已终态的行不碰(过滤条件 +
    /// `set_subtask_status` 的首值语义共同保证幂等,重复调用各列不变)。
    ///
    /// 覆盖范围(实现期裁定的边界,就地登记):
    ///   - **DB 行**:所有终态路径都收编——成功/followup 收尾(`complete_*`)、失败收尾
    ///     (`finalize_run`)、stop/空闲自愈(`finish_ended`);重启孤儿恢复同口径
    ///     (`recover_orphan_tasks` 批量 SQL,启动期无客户端故不发事件)。
    ///   - **agentgo 内存覆盖层不在此方法内**:后台子 agent 的**中断**保持 D7 口径
    ///     (仅 stop/空闲自愈,见 `finish_ended` 的显式调用)。成功/失败终态**不中断**
    ///     在跑的子 agent——它们自行完成并落各自终态(截断/失败定性对用户可读;
    ///     既有回归用例以该语义锁定),防烧边界由 PRODCAP-2 的语义熔断承担。
    ///     曾尝试在成功路径一并中断,命中真实回归(子 agent 未跑完即被收编为 ended),
    ///     故收窄回本范围。
    ///   - `planned` 不是终态,不收编。
    pub(crate) fn end_unfinished_subtasks(&self, task_id: &str, reason: &str) {
        for st in self.list_subtasks(task_id) {
            if st.status == TaskSubtaskStatus::Running || st.status == TaskSubtaskStatus::Pending {
                // 覆盖层记录不落 DB:这里的 UPDATE 对其零命中(no-op),其生命周期由
                // `AgentSubtaskService` 自己的路径管理(见上「覆盖范围」)
                self.set_subtask_status(&st.id, TaskSubtaskStatus::Ended, None, Some(reason));
            }
        }
    }

}

/// 后台执行退出收尾:仅当自己仍是该任务当前执行时才写终态(旧执行在重跑后让位,
/// 不覆盖新任务状态),并按 token 清理取消条目(不删新执行的条目)。
///
/// 部分成果兜底(提交 2 · D2):写终态**前**先补 result——若 tasks.result 仍为空而
/// plan 里已有「已完成且有产出」的步骤,把它们的产出拼装写回(单一出处
/// `task_core::assemble_from_plan`)。取消(ended)与失败(error)两条路径都适用:
/// 状态与错误文本一字不改,只让已完成的工作可被用户看到。
/// `stop()` 也在置 ended 前调用同一个 [`salvage_partial_result`]——那条路径的终态由
/// 请求侧直接写入,执行器收尾要晚一拍,先补一次才能让「已停止」一出现就带成果。
/// 取「读库兜底」而非给 `TaskTerminal::Failed` 加字段:改动面更小,且一并覆盖
/// 引擎 Err 兜底(task_engine/mod.rs 的 Err 分支)、模式自报 Failed、取消三条路径。
fn finalize_run(
    deps: &TaskService,
    task_id: &str,
    token: u64,
    ended_by_cancel: bool,
    error: Option<&str>,
) {
    if deps.is_current_run(task_id, token) {
        salvage_partial_result(deps, task_id);
        // 终态落库必须成功:写失败时任务会停在 Running(前端永远转圈),
        // 且无任何日志可查——故此处检查返回值并显式告警,不再静默吞掉。
        if ended_by_cancel {
            if !deps.set_status(task_id, TaskStatus::Ended) {
                tracing::error!(
                    task_id = task_id,
                    token = token,
                    status = "ended",
                    "任务终态落库失败(取消路径):任务可能停留在 Running,请检查数据库写入"
                );
            }
            // PRODCAP-3:终态收编未完成子任务(与 stop 同口径;幂等、不伪造)
            deps.end_unfinished_subtasks(task_id, "任务已结束(ended),该子任务未完成");
        } else if let Some(e) = error {
            if !deps.set_error(task_id, e) {
                tracing::error!(
                    task_id = task_id,
                    token = token,
                    error = e,
                    status = "error",
                    "任务终态落库失败(错误路径):任务可能停留在 Running,请检查数据库写入"
                );
            }
            // PRODCAP-3:错误终态同样不留 running/pending 子任务
            deps.end_unfinished_subtasks(task_id, "任务已结束(error),该子任务未完成");
        }
    }
    deps.remove_cancel_if(task_id, token);
}

/// 终态前的部分成果兜底:result 为空且 plan 有已完成步骤 → 拼装写回。
/// 读不到任务、已有 result、无任何可拼装内容三种情况一律不动(不伪造成果)。
fn salvage_partial_result(deps: &TaskService, task_id: &str) {
    let Some(task) = deps.get(task_id) else {
        return;
    };
    if !task.result.trim().is_empty() {
        return;
    }
    if let Some(text) = assemble_from_plan(&task.plan) {
        if !deps.set_result_only(task_id, &text) {
            tracing::warn!(
                task_id = task_id,
                "部分成果兜底落库失败:已完成步骤的产出未能写入 result"
            );
        }
    }
}
