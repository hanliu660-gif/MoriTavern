// 文件交付终态门槛(TMR-3,2026-10-19)与交付摘要(TMR-6,2026-10-20)。
//
// 背景:取消任务模式轮次上限后,模型仍可能「读了 32/80 轮、代码全在正文、工作区一个
// 文件没写」,而执行器照常返回 Done——轮次墙不是产物保证。TMR-3 落地的弱保证是:
// 绑定工作区、且本轮启用文件写工具的任务,终态至少要有一次非回滚文件变更。
//
// TMR-6 在弱保证之上补两件事:
//   1. **必需文件**:team 规划器为每个子目标声明 `files`(TMR-4 写入 TaskStep),
//      终态检查这些文件是否真实存在;缺失即 Partial 并把缺失清单写进 tasks.error。
//   2. **交付摘要**:任务详情返回「必需/变更/缺失」,前端成果卡据此展示。摘要是
//      读时合成(不新增表/列),变更路径来自既有 task_file_changes 台账。
//
// 判据来源是 `task_file_changes` 台账(执行前记基线、执行后取差值),因此 fs_* 与
// bash 的落盘都算;未记账的写入(MCP/自定义工具)不在保证范围内(遗留 TMR-L2/L3)。
// 纯函数独立成模块,便于把门槛组合与摘要形状逐条钉住。
use crate::models::ownership::normalize_workspace_rel;
use crate::models::types::{TaskStatus, TaskStep, TaskStepStatus};
use crate::services::task_core::TaskTerminal;
use crate::services::task_engine::{esm_boundary, wiring};
use serde::Serialize;
use std::path::Path;
#[path = "delivery_facts.rs"]
mod delivery_facts;
use self::delivery_facts::{basic_content_issues, collect_file_facts, missing_from_facts};

/// 未检测到文件变更时写入 `tasks.error` 的用户可见说明(TMR-3 口径)。
pub(crate) const FILE_DELIVERY_MISSING_NOTE: &str = "未检测到文件变更:该任务绑定了工作区并启用了文件工具,但本次执行没有产生任何文件产物(可能只把结果留在正文);请检查工作区或追加指令重试。";

/// 必需文件缺失说明的前缀(TMR-6)。
pub(crate) const FILE_DELIVERY_MISSING_FILES_PREFIX: &str = "缺少必需文件:";

/// 交付内容校验失据的前缀(SKY-6 第 3 项,2026-10-24)。
pub(crate) const FILE_DELIVERY_CONTENT_PREFIX: &str = "交付内容校验未通过:";

/// 交付摘要里「变更路径」的返回上限;总数仍由 `changed_count` 给出。
/// 详情端点在运行中会被 SSE 频繁触发,不能把整张台账塞进响应。
pub(crate) const DELIVERY_CHANGED_LIMIT: usize = 200;

/// 单个必需文件的展示形态。
#[derive(Debug, Clone, Serialize)]
pub struct TaskDeliveryFile {
    /// 工作区相对路径(已归一化)
    pub path: String,
    /// 规划器里的步骤名(含「【主Agent-N】」前缀)
    pub owner: String,
    /// 磁盘上当前是否存在(is_file);工作区不可访问时为 false
    pub exists: bool,
}

/// 任务详情顶层 `delivery`(TMR-6)。
#[derive(Debug, Clone, Serialize)]
pub struct TaskDeliverySummary {
    pub verification: super::verification::VerificationRecord,
    /// 是否声明了必需文件(false = 只按「本次有没有文件变更」弱校验)
    pub checked: bool,
    /// 工作区当前是否可访问(false 时缺失判定不可信,前端必须显式提示)
    pub workspace_available: bool,
    /// 声明的必需文件(按 plan 顺序去重)
    pub required: Vec<TaskDeliveryFile>,
    /// 声明了但磁盘上不存在(或不是文件)的路径
    pub missing: Vec<String>,
    /// 台账里出现过的非回滚变更路径(去重、最近发生优先、上限 [DELIVERY_CHANGED_LIMIT])
    pub changed: Vec<String>,
    /// 去重后的变更文件总数(不受 changed 截断影响)
    pub changed_count: usize,
    /// 声明文件的内容体检不通过项(SKY-6 第 3 项:空文件/仅空白/未替换 `@@` 槽位;
    /// SKY-1 确定性部分:导入名未导出/本地模块或资源不存在/单文件交付仍外链)。
    /// 与终态门槛同源,前端「交付校验」卡直接展示。
    pub content_issues: Vec<String>,
    /// 最近运行期问题；空数组不表示通过，独立验收状态与版本见 verification。
    /// tasks.runtime_issues 持久化，详情刷新不重跑浏览器。
    pub runtime_issues: Vec<String>,
    /// 被空转守卫截断的子目标名；空数组表示无截断。
    pub truncated: Vec<String>,
    /// 未声明的临时/草稿文件；只提示，避免误降合法下划线文件。
    pub hygiene_issues: Vec<String>,
}

/// 从 plan 提取必需文件:(规范化相对路径, 步骤名) 去重,首声明胜出。
///
/// 非法路径(存量 plan 被手工改出 `..`/绝对路径)跳过并 warn——摘要与门槛都不该
/// 把越界路径交给文件系统。
pub(crate) fn required_from_plan(plan: &[TaskStep]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for step in plan {
        for raw in &step.files {
            let Some(path) = normalize_workspace_rel(raw) else {
                tracing::warn!(path = raw.as_str(), "交付摘要:非法声明路径已跳过");
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            let owner = if step.name.trim().is_empty() {
                "未命名步骤".to_string()
            } else {
                step.name.trim().to_string()
            };
            out.push((path, owner));
        }
    }
    out
}

/// 从 plan 提取交付必需文件：单文件目标只认**最后一个**声明的 HTML 入口。
///
/// SKY-8（2026-10-24）：单文件交付里 `src/shell.html` 之类的模板/分片是**中间产物**，
/// 不是交付必需项；若把它们一并纳入必需清单，模板里合法的 `@@` 槽位会把整个任务
/// 误判 partial。非单文件目标仍返回全部声明文件（TMR-6 原口径）。
pub(crate) fn required_from_plan_for_goal(plan: &[TaskStep], goal: &str) -> Vec<(String, String)> {
    let all = required_from_plan(plan);
    if !wiring::single_file_requested(goal) {
        return all;
    }
    let last_html = all
        .iter()
        .rfind(|(path, _)| {
            let lower = path.to_ascii_lowercase();
            lower.ends_with(".html") || lower.ends_with(".htm")
        })
        .cloned();
    match last_html {
        Some(item) => vec![item],
        None => all,
    }
}

/// 必需文件中缺失的路径。
/// 工作区不可访问时不产生缺失结论,由摘要的 `workspace_available=false` 告知前端。
pub(crate) fn missing_files(workspace: &Path, required: &[(String, String)]) -> Vec<String> {
    let facts = collect_file_facts(workspace, required);
    missing_from_facts(workspace.is_dir(), required, &facts)
}

/// 单步终态的磁盘事实检查(SKY-8,2026-10-24)。
///
/// 用途:预算收尾(步骤墙钟/token/团队份额)或空转守卫截断时,步骤终态不能只看
/// 「循环以什么方式结束」,还要看该步 `TaskStep.files` 是否真的落盘。判定口径:
/// - `None` = 工作区不可访问,无法判定(调用方保持旧语义,不制造假 partial);
/// - `Some([])` = 全部声明文件存在且内容体检通过;
/// - `Some(issues)` = 非法路径 / 文件缺失 / 不是文件 / 0B / 仅空白 / 未替换 `@@`。
///
/// **只查本步声明文件,不做递归导入接线检查**:接线检查要等任务终态、上游文件全部
/// 落盘后才有意义;在步骤收尾时扫描会把「本步先落盘、下游文件后落盘」误判成失败。
/// 递归接线仍由 [`content_issues`] 在终态门槛统一负责。
pub(crate) fn step_files_unmet(workspace: &Path, files: &[String]) -> Option<Vec<String>> {
    if !workspace.is_dir() {
        return None;
    }
    let mut issues: Vec<String> = Vec::new();
    for raw in files {
        let Some(path) = normalize_workspace_rel(raw) else {
            issues.push(format!("{raw}:非法声明路径"));
            continue;
        };
        let abs = workspace.join(&path);
        let Ok(meta) = std::fs::metadata(&abs) else {
            issues.push(format!("{path}:文件缺失"));
            continue;
        };
        if !meta.is_file() {
            issues.push(format!("{path}:不是文件"));
            continue;
        }
        if meta.len() == 0 {
            issues.push(format!("{path}:文件为空(0B)"));
            continue;
        }
        let Some(text) = read_inspectable_text(&abs) else {
            continue;
        };
        let lines = text.lines().filter(|line| line.contains("@@")).count();
        if lines > 0 {
            issues.push(format!("{path}:含 {lines} 行 @@ 未替换槽位"));
        } else if text.trim().is_empty() {
            issues.push(format!("{path}:文件仅含空白"));
        }
    }
    Some(issues)
}

/// 文本类交付文件的扩展名白名单(内容扫描只对文本;空文件判定对所有声明文件生效)。
const TEXT_EXTENSIONS: &[&str] = &[
    "html", "htm", "js", "mjs", "cjs", "css", "json", "svg", "md", "txt", "xml",
];

/// 文本类交付文件里含 `@@` 的行数:未替换模板槽位(如 `/*@@MAIN@@*/`)的直接证据。
///
/// SKY-4/SKY-5 先用于审计清单(可见性);SKY-6 第 3 项起交付门槛也消费同一函数
/// ——「占位符没清零」是半成品的确定性证据。仅扫常见文本扩展名且 ≤512KB;
/// 读失败/非文本返回 None。
pub(crate) fn placeholder_line_count(path: &Path) -> Option<usize> {
    Some(
        read_inspectable_text(path)?
            .lines()
            .filter(|line| line.contains("@@"))
            .count(),
    )
}

/// 读取可做内容体检的文本文件:只认常见文本扩展名且 ≤512KB。
/// 读失败/非文本/超限返回 None(与 `placeholder_line_count` 的跳过语义一致)。
/// 单步检查用它一次读入,避免「先数 `@@` 再判空白」读两遍。
fn read_inspectable_text(path: &Path) -> Option<String> {
    const MAX_BYTES: u64 = 512 * 1024;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !TEXT_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// 根目录未声明的临时/草稿文件(SKY-1 交付卫生,2026-10-25)。
///
/// 空岛复跑的工作区根目录留下 `_verify_*.js` / `_dump.js` / `_ui.txt` 等 9 个
/// 临时脚本,审计视为交付缺陷但交付门槛看不见。这里只做**提示**:命中 `_` 前缀或
/// `.orig/.bak/.tmp/.log/.rej` 后缀、且未被 `TaskStep.files` 声明的根目录文件;
/// 不下沉终态(合法交付物可能恰好以下划线开头,误判代价高于收益)。
pub(crate) fn hygiene_issues(workspace: &Path, required: &[(String, String)]) -> Vec<String> {
    if !workspace.is_dir() {
        return Vec::new();
    }
    let declared: std::collections::HashSet<&str> =
        required.iter().map(|(path, _)| path.as_str()).collect();
    let Ok(entries) = std::fs::read_dir(workspace) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if declared.contains(name) || !looks_like_scratch(name) {
            continue;
        }
        match entry.metadata() {
            Ok(meta) if meta.is_file() => {
                out.push(format!("{name}:未声明的临时/草稿文件(交付前应清理)"));
            }
            _ => {}
        }
    }
    out.sort();
    out.truncate(10);
    out
}

fn looks_like_scratch(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('_')
        || [".orig", ".bak", ".tmp", ".log", ".rej"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
}

/// 选择单文件交付的**最终入口**(SKY-1 运行期闸门,2026-10-25)。
///
/// 优先用规划器声明的 HTML(team 规划链路);solo/未声明文件的任务没有 `files`,
/// 回退到工作区根目录:`index.html`/`index.htm` 优先,否则取**最大的根级 HTML**
/// (单文件交付的最终入口通常内联了全部分片,体积最大)。只看根目录,避免把
/// `src/shell.html` 这类中间模板当成最终交付。
pub(crate) fn pick_single_file_entry(
    workspace: &Path,
    required: &[(String, String)],
) -> Option<String> {
    if let Some((path, _)) = required.iter().rev().find(|(path, _)| is_html_name(path)) {
        return Some(path.clone());
    }
    if !workspace.is_dir() {
        return None;
    }
    for name in ["index.html", "index.htm"] {
        if workspace.join(name).is_file() {
            return Some(name.to_string());
        }
    }
    let mut best: Option<(u64, String)> = None;
    let entries = std::fs::read_dir(workspace).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_html_name(name) {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().is_none_or(|(best_len, _)| len > *best_len) {
            best = Some((len, name.to_string()));
        }
    }
    best.map(|(_, name)| name)
}

fn is_html_name(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

/// 声明文件的内容体检(SKY-6 第 3 项 + SKY-1 确定性部分):空文件 / 仅空白 /
/// 未替换 `@@` 槽位 / 静态接线问题(导入名未导出、本地模块或资源不存在、
/// 单文件交付仍外链本地文件)。
///
/// 只检查 `TaskStep.files` 声明的交付物及其相对导入(团队规划器声明),不做全工作区
/// 扫描——未声明文件的任务(研究/问答/模板类)不得因正文或模板里的 `@@` 被误伤
/// (判据边界见 `docs/计划.md` SKY-6 与 `docs/遗留.md` §三十一)。
///
/// 工作区不可访问时不产生结论(与缺失判定同口径);不存在的文件交给缺失清单,
/// 不在本函数重复报错。返回项形如 `index.html:含 3 行 @@ 未替换槽位`。
///
/// `goal` 用于判定「单文件交付」要求(见 `wiring::single_file_requested`);任务目标
/// 就是 title(创建接口无 goal 字段),详情摘要与终态门槛传同一份文本。
pub(crate) fn content_issues(
    workspace: &Path,
    required: &[(String, String)],
    goal: &str,
) -> Vec<String> {
    let facts = collect_file_facts(workspace, required);
    let mut out = basic_content_issues(required, &facts);
    // 单文件目标未声明文件时回退到根目录入口,让静态接线仍然有效。
    let declared: Vec<String> = if required.is_empty() && wiring::single_file_requested(goal) {
        pick_single_file_entry(workspace, required)
            .into_iter()
            .collect()
    } else {
        required.iter().map(|(p, _)| p.clone()).collect()
    };
    out.extend(esm_boundary::delivery_issues(workspace, &declared, goal));
    out
}

/// 从 plan 提取未完成(partial)的步骤名。
/// 空 = 没有未完成步骤。名字沿用 plan 里的「【主Agent-N】…」前缀,前端可直接定位。
/// SKY-8 起 partial 可能来自空转守卫截断,也可能来自预算收尾且声明文件缺失。
pub(crate) fn truncated_from_plan(plan: &[TaskStep]) -> Vec<String> {
    plan.iter()
        .filter(|s| s.status == TaskStepStatus::Partial)
        .map(|s| {
            let name = s.name.trim();
            if name.is_empty() {
                "未命名步骤".to_string()
            } else {
                name.to_string()
            }
        })
        .collect()
}

/// 读时合成交付摘要(详情接口调用;纯函数,不碰 DB)。
pub(crate) fn summarize(
    plan: &[TaskStep],
    workspace: &Path,
    changed: Vec<String>,
    changed_count: usize,
    goal: &str,
) -> TaskDeliverySummary {
    let required = required_from_plan_for_goal(plan, goal);
    let workspace_available = workspace.is_dir();
    let facts = collect_file_facts(workspace, &required);
    let missing = missing_from_facts(workspace_available, &required, &facts);
    let mut content_issues = basic_content_issues(&required, &facts);
    let declared: Vec<String> = if required.is_empty() && wiring::single_file_requested(goal) {
        pick_single_file_entry(workspace, &required)
            .into_iter()
            .collect()
    } else {
        required.iter().map(|(p, _)| p.clone()).collect()
    };
    content_issues.extend(esm_boundary::delivery_issues(workspace, &declared, goal));
    let truncated = truncated_from_plan(plan);
    let hygiene_issues = hygiene_issues(workspace, &required);
    let files = required
        .iter()
        .map(|(path, owner)| TaskDeliveryFile {
            path: path.clone(),
            owner: owner.clone(),
            exists: facts.get(path).is_some_and(|fact| fact.is_file),
        })
        .collect();
    TaskDeliverySummary {
        verification: super::verification::VerificationRecord::not_run(goal),
        checked: !required.is_empty(),
        workspace_available,
        required: files,
        missing,
        changed,
        changed_count,
        content_issues,
        // 运行期问题来自 tasks.runtime_issues,由详情接口在 summarize 之后填充
        // (本函数不碰 DB,也不重跑浏览器)。
        runtime_issues: Vec::new(),
        truncated,
        hygiene_issues,
    }
}

/// 文件交付门槛的输入(单一结构体,避免参数继续膨胀)。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DeliveryGateInput<'a> {
    /// 规划器声明的必需文件(规范化路径 + 步骤名)
    pub required: &'a [(String, String)],
    /// 声明了但磁盘上不存在的路径
    pub missing: &'a [String],
    /// 声明文件的内容体检不通过项(空文件/仅空白/`@@` 槽位)
    pub content_issues: &'a [String],
    /// 被守卫截断(partial)的子目标名
    pub truncated: &'a [String],
    /// 本次执行是否产生了非回滚文件变更
    pub changed: bool,
}

impl DeliveryGateInput<'_> {
    /// 文件产物侧是否有未满足项(缺失 / 内容体检 / 零变更)。
    fn file_unmet(&self) -> bool {
        (!self.required.is_empty() && !self.missing.is_empty())
            || !self.content_issues.is_empty()
            || !self.changed
    }

    /// 门槛原因的完整清单(缺什么/内容问题/截断),按固定顺序拼接。
    fn notes(&self) -> Vec<String> {
        let mut notes: Vec<String> = Vec::new();
        if !self.missing.is_empty() {
            notes.push(missing_files_note(self.missing));
        }
        if !self.content_issues.is_empty() {
            notes.push(content_issues_note(self.content_issues));
        }
        if !self.changed {
            notes.push(FILE_DELIVERY_MISSING_NOTE.to_string());
        }
        notes
    }
}

/// 对终态应用文件交付门槛。
///
/// 返回 `(terminal, downgraded)`:
/// - `downgraded = true` 仅表示「本次把 Done/Partial 改写成带原因的 Partial」,
///   调用方据此补一条任务 Status 事件(可解释性);
/// - `enabled = false`(未绑定工作区/策略不给写工具/模式不适用)时原样返回;
/// - `enabled = true` 时任一条件未满足即 Partial:
///   - 声明了必需文件且任一缺失 → 「缺少必需文件:…」;
///   - 声明文件内容体检不过(空文件/仅空白/未替换 `@@` 槽位)→ 「交付内容校验未通过:…」
///     (SKY-6 第 3 项,2026-10-24);
///   - 本次零变更 → 「未检测到文件变更」(TMR-3 弱门槛);
///   - 存在被守卫截断的 partial 步骤 → 先确保终态不是 Done(SKY-6 第 2 项;
///     执行器通常已写原因,此处不重复追加)。
/// - 只有 `TaskTerminal::Complete` 会被改写:Followup(追加指令可以只回答文字)、
///   AwaitApproval(尚未执行)、Failed/Noop(本来就不是 Done)一律不碰。
pub(crate) fn apply_file_delivery_gate(
    terminal: TaskTerminal,
    enabled: bool,
    input: &DeliveryGateInput<'_>,
) -> (TaskTerminal, bool) {
    if !enabled {
        return (terminal, false);
    }
    let file_unmet = input.file_unmet();
    let truncated = !input.truncated.is_empty();
    if !file_unmet && !truncated {
        return (terminal, false);
    }
    match terminal {
        TaskTerminal::Complete {
            result,
            status,
            error,
        } => match status {
            TaskStatus::Done | TaskStatus::Partial => {
                let mut notes = input.notes();
                // 截断原因:执行器/team 通常已写进 error;不重复追加
                //(未来某个模式漏写时,门槛仍要留下可解释原因)。
                if truncated && !error.as_deref().unwrap_or("").contains("守卫截断") {
                    notes.push(truncated_note(input.truncated));
                }
                if notes.is_empty() {
                    // 原因已齐备(通常是执行器已把「守卫截断」写进 error):
                    // Done 仍须降 Partial;已是 Partial 则原样返回,不追加空行。
                    if status == TaskStatus::Done {
                        return (
                            TaskTerminal::Complete {
                                result,
                                status: TaskStatus::Partial,
                                error,
                            },
                            true,
                        );
                    }
                    return (
                        TaskTerminal::Complete {
                            result,
                            status,
                            error,
                        },
                        false,
                    );
                }
                (
                    TaskTerminal::Complete {
                        result,
                        status: TaskStatus::Partial,
                        error: Some(merge_note(error.as_deref(), &notes.join("\n"))),
                    },
                    true,
                )
            }
            // Error/Ended 等非成功终态不因「没产物」再改一次;它们本就有自己的原因。
            _ => (
                TaskTerminal::Complete {
                    result,
                    status,
                    error,
                },
                false,
            ),
        },
        other => (other, false),
    }
}

/// 门槛降级时发给前端的 Status 事件文案(与写进 tasks.error 的说明同源)。
pub(crate) fn delivery_event_detail(input: &DeliveryGateInput<'_>) -> String {
    let mut notes = input.notes();
    if !input.truncated.is_empty() {
        notes.push(truncated_note(input.truncated));
    }
    // 只有截断原因时不冒充「文件产物」问题(截断是执行形态,不是文件校验)。
    let prefix = if input.missing.is_empty() && input.content_issues.is_empty() && input.changed {
        "交付校验未通过"
    } else {
        "文件产物校验未通过"
    };
    format!("{prefix}:{}", notes.join(" "))
}

/// 内容体检不通过项的中文说明(最多点名 10 项,超出写总数)。
fn content_issues_note(issues: &[String]) -> String {
    let head: Vec<&str> = issues.iter().take(10).map(|s| s.as_str()).collect();
    let more = if issues.len() > head.len() {
        format!(" 等 {} 项", issues.len())
    } else {
        String::new()
    };
    format!(
        "{FILE_DELIVERY_CONTENT_PREFIX}{}{more};请补齐内容后重试。",
        head.join(";")
    )
}

/// 未完成子目标的说明(最多点名 10 个,超出写总数)。
///
/// SKY-8 起 `Partial` 不再只来自空转守卫:预算收尾且声明文件缺失也会记 partial,
/// 因此文案用「未完成」而不是「被守卫截断」——字段名 `truncated` 保持不变(线格式兼容)。
fn truncated_note(steps: &[String]) -> String {
    let head: Vec<&str> = steps.iter().take(10).map(|s| s.as_str()).collect();
    let more = if steps.len() > head.len() {
        format!(" 等 {} 个", steps.len())
    } else {
        String::new()
    };
    format!(
        "以下子目标未完成(守卫截断或预算收尾),成果可能不完整:{}{more};可追加指令继续完成。",
        head.join("、")
    )
}

/// 缺失清单的中文说明(最多点名 10 个,超出写总数)。
fn missing_files_note(missing: &[String]) -> String {
    let head: Vec<&str> = missing.iter().take(10).map(|s| s.as_str()).collect();
    let more = if missing.len() > head.len() {
        format!(" 等 {} 个", missing.len())
    } else {
        String::new()
    };
    format!(
        "{FILE_DELIVERY_MISSING_FILES_PREFIX}{}{more};请检查工作区或追加指令重试。",
        head.join("、")
    )
}

/// 保留既有原因,再追加交付说明——不覆盖队首的具体失败/审计原因。
pub(super) fn merge_note(existing: Option<&str>, note: &str) -> String {
    match existing.map(str::trim).filter(|s| !s.is_empty()) {
        Some(e) => format!("{e}\n{note}"),
        None => note.to_string(),
    }
}


#[cfg(test)]
#[path = "delivery_tests.rs"]
mod tests;
