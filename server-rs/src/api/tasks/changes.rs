// 任务文件变更台账、diff、单文件/整单回滚与 patch 导出端点（自 api/tasks.rs 拆分，纯代码移动）。
use super::run_blocking_resp;
use crate::api::app_state::AppState;
use crate::api::{conflict, db_err, internal, not_found, validation};
use crate::models::types::TaskStatus;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

// ==================== 文件变更台账(2026-09-30 批次 4,PRODCAP-4「交付可审计」)====================

/// `?path=` 查询体(工作区内**相对路径**;绝对路径与越界由 `safe_workspace_path` 拒绝)。
#[derive(Deserialize)]
pub struct ChangePathQuery {
    pub path: String,
}

/// GET /api/tasks/{id}/changes:任务文件变更清单(按发生顺序)。
///
/// **空清单返回空数组**,端点不猜语义 —— 「本轮没改文件」与「没记账」由前端显式区分展示。
/// **扫描缺项(`undected`)是顶层字段,不是清单里的行**(2026-09-30 批次 4b):
/// bash 侧树扫描没扫完时记一条 `task_scan_marks`,这里聚合成本字段下发——
/// 缺项不是「一个文件改动」,混进 `changes` 会同时污染清单长度语义与回滚定位。
/// 本批不发 `file_changed` 事件(实时推送留待 PRODCAP-1 的 `task_events` 回放落地,
/// 理由见 `计划.md` PRODCAP-4 条目):前端在打开详情与任务进终态时各拉一次。
pub async fn file_changes(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let db = state.db.clone();
    let list_id = id.clone();
    match state
        .db_call(move || crate::services::task_change_service::list(&db, &list_id))
        .await
    {
        Err(e) => db_err(&e),
        Ok(changes) => {
            let mark_db = state.db.clone();
            let undected_reason = state
                .db_call(move || {
                    crate::services::task_change_service::latest_scan_mark(&mark_db, &id)
                })
                .await
                .ok()
                .flatten();
            Json(json!({
                "changes": changes,
                "undected": undected_reason.is_some(),
                "undected_reason": undected_reason,
            }))
            .into_response()
        }
    }
}

/// 把 `?path=` 解析成工作区内绝对路径(与工具侧同一个闸门,不搞第二份路径策略)。
/// 返回 `(绝对路径, 任务是否进行中)`;闸门拒绝时返回端点可直接下发的 400 响应。
fn resolve_change_path(
    state: &Arc<AppState>,
    id: &str,
    raw: &str,
) -> Result<(std::path::PathBuf, bool), Box<Response>> {
    let Some(task) = state.tasks.get(id) else {
        return Err(Box::new(not_found("任务不存在")));
    };
    let Some(workspace) = task.workspace.as_ref() else {
        return Err(Box::new(validation(
            "本任务未绑定工作区,没有可比对的文件变更基线",
        )));
    };
    let running = matches!(task.status, TaskStatus::Running | TaskStatus::Planning);
    let data_dir = state.config.data_dir.clone();
    match crate::tools::workspace_guard::safe_workspace_path(
        std::path::Path::new(workspace),
        raw,
        Some(&data_dir),
    ) {
        Ok(p) => Ok((p, running)),
        Err(e) => Err(Box::new(validation(e))),
    }
}

/// GET /api/tasks/{id}/changes/diff?path=:单文件 unified diff(改动前基线 vs 当前正文)。
///
/// 三种「拿不到基线」的形态**都返回可读说明,不返回空 diff**(空 diff 会被前端和
/// 用户一起读成「没改动」,而那恰恰是本端点要区分掉的情形):
/// - 该文件不在台账里 → `available:false` + 原因;
/// - 新建 → `available:true` + note,正文全部按新增行给出(改动前本就没有该文件);
/// - 基线超留存上限(256KB)或当时读取失败 → `available:false` + 「基线不可用」。
pub async fn file_change_diff(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<ChangePathQuery>,
) -> Response {
    let path = q.path;
    run_blocking_resp(&state, move |st| {
        let (abs, _) = match resolve_change_path(&st, &id, &path) {
            Ok(v) => v,
            Err(r) => return *r,
        };
        use crate::services::task_change_service as tcs;
        let baseline = tcs::baseline_state(&st.db, &id, &path);
        let after = std::fs::read(&abs)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        match baseline {
            tcs::BaselineState::Unavailable(reason) => {
                Json(json!({ "available": false, "reason": reason, "path": path })).into_response()
            }
            tcs::BaselineState::NewFile => Json(json!({
                "available": true,
                "path": path,
                "note": "改动前不存在该文件(本次为新建),以下按全量新增行给出",
                "diff": tcs::unified_diff("", &after, &path),
            }))
            .into_response(),
            tcs::BaselineState::Ready(bytes) => {
                let before = String::from_utf8_lossy(&bytes).into_owned();
                Json(json!({
                    "available": true,
                    "path": path,
                    "diff": tcs::unified_diff(&before, &after, &path),
                }))
                .into_response()
            }
        }
    })
    .await
}

/// POST /api/tasks/{id}/changes/rollback?path=:把单个文件恢复到它**本任务内最近一次改动前**
/// 的状态(台账 Q4 取 (a))。
///
/// 三条纪律:
/// 1. **基线不可用就不动手**(`available:false` + 原因),绝不「恢复成空文件」装作案发现场;
/// 2. 若该条记录是 `create`,回滚 = 删除该文件(而不是写空文件);
/// 3. **回滚本身再记一条 `op=rollback`** —— 它同样是一次改动,必须在清单里看得见、不隐身。
///
/// 任务进行中拒绝:模型还在写同一个文件时回滚会互相覆盖,那种竞态不靠「尽力而为」兜。
pub async fn file_change_rollback(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<ChangePathQuery>,
) -> Response {
    let path = q.path;
    run_blocking_resp(&state, move |st| {
        let (abs, task_running) = match resolve_change_path(&st, &id, &path) {
            Ok(v) => v,
            Err(r) => return *r,
        };
        if task_running {
            return conflict("任务进行中,请先停止再回滚(避免与模型写入互相覆盖)");
        }
        use crate::services::task_change_service as tcs;
        match tcs::rollback(&st.db, &id, &path, &abs) {
            tcs::RollbackOutcome::Restored(bytes) => Json(json!({
                "ok": true,
                "path": path,
                "restored_bytes": bytes,
                "note": "已恢复到改动前状态,并另记一条 rollback 变更",
            }))
            .into_response(),
            tcs::RollbackOutcome::Removed => Json(json!({
                "ok": true,
                "path": path,
                "removed": true,
                "note": "该文件由本任务新建,回滚即删除",
            }))
            .into_response(),
            tcs::RollbackOutcome::Unavailable(reason) => {
                Json(json!({ "ok": false, "available": false, "path": path, "reason": reason }))
                    .into_response()
            }
            tcs::RollbackOutcome::Failed(e) => internal(e),
        }
    })
    .await
}

/// POST /api/tasks/{id}/changes/rollback-all:整任务回滚(CODE-2;计划 Q2=(a))。
///
/// 对**本任务台账里的每个路径**逐项执行与单文件端点完全相同的语义:
/// 取该路径最新一行;create → 删除;无基线 → 跳过(不动手)。三条纪律:
/// 1. **逐项报告、不整体否决**:某一项无基线/落盘失败不拦住其余项(`results` 逐项列出);
/// 2. running/planning → 409 **整单拒绝**(与单文件同口径:避免与模型写入互相覆盖);
/// 3. 每项成功都再记 `op=rollback`(复用单文件同一核心函数,不写第二份)。
///
/// 可逆性:对同一任务再调一次 = 逐项切回「改动后」状态(取最新一行的自然结果,非新语义)。
#[allow(clippy::result_large_err)]
pub async fn file_change_rollback_all(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let st = state.clone();
    match state
        .db_call(move || {
            let Some(task) = st.tasks.get(&id) else {
                return Err(not_found("任务不存在"));
            };
            let Some(workspace) = task.workspace.clone() else {
                return Err(validation("本任务未绑定工作区,没有可比对的文件变更基线"));
            };
            if matches!(task.status, TaskStatus::Running | TaskStatus::Planning) {
                return Err(conflict(
                    "任务进行中,请先停止再回滚(避免与模型写入互相覆盖)",
                ));
            }
            let data_dir = st.config.data_dir.clone();
            let root = std::path::Path::new(&workspace);
            Ok(crate::services::task_change_service::rollback_all(
                &st.db,
                &id,
                |rel| {
                    crate::tools::workspace_guard::safe_workspace_path(root, rel, Some(&data_dir))
                },
            ))
        })
        .await
    {
        Err(e) => db_err(&e),
        Ok(Err(resp)) => resp,
        Ok(Ok(items)) => {
            use crate::services::task_change_service::BulkRollbackResult as R;
            let (mut restored, mut removed, mut skipped, mut failed) =
                (0usize, 0usize, 0usize, 0usize);
            let results: Vec<serde_json::Value> = items
                .iter()
                .map(|it| match &it.result {
                    R::Restored(bytes) => {
                        restored += 1;
                        json!({ "path": it.rel_path, "result": "restored", "restored_bytes": bytes })
                    }
                    R::Removed => {
                        removed += 1;
                        json!({ "path": it.rel_path, "result": "removed", "note": "该文件由本任务新建,回滚即删除" })
                    }
                    R::Skipped(reason) => {
                        skipped += 1;
                        json!({ "path": it.rel_path, "result": "skipped", "reason": reason })
                    }
                    // 落盘失败原文可能含本机路径 → 只进日志,响应给固定文案(与单文件同口径)
                    R::Failed(e) => {
                        failed += 1;
                        tracing::warn!(path = %it.rel_path, error = %e, "整任务回滚:单项落盘失败");
                        json!({ "path": it.rel_path, "result": "failed", "reason": "落盘失败,详情见日志" })
                    }
                })
                .collect();
            Json(json!({
                "ok": failed == 0,
                "restored": restored,
                "removed": removed,
                "skipped": skipped,
                "failed": failed,
                "results": results,
            }))
            .into_response()
        }
    }
}

/// 组装整任务 patch 正文(纯函数,可单测;由 patch 端点调用)。
///
/// 由**可 diff 行**逐文件拼装:修改 = `diff --git` + 头 + 单 hunk(`git_hunk`,严格计数);
/// 新建 = `new file mode` + `--- /dev/null` + 全量新增行。拿不到基线的(超留存上限/
/// 读取失败/已删除)与「改动过大 / 无逐行变化 / 路径含空格或引号」不进正文,
/// 统一进头部**注释区**列明——半截 patch 在 git 眼里是坏补丁,而静默丢掉的文件
/// 在执行者眼里又会被读成「没改过」,两头都不能接受。
fn build_task_patch(
    db: &Arc<crate::models::db::Db>,
    task_id: &str,
    workspace_root: &std::path::Path,
    data_dir: &std::path::Path,
) -> String {
    use crate::services::task_change_service as tcs;
    use std::fmt::Write as _;
    let mut included = String::new();
    let mut notes: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for row in tcs::list(db, task_id) {
        if !seen.insert(row.path.clone()) {
            continue;
        }
        let rel = row.path.clone();
        // 路径含空格/引号时 git 补丁需要 C 风格引用,本批不处理 → 明说未包含,
        // 不产出一个会被 `git apply` 拒绝的坏条目
        if rel.contains(' ') || rel.contains('"') {
            notes.push(format!("{rel}(路径含空格或引号,patch 暂不包含)"));
            continue;
        }
        let abs = match crate::tools::workspace_guard::safe_workspace_path(
            workspace_root,
            &rel,
            Some(data_dir),
        ) {
            Ok(p) => p,
            Err(e) => {
                notes.push(format!("{rel}(路径被工作区闸门拒绝:{e})"));
                continue;
            }
        };
        match tcs::baseline_state(db, task_id, &rel) {
            tcs::BaselineState::Unavailable(reason) => notes.push(format!("{rel}({reason})")),
            tcs::BaselineState::NewFile => {
                let after = std::fs::read(&abs)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                let lines: Vec<&str> = after.lines().collect();
                let _ = writeln!(included, "diff --git a/{rel} b/{rel}");
                let _ = writeln!(included, "new file mode 100644");
                let _ = writeln!(included, "--- /dev/null");
                let _ = writeln!(included, "+++ b/{rel}");
                let _ = writeln!(included, "@@ -0,0 +1,{} @@", lines.len());
                for l in lines {
                    let _ = writeln!(included, "+{l}");
                }
            }
            tcs::BaselineState::Ready(bytes) => {
                let before = String::from_utf8_lossy(&bytes).into_owned();
                let after = std::fs::read(&abs)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                match tcs::git_hunk(&before, &after) {
                    Ok(hunk) => {
                        let _ = writeln!(included, "diff --git a/{rel} b/{rel}");
                        let _ = writeln!(included, "--- a/{rel}");
                        let _ = writeln!(included, "+++ b/{rel}");
                        included.push_str(&hunk);
                    }
                    Err(reason) => notes.push(format!("{rel}({reason})")),
                }
            }
        }
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# Kedai 任务变更 patch(自动生成;可用 `git apply` 应用)"
    );
    if !notes.is_empty() {
        let _ = writeln!(out, "# 未包含 {} 个文件:", notes.len());
        for n in &notes {
            let _ = writeln!(out, "#   - {n}");
        }
    }
    out.push_str(&included);
    out
}

/// GET /api/tasks/{id}/changes/patch:整任务 unified patch(CODE-2)。
///
/// 文本响应(`text/plain`),由可 diff 行拼成 **git 可 apply** 的补丁(组装规则见
/// `build_task_patch`)。前端取回走文本通道(不套 JSON 形状闸门),经保存对话框导出。
/// 诚实边界:按行文本生成(行尾统一 LF),不含 `\ No newline at end of file` 处理;
/// 空台账 → 只有头部注释的文本(不是 404、也不是空响应——那两者会被读成别的意思)。
pub async fn file_changes_patch(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    run_blocking_resp(&state, move |st| {
        let Some(task) = st.tasks.get(&id) else {
            return not_found("任务不存在");
        };
        let Some(workspace) = task.workspace.clone() else {
            return validation("本任务未绑定工作区,没有可比对的文件变更基线");
        };
        let body = build_task_patch(
            &st.db,
            &id,
            std::path::Path::new(&workspace),
            &st.config.data_dir,
        );
        (
            StatusCode::OK,
            [(
                axum::http::header::CONTENT_TYPE,
                "text/plain; charset=utf-8",
            )],
            body,
        )
            .into_response()
    })
    .await
}

