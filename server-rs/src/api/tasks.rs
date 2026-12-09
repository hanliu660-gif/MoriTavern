// 任务模式路由:/api/tasks(列表/新建/详情/执行/批准/停止/删除/事件 SSE 流)
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::workspace::validate_workspace;
use crate::api::{db_err, err_with_code, not_found, validation, ErrorCode, WithStatus};
use crate::models::types::{
    SseEvent, TaskApproveExecMode, TaskFollowupMode, TaskRunMode, TaskStatus, TaskStep,
};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::Event;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::convert::Infallible;
use std::sync::Arc;

mod artifacts;
mod attachments;
mod changes;
mod detail;
mod trace;
// 任务待确认工具调用快照(2026-11-06 三档授权;拆出以守住本文件 file-size 基线)
mod tool_authorizations;
use detail::{TaskDetailResponse, TaskUsageTotalResponse};
// 草稿产物与回收端点已搬进 `artifacts.rs`(ATTACH-1,纯代码移动):路由层仍按
// `tasks::task_artifacts` 等旧名字引用,签名与线格式不变。
pub use artifacts::{scratch_cleanup, task_artifact_download, task_artifacts};
pub use attachments::{attachment_delete, attachment_list, attachment_upload};
pub use changes::{
    file_change_diff, file_change_rollback, file_change_rollback_all, file_changes,
    file_changes_patch, ChangePathQuery,
};
pub use tool_authorizations::list_tool_authorizations;
pub use trace::list_trace;

#[derive(Deserialize)]
pub struct CreateTaskBody {
    pub title: String,
    /// 执行者库 id(可选;缺省 = 通用执行者)。指向 data/task_executors.json,
    /// 不存在的 id 由服务层静默丢弃(执行者属可选增强,不该让创建失败)。
    #[serde(default)]
    pub executor_id: Option<String>,
    /// 兼容字段:旧客户端的角色卡执行者。执行身份已与角色卡解耦(执行者只认
    /// `executor_id`;两者同时给出时以执行者为准),但本字段仍被接受并**原样落库**,
    /// 供旧任务语义使用(世界书按角色过滤 / 占位符渲染 / `character_prompt` 工具读取)。
    /// 新前端不再发送;保留接受只为旧客户端请求不 400。
    #[serde(default)]
    pub character_id: Option<String>,
    /// 执行模式(批次 4 六模式):缺省 legacy;未知值严格拒绝(400),
    /// DB 读取侧的容错回退(from_str_lossy)不用于 API 入参。
    #[serde(default)]
    pub task_mode: Option<String>,
    /// **绑定的自定义流程 id**(二维批次 5a;仅 custom 模式可用,缺省 = 跟随当前流程)。
    ///
    /// 可选 = 旧客户端行为不变。给了就「绑定即冻结」:创建时按该流程落一份快照
    /// (存在 + 启用 + 结构 + 可达引用链校验,失败 400 且**不建行**),此后改流程 /
    /// 换当前流程都不影响这个任务。非 custom 模式给了该字段 → 400(不接受
    /// 「字段存在但静默无效」)。
    #[serde(default)]
    pub flow_id: Option<String>,
    /// **对比模式的可调用流程名单**(二维批次 7b;仅 custom 模式可用)。
    ///
    /// 非空即「根流程照常执行 + 名单内流程作为 `run_flow` 工具释放给宽松节点」;
    /// 给了空数组(含全空白项)→ 400(空名单 = 名存实亡,要跑强制模式就别带这个键);
    /// 非 custom 给了 → 400。成员须存在且启用,成员结构不合法同样 400(逐项点名)。
    #[serde(default)]
    pub flow_ids: Option<Vec<String>>,
    /// **任务级连接**(A 批 B1;缺省 = 跟随设置的默认连接)。
    ///
    /// 语义:该任务**所有** LLM 调用的缺省连接(指向 `settings.json` 的 `connections[].id`),
    /// 与 `task_mode` 无关(绑的是 provider,不是编排);节点级 `PlanStep.connection_id`
    /// 仍然优先。创建期校验「存在且启用」,失败 400 并点名连接——任务不可跨机搬运,
    /// 故不像流程库那样把引用校验推迟到运行期。运行期引用失效即明确报错,不静默回退。
    #[serde(default)]
    pub connection_id: Option<String>,
    /// **绑定的工作区**(编码通道批次 1;缺省/空串 = 不绑定,旧客户端零变化)。
    ///
    /// 非空时必须是**已存在的目录**:创建期 canonicalize 后**冻结**落库(此后目录被移走
    /// 或删除,任务会以明确错误终止,不静默降级)。工作区是 `fs_*` 工具族的路径闸门根,
    /// 也是 `bash` 的 cwd 缺省与 jail 边界。与数据目录的双向包含关系一律拒绝
    /// (不许把工作区指进数据目录,也不许让数据目录落在工作区内)。
    #[serde(default)]
    pub workspace: Option<String>,
    /// 任务模式工具授权档位(2026-11-06):`step`/`workspace`/`auto`;
    /// 缺省 = None(旧行为 deny_dangerous),未知值 400。
    #[serde(default)]
    pub tool_authorization: Option<String>,
}

#[derive(Deserialize)]
pub struct ApproveTaskBody {
    /// 可携修改后计划(整体替换 tasks.plan);None = 按已产出计划原样批准
    #[serde(default)]
    pub plan: Option<Vec<TaskStep>>,
    /// 本次批准续跑的执行方式(2026-09-17):缺省 = approved_plan(按计划逐步执行,
    /// 即改造前行为);可选 solo/multi/team/custom。未知值 400。
    /// 不改 tasks.task_mode(仍为 plan,记录任务当初怎么产出计划)。
    #[serde(default)]
    pub exec_mode: Option<String>,
}

/// followup 追加指令请求体(批次 R2a):content 为追加指令原文。
/// mode(批次 R2b+):append 缺省 | replace(整体替换 result);未知值 400。
#[derive(Deserialize)]
pub struct FollowupTaskBody {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub mode: Option<String>,
}

/// plan-chat 规划对话请求体(批次 R2b):message 为本轮反馈原文。
#[derive(Deserialize)]
pub struct PlanChatBody {
    #[serde(default)]
    pub message: String,
}

pub async fn list(State(state): State<Arc<AppState>>) -> Response {
    let svc = state.tasks.clone();
    match state.db_call(move || svc.list()).await {
        Err(e) => db_err(&e),
        Ok(tasks) => Json(json!({ "tasks": tasks })).into_response(),
    }
}

/// 校验创建请求里的工作区并**冻结**为规范化绝对路径(编码通道批次 1)。
///
/// 2026-09-30(CODE-4):实现与单测已搬到 `api::workspace`——探测端点与创建期必须共用
/// 同一把尺,故它不再是 tasks.rs 的私有函数;此处保留调用点,不复制比较逻辑。
pub async fn create(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CreateTaskBody>,
) -> Response {
    // 任务模式严格解析:未知值 400「未知任务模式」(from_str_lossy 仅用于 DB 读侧容错)
    let mode = match body.task_mode.as_deref() {
        None => TaskRunMode::Legacy,
        Some(s) => match TaskRunMode::from_str_strict(s) {
            Some(m) => m,
            None => {
                return validation(format!(
                    "未知任务模式:{s}(可选:legacy/solo/multi/plan/team/custom)"
                ));
            }
        },
    };
    let svc = state.tasks.clone();
    let executor_id = body.executor_id.clone();
    let character_id = body.character_id.clone();
    let flow_id = body.flow_id.clone();
    let flow_ids = body.flow_ids.clone();
    let connection_id = body.connection_id.clone();
    // 工作区(编码通道批次 1):创建期校验 + canonicalize 冻结;数据目录包含关系双向拒绝
    let workspace = match validate_workspace(body.workspace.as_deref(), &state.config.data_dir) {
        Ok(w) => w,
        Err(e) => return validation(e),
    };
    // 三档授权(2026-11-06):严格解析;缺省 None = 旧行为,未知值 400。
    let tool_authorization = match body.tool_authorization.as_deref().map(str::trim) {
        None => None,
        Some("") => None,
        Some(s) => match crate::models::tool_policy::TaskAuthorizationMode::parse(s) {
            Some(m) => Some(m),
            None => return validation(format!("未知任务授权档位:{s}(可选:step/workspace/auto)")),
        },
    };
    match state
        .db_call(move || {
            svc.create(
                &body.title,
                executor_id.as_deref(),
                character_id.as_deref(),
                mode,
                flow_id.as_deref(),
                flow_ids.as_deref(),
                connection_id.as_deref(),
                workspace.as_deref(),
                tool_authorization,
            )
        })
        .await
    {
        Err(e) => db_err(&e),
        Ok(Ok(task)) => Json(json!({ "ok": true, "task": task }))
            .into_response()
            .with_status(StatusCode::CREATED),
        Ok(Err(e)) => validation(e),
    }
}

/// POST /api/tasks/{id}/bind:改绑编排(A 批 B3)——全量替换 `flow_id` / `flow_ids`
/// 并**重新冻结**快照(改绑即重冻结;历史 plan 行不动)。
///
/// 体语义:缺省/`null` 的 `flow_id` = 跟随当前流程(等价于解绑);`flow_ids: []` = 强制模式
/// (清空名单)。两者都是**全量替换**——不设「缺键 = 不改」的第三种含义,避免歧义。
#[derive(Deserialize)]
pub struct BindTaskBody {
    #[serde(default)]
    pub flow_id: Option<String>,
    #[serde(default)]
    pub flow_ids: Vec<String>,
}

/// 改绑编排:仅 custom 模式、且非 planning/running/planned 态(进行中改绑会撕裂本轮快照)。
pub async fn bind(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<BindTaskBody>,
) -> Response {
    let svc = state.tasks.clone();
    match state
        .db_call(move || svc.bind(&id, body.flow_id.as_deref(), &body.flow_ids))
        .await
    {
        Err(e) => db_err(&e),
        // 不存在 → 404(与 followup 同款:服务层只报语义错误,「查不到」由 API 定状态码)
        Ok(Ok(None)) => not_found("任务不存在"),
        Ok(Ok(Some(task))) => Json(json!({ "ok": true, "task": task })).into_response(),
        Ok(Err(e)) => validation(e),
    }
}

pub async fn get(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.tasks.clone();
    match state
        .db_call(move || {
            let found = svc.get_with_subtasks(&id);
            found.map(|(task, subtasks)| {
                let (p, c, r) = svc.usage_total(&task.id);
                // 批次 R2:用户指令历史(followup 追加 / plan_chat 规划对话),
                // created_at 升序;无消息任务为空数组(前端零特判)
                let messages = svc.list_task_messages(&task.id);
                // 二维批次 5a:本任务的流程快照(入口 + 可达子流程闭包)。
                // 只在**详情**下发(列表接口不带——快照是 O(流程库) 体积);
                // 未绑定且未跑过的任务为 None(前端按 optional 容错,零噪音)。
                // 运行态徽标读它而不是「当前流程库」,于是改流程/换当前流程都不再让徽标漂移。
                let flow_snapshot = svc.flow_snapshot(&task.id);
                // 工作区画像(CODE-4,2026-09-30):详情读取时**实时**探测,不落库——
                // 目录内容会变,落库就与「创建期冻结」的 workspace 语义混淆。
                // 未绑定工作区 → None(前端不渲染该行,零 IO)。
                let workspace_profile = task
                    .workspace
                    .as_deref()
                    .map(|ws| crate::services::workspace_profile::probe(std::path::Path::new(ws)));
                let delivery = svc.delivery_summary(&task);
                // 任务附件(ATTACH-1):恒为数组(无附件即空数组),与交付摘要的
                // 「未绑定 → null」不同——附件清单没有「不适用」状态。
                let attachments = svc.list_attachments(&task.id).unwrap_or_else(|e| {
                    tracing::warn!(task_id = task.id.as_str(), "读取任务附件清单失败: {e}");
                    Vec::new()
                });
                (
                    task,
                    subtasks,
                    p,
                    c,
                    r,
                    messages,
                    flow_snapshot,
                    workspace_profile,
                    delivery,
                    attachments,
                )
            })
        })
        .await
    {
        Err(e) => db_err(&e),
        Ok(Some((
            task,
            subtasks,
            p,
            c,
            r,
            messages,
            flow_snapshot,
            workspace_profile,
            delivery,
            attachments,
        ))) => Json(TaskDetailResponse::new(
            task,
            subtasks,
            (p, c, r),
            messages,
            flow_snapshot,
            workspace_profile,
            delivery,
            attachments,
        ))
        .into_response(),
        Ok(None) => not_found("任务不存在"),
    }
}

/// `GET /api/tasks/events` 查询体(PRODCAP-1,均为**加性**参数):
/// 两个都缺省时与改造前逐字一致(全局实时流)。
#[derive(Deserialize)]
pub struct EventsStreamQuery {
    /// 只订阅该任务的事件,并从 `after` 起**回放其历史**(见 handler 文档);
    /// 缺省 = 全局流(所有任务的实时帧,不过滤、不回放)。
    #[serde(default)]
    pub task_id: Option<String>,
    /// 回放起点:补发 `seq > after` 的历史帧;仅带 `task_id` 时生效,缺省 0。
    #[serde(default)]
    pub after: Option<u64>,
}

/// GET /api/tasks/events:任务事件 SSE 流(WP4 任务模式实时化,取代前端轮询)。
/// 订阅 TaskService 的 broadcast 通道并逐条转发为 data 帧(与 /api/chat/send 同款
/// KeepAlive 30s + CACHE_CONTROL no-cache);接收滞后(Lagged)记 warn 后跳过积压
/// 继续,通道关闭(Closed)结束流。
///
/// **PRODCAP-1 回放(加性)**:带 `task_id` 时**先订阅、再回放**该任务 `seq > after`
/// 的历史帧,然后续实时;回放集合与实时流重复的 seq 按 `last_yielded` 单调过滤去重,
/// 调用方「从断点接上」无需自己处理历史与实时的交错。不带 `task_id` 时 `after` 被忽略、
/// 行为与改造前一致——旧客户端零变化。
pub async fn events(
    State(state): State<Arc<AppState>>,
    Query(q): Query<EventsStreamQuery>,
) -> Response {
    // ① 先订阅(同步、瞬时):订阅之后的实时帧都进 rx,与随后读的历史之间无缝隙
    let mut rx = state.tasks.subscribe();
    let scoped = q.task_id.clone();
    let after = q.after.unwrap_or(0);
    // ② 再读历史(经 blocking 池,不在 async 线程上做同步 IO)
    let mut history: Vec<SseEvent> = Vec::new();
    if let Some(tid) = scoped.clone() {
        let svc = state.tasks.clone();
        let query_id = tid.clone();
        match state
            .db_call(move || svc.list_events_replay(&query_id, after))
            .await
        {
            Ok(Ok((h, truncated))) => {
                if truncated {
                    tracing::warn!(
                        task_id = tid.as_str(),
                        after = after,
                        "任务事件回放起点早于保留窗口,更早事件已清理(客户端将看到 seq 缺口)"
                    );
                }
                history = h;
            }
            // 回放读失败不能伪装成「无历史」只续实时流:客户端会把缺失当权威
            // (2026-10-25 审计 P1)。在流开始前返回 500,让前端走重连/兜底轮询。
            Ok(Err(e)) => return db_err(&e),
            Err(e) => return db_err(&e),
        }
    }
    let stream = async_stream::stream! {
        // 回放:按 seq 升序逐帧下发,并记录最后下发位置供实时流去重
        let mut last_yielded: u64 = after;
        for event in history {
            if let SseEvent::Task { seq: Some(s), .. } = &event {
                last_yielded = last_yielded.max(*s);
            }
            let json_str = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
            yield Ok::<Event, Infallible>(Event::default().data(json_str));
        }
        loop {
            match rx.recv().await {
                Ok(event) => {
                    if let Some(tid) = scoped.as_deref() {
                        // 带 task_id = 只转发该任务的 Task 帧(非 Task 帧与他任务帧一律丢弃)
                        let SseEvent::Task { task_id, seq, .. } = &event else {
                            continue;
                        };
                        if task_id != tid {
                            continue;
                        }
                        if let Some(s) = seq {
                            if *s <= last_yielded {
                                // 与回放集合重复的实时帧(订阅先于回放,必然存在重叠)
                                continue;
                            }
                            last_yielded = *s;
                        }
                    }
                    let json_str = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
                    yield Ok::<Event, Infallible>(Event::default().data(json_str));
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    // 滞后意味着前端已丢失事件(面板会短暂与后端不一致),属真实可观测
                    // 异常而非调试噪声,故记 warn;前端依 5s 兜底轮询 + PRODCAP-1 的
                    // `seq > lastSeq + 1` 补拉恢复一致。
                    tracing::warn!(skipped = skipped, "任务事件 SSE 接收滞后,跳过积压事件");
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    // 装配单点在 api::util::sse_response(KeepAlive 30s + no-transform),
    // 与 /api/chat/send 共用——两处必须一致,见该函数注释。
    super::sse_response(stream)
}

/// `GET /api/tasks/{id}/events` 查询体(补拉,PRODCAP-1)。
#[derive(Deserialize)]
pub struct TaskEventsQuery {
    /// 只要 `seq > after` 的事件;缺省 0 = 从窗口内最早一条起。
    #[serde(default)]
    pub after: Option<u64>,
    /// 返回条数上限;缺省 500,夹取 `1..=1000`(防一次拉爆)。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// GET /api/tasks/{id}/events:任务事件补拉(PRODCAP-1)。
///
/// 无流场景的**权威来源**(前端检测到 `seq` 缺口 / 重连补偿 / 兜底轮询):
/// 返回与 SSE 帧**同形**的事件数组(`seq` 升序,含 `type`/`task_id`/`seq`/`at`),
/// 前端可原样走同一分发,不搞第二套形状。
/// `truncated=true` 表示请求起点早于保留窗口(每任务 2000 条),更早事件已被清理——
/// 明确告知而不是假装「没有更多」;**`after` 超过最新 seq 返回空数组,不是 404**。
/// 统一把同步 DB/FS 响应逻辑卸载到阻塞线程池，避免在 Tokio worker 上阻塞锁与磁盘 IO。
pub(super) async fn run_blocking_resp(
    state: &Arc<AppState>,
    f: impl FnOnce(Arc<AppState>) -> Response + Send + 'static,
) -> Response {
    let st = state.clone();
    match state.db_call(move || f(st)).await {
        Err(e) => db_err(&e),
        Ok(resp) => resp,
    }
}

pub async fn list_events(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<TaskEventsQuery>,
) -> Response {
    let after = q.after.unwrap_or(0);
    let limit = q.limit.unwrap_or(500).clamp(1, 1000);
    run_blocking_resp(&state, move |st| {
        if st.tasks.get(&id).is_none() {
            return not_found("任务不存在");
        }
        match st.tasks.list_events(&id, after, limit) {
            Err(e) => db_err(&e),
            Ok((events, truncated)) => {
                Json(json!({ "events": events, "truncated": truncated })).into_response()
            }
        }
    })
    .await
}

/// GET /api/tasks/{id}/calls:任务 LLM 调用追踪全量列表(批次 3「调用情况」面板;
/// 面板打开/事件重连时经本端点补拉,实时增量走 kind=llm_call 事件)。
pub async fn list_calls(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.tasks.clone();
    match state.db_call(move || svc.list_llm_calls(&id)).await {
        Err(e) => db_err(&e),
        Ok(calls) => Json(json!({ "calls": calls })).into_response(),
    }
}

/// 全部任务 token 累计(侧栏任务模式「全局累计」)。
pub async fn usage_total(State(state): State<Arc<AppState>>) -> Response {
    let svc = state.tasks.clone();
    match state.db_call(move || svc.all_usage_total()).await {
        Err(e) => db_err(&e),
        Ok((p, c, r)) => Json(TaskUsageTotalResponse::from_counts(p, c, r)).into_response(),
    }
}

pub async fn run(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.tasks.clone();
    match state.db_call(move || svc.run(&id)).await {
        Err(e) => db_err(&e),
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => validation(e),
    }
}

/// POST /api/tasks/{id}/approve:批准计划(plan 模式特有)。
/// 仅 planned 态合法(其余 400);body 可携修改后 plan(整体替换);
/// `exec_mode` 决定续跑执行方式(缺省 approved_plan = 按计划逐步执行,即改造前行为)。
pub async fn approve(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<ApproveTaskBody>,
) -> Response {
    // 严格解析执行方式:未知值 400(与 create 的 task_mode 同款口径,
    // 不用容错回退——批准是显式用户动作,静默回退会让用户以为选了别的模式)
    let exec_mode = match body.exec_mode.as_deref() {
        None => TaskApproveExecMode::ApprovedPlan,
        Some(s) => match TaskApproveExecMode::from_str_strict(s) {
            Some(m) => m,
            None => {
                return validation(format!(
                    "未知执行方式:{s}(可选:approved_plan/solo/multi/team/custom)"
                ));
            }
        },
    };
    let svc = state.tasks.clone();
    match state
        .db_call(move || svc.approve(&id, body.plan, exec_mode))
        .await
    {
        Err(e) => db_err(&e),
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => validation(e),
    }
}

/// POST /api/tasks/{id}/followup:终态任务追加指令(批次 R2a;R2b+ 扩 mode)。
/// 校验顺序:空指令 400(VALIDATION,先于状态门禁)→ 非法 mode 400 → 不存在
/// 404(NOT_FOUND)→ 非终态(running/planning/planned/pending)409(CONFLICT)→
/// service 层复核(预检后状态竞态变化,同样 409)。
/// body.mode:append(缺省/空,历史行为,产出追加进 result)|replace(产出整体替换
/// result,用于「压缩/重写/改前面」类指令);未知值 400。
/// 成功 200:用户指令已落 task_messages 并 spawn solo 续跑,前端经
/// status 事件(running → done/partial)感知生命周期,详情重拉携带 messages。
pub async fn followup(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<FollowupTaskBody>,
) -> Response {
    let content = body.content.trim().to_string();
    if content.is_empty() {
        return err_with_code(
            ErrorCode::Validation,
            "追加指令不能为空",
            StatusCode::BAD_REQUEST,
        );
    }
    // mode 严格解析:缺省/空 = append(旧客户端零变化);未知值 400(与 task_mode 同口径)
    let mode = match body.mode.as_deref() {
        None | Some("") => TaskFollowupMode::Append,
        Some(s) => match TaskFollowupMode::from_str_strict(s) {
            Some(m) => m,
            None => {
                return err_with_code(
                    ErrorCode::Validation,
                    format!("未知追加模式:{s}(可选:append/replace)"),
                    StatusCode::BAD_REQUEST,
                )
            }
        },
    };
    let svc = state.tasks.clone();
    let id_probe = id.clone();
    let found = match state.db_call(move || svc.get(&id_probe)).await {
        Err(e) => return db_err(&e),
        Ok(t) => t,
    };
    let Some(task) = found else {
        return err_with_code(ErrorCode::NotFound, "任务不存在", StatusCode::NOT_FOUND);
    };
    if !matches!(
        task.status,
        TaskStatus::Done | TaskStatus::Partial | TaskStatus::Error | TaskStatus::Ended
    ) {
        return err_with_code(
            ErrorCode::Conflict,
            format!(
                "仅终态任务可追加指令(当前:{});执行中请等待或 stop,待批准请走批准/规划对话",
                task.status.as_str()
            ),
            StatusCode::CONFLICT,
        );
    }
    let svc = state.tasks.clone();
    match state
        .db_call(move || svc.followup(&id, &content, mode))
        .await
    {
        Err(e) => db_err(&e),
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        // 复核失败(竞态:预检通过后状态被 stop/重跑改变)按 409 语义返回
        Ok(Err(e)) => err_with_code(ErrorCode::Conflict, e, StatusCode::CONFLICT),
    }
}

/// POST /api/tasks/{id}/plan-chat:批准环节规划对话(批次 R2b)。
/// 仅 planned 态合法;同步等待规划器修订(LLM 调用,数秒~数十秒),
/// 响应携带修订后计划。校验顺序:空反馈 400(VALIDATION)→ 不存在
/// 404(NOT_FOUND)→ 非 planned 409(CONFLICT);LLM 上游失败 502(UPSTREAM);
/// 修订期间 stop 竞态中断按 409 返回。
/// 成功后前端经重发的 plan + approval_required 事件刷新批准区与对话记录。
pub async fn plan_chat(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody<PlanChatBody>,
) -> Response {
    let message = body.message.trim().to_string();
    if message.is_empty() {
        return err_with_code(
            ErrorCode::Validation,
            "反馈内容不能为空",
            StatusCode::BAD_REQUEST,
        );
    }
    let svc = state.tasks.clone();
    let id_probe = id.clone();
    let found = match state.db_call(move || svc.get(&id_probe)).await {
        Err(e) => return db_err(&e),
        Ok(t) => t,
    };
    let Some(task) = found else {
        return err_with_code(ErrorCode::NotFound, "任务不存在", StatusCode::NOT_FOUND);
    };
    if task.status != TaskStatus::Planned {
        return err_with_code(
            ErrorCode::Conflict,
            format!(
                "仅待批准(planned)状态的任务可进行规划对话(当前:{})",
                task.status.as_str()
            ),
            StatusCode::CONFLICT,
        );
    }
    // 同步等待规划修订:planned 态无其他执行;plan_chat 内部经 register_cancel
    // 登记,stop 可中断;不经 db_call(主体是 async LLM 调用,非阻塞 DB 闭包)
    match state.tasks.plan_chat(&id, &message).await {
        Ok(steps) => Json(json!({ "ok": true, "plan": steps })).into_response(),
        // 状态类失败(stop 竞态中断 / 复核门禁)按 409;LLM 上游/解析失败按 502
        Err(e) if e.contains("任务已停止") || e.contains("仅待批准") => {
            err_with_code(ErrorCode::Conflict, e, StatusCode::CONFLICT)
        }
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

pub async fn stop(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.tasks.clone();
    match state.db_call(move || svc.stop(&id)).await {
        Err(e) => db_err(&e),
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => not_found("任务不存在"),
    }
}

pub async fn delete(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let svc = state.tasks.clone();
    match state.db_call(move || svc.delete(&id)).await {
        Err(e) => db_err(&e),
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found("任务不存在"),
    }
}
