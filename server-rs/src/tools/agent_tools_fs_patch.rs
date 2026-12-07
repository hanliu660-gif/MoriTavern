// fs_patch:工作区文件工具族第六员(Q6,2026-10-01)——结构化补丁,一次调用跨多文件。
//
// 为什么有它:fs_edit 一次只能改一个文件的一段文本,批量重构(多文件同步改/搬删)要 N 次
// 调用、N 段上下文;结构化补丁把这些收进一条文档,模型侧 token 与轮次都省。语法取
// Codex 风格(Add / Update / Delete / Move + 多 hunk),模型对这套形状有既有熟悉度。
//
// 两条关键语义(与调研报告 §3.5「先校验后落盘;部分失败语义」逐条对):
//   ① **先整体校验,再统一落盘**:解析后逐操作在内存里演算——路径闸门/先读后写/唯一匹配/
//      二进制与 UTF-8/大小上限**全部**过才动手;任一问题 → 整条补丁不落盘,一次报全部问题;
//   ② **顺序语义**:操作按出现顺序依次应用,后面的操作看到前面操作的结果(同一文件可被
//      多次 Update;Delete 后再 Add 也合法)。Move = 新路径写入 + 旧路径删除,两笔都进台账。
//
// 与既有纪律的关系:路径一律经 `workspace_guard::safe_workspace_path`(与其余 fs_* 同门);
// Update/Delete/Move 源文件强制**先读后写**;每次落盘前 capture 基线并记 task_file_changes
// (写用 create/modify、删记 delete,source=tool)——故整任务回滚 / diff / patch 导出
// 对补丁改动与单文件工具同等有效(先快照再写/删,可逆)。
//
// 包闸门:本工具是**包专属工具**——仅当 `task_coding_bundle_enabled`(task 合并值)开启时
// 由任务工具策略下发(见 services/task_engine/tool_policy.rs 的 coding_pack_gate)。
//
// 行尾边界(如实登记,勿当缺陷):匹配在「去掉行尾 \r」归一后做;**重写时按文件检测到的
// 风格**统一重排行尾(全部 CRLF 才用 CRLF,其余按 LF;混合行尾会被归一为 LF),
// 原文无尾换行的文件在未触及最后一行时保持无尾换行;新增文件用 LF + 尾换行(内容非空)。
// 上限(超限明确报错,不静默截断):补丁正文 256 KiB、操作数 32、目标文件 8 MiB(与族同)。
use super::agent_tools::ToolDeps;
use super::agent_tools_fs::{note_change, scope_of, MAX_FILE_BYTES, PATCH_TOOL};
use super::workspace_scan::display_rel;
use crate::models::types::{ExecScope, ToolContext, ToolDefinition};
use crate::services::task_change_service;
use crate::tools::registry::ToolRegistry;
use crate::tools::workspace_guard::safe_workspace_path;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 补丁正文上限(字节)
const MAX_PATCH_BYTES: usize = 256 * 1024;
/// 单条补丁最大操作数
const MAX_PATCH_OPS: usize = 32;

// 操作头前缀(解析与锚点扫描的**单一出处**)
const ADD_HEADER: &str = "*** Add File:";
const UPDATE_HEADER: &str = "*** Update File:";
const DELETE_HEADER: &str = "*** Delete File:";
const MOVE_HEADER: &str = "*** Move to:";

#[derive(Debug)]
enum PatchOp {
    Add {
        path: String,
        lines: Vec<String>,
    },
    Update {
        path: String,
        move_to: Option<String>,
        hunks: Vec<Hunk>,
    },
    Delete {
        path: String,
    },
}

#[derive(Debug)]
struct Hunk {
    /// 改动前的旧块(上下文行 ' ' + 删除行 '-',前缀已剥)
    before: Vec<String>,
    /// 改动后的新块(上下文行 ' ' + 新增行 '+',前缀已剥)
    after: Vec<String>,
    /// 该 hunk 起始行号(1 起,错误文案用)
    line_no: usize,
}

/// 落盘动作(计划阶段的产物;校验全过后按序执行)
enum PlannedAction {
    Write {
        path: PathBuf,
        rel: String,
        content: String,
    },
    Delete {
        path: PathBuf,
        rel: String,
    },
}

/// 解析器内部状态
enum Cur {
    Add {
        path: String,
        lines: Vec<String>,
    },
    Update {
        path: String,
        move_to: Option<String>,
        hunks: Vec<Hunk>,
        buf: Vec<(char, String)>,
        /// 当前补丁块的起始行号(错误文案用)
        hunk_start: usize,
        /// Update 头所在行号(收束期错误文案用)
        op_line: usize,
    },
}

/// 收束当前操作并推入 ops
fn flush_cur(cur: &mut Option<Cur>, ops: &mut Vec<PatchOp>) -> Result<(), String> {
    match cur.take() {
        None => Ok(()),
        Some(Cur::Add { path, lines, .. }) => {
            ops.push(PatchOp::Add { path, lines });
            Ok(())
        }
        Some(Cur::Update {
            path,
            move_to,
            mut hunks,
            buf,
            hunk_start,
            op_line,
        }) => {
            if !buf.is_empty() {
                hunks.push(build_hunk(buf, hunk_start));
            }
            if hunks.is_empty() && move_to.is_none() {
                return Err(format!(
                    "第 {op_line} 行:Update File: {path} 既无修改内容也无 *** Move to"
                ));
            }
            ops.push(PatchOp::Update {
                path,
                move_to,
                hunks,
            });
            Ok(())
        }
    }
}

/// 解析补丁文档。
///
/// 语法:
///   `*** Begin Patch` / `*** End Patch`   可选首尾包装(缺失也接受;出现则须在正确位置)
///   `*** Add File: <path>`                其后内容行逐行以 `+` 开头(空行写成单个 `+`)
///   `*** Update File: <path>`             [`*** Move to: <newpath>` 紧随] + 0..n 个 hunk
///   `*** Delete File: <path>`             无内容行
///   `@@ ...`                              hunk 分隔(说明文字忽略)
///   ` `/`-`/`+` 前缀行                     上下文 / 删除 / 新增
///
/// 解析是 fail-fast(带行号);语义校验(唯一匹配、先读后写等)在解析之后**整批**做。
fn parse_patch(text: &str) -> Result<Vec<PatchOp>, String> {
    // 行尾归一(\r 去掉)——模型输出可能带 CRLF
    let raw: Vec<&str> = text
        .lines()
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let n = raw.len();
    let mut i = 0usize;

    while i < n && raw[i].trim().is_empty() {
        i += 1;
    }
    if i < n && raw[i].trim() == "*** Begin Patch" {
        i += 1;
    }

    let mut ops: Vec<PatchOp> = Vec::new();
    let mut cur: Option<Cur> = None;

    while i < n {
        let line = raw[i];
        let t = line.trim_start();
        let line_no = i + 1;

        if t.starts_with("***") {
            // ---- 操作头 ----
            if let Some(path) = header_path(t, ADD_HEADER) {
                flush_cur(&mut cur, &mut ops)?;
                if path.is_empty() {
                    return Err(format!("第 {line_no} 行:{ADD_HEADER} 缺少路径"));
                }
                cur = Some(Cur::Add {
                    path,
                    lines: Vec::new(),
                });
                i += 1;
                continue;
            }
            if let Some(path) = header_path(t, UPDATE_HEADER) {
                flush_cur(&mut cur, &mut ops)?;
                if path.is_empty() {
                    return Err(format!("第 {line_no} 行:{UPDATE_HEADER} 缺少路径"));
                }
                cur = Some(Cur::Update {
                    path,
                    move_to: None,
                    hunks: Vec::new(),
                    buf: Vec::new(),
                    hunk_start: line_no + 1,
                    op_line: line_no,
                });
                i += 1;
                continue;
            }
            if let Some(path) = header_path(t, DELETE_HEADER) {
                flush_cur(&mut cur, &mut ops)?;
                if path.is_empty() {
                    return Err(format!("第 {line_no} 行:{DELETE_HEADER} 缺少路径"));
                }
                ops.push(PatchOp::Delete { path });
                i += 1;
                continue;
            }
            if t.starts_with(MOVE_HEADER) {
                let Some(Cur::Update { move_to, buf, .. }) = cur.as_mut() else {
                    return Err(format!(
                        "第 {line_no} 行:*** Move to 只能紧跟在 Update File 之后"
                    ));
                };
                if move_to.is_some() || !buf.is_empty() {
                    return Err(format!(
                        "第 {line_no} 行:*** Move to 必须紧跟 Update File 行(在修改内容之前)"
                    ));
                }
                let path = header_path(t, MOVE_HEADER).unwrap_or_default();
                if path.is_empty() {
                    return Err(format!("第 {line_no} 行:{MOVE_HEADER} 缺少路径"));
                }
                *move_to = Some(path);
                i += 1;
                continue;
            }
            let keyword = t.trim_start_matches("***").trim();
            if keyword == "Begin Patch" {
                return Err(format!(
                    "第 {line_no} 行:*** Begin Patch 只能出现在补丁开头"
                ));
            }
            if keyword == "End Patch" {
                flush_cur(&mut cur, &mut ops)?;
                i += 1;
                // 之后只允许空行
                while i < n {
                    if !raw[i].trim().is_empty() {
                        return Err(format!("第 {} 行:*** End Patch 之后不应再有内容", i + 1));
                    }
                    i += 1;
                }
                break;
            }
            return Err(format!(
                "第 {line_no} 行:未知的操作行 \"{t}\"(支持 Add/Update/Delete File 与 Move to)"
            ));
        }

        // ---- 内容行:先分派给当前操作,再按顶层语义报错 ----
        match cur.as_mut() {
            Some(Cur::Add { lines, .. }) => {
                if let Some(content) = line.strip_prefix('+') {
                    lines.push(content.to_string());
                } else {
                    return Err(format!(
                        "第 {line_no} 行:Add File 的内容行须以 \"+\" 开头(空行写成单独的 \"+\")"
                    ));
                }
            }
            Some(Cur::Update {
                buf,
                hunks,
                hunk_start,
                ..
            }) => {
                if line.starts_with("@@") {
                    if !buf.is_empty() {
                        hunks.push(build_hunk(std::mem::take(buf), *hunk_start));
                    }
                } else if let Some(first) = line.chars().next() {
                    if first == ' ' || first == '-' || first == '+' {
                        if buf.is_empty() {
                            *hunk_start = line_no;
                        }
                        buf.push((first, line[first.len_utf8()..].to_string()));
                    } else {
                        return Err(format!(
                            "第 {line_no} 行:修改行须以 \" \"(上下文)/\"-\"(删)/\"+\"(增)开头;空行写成单个 \" \""
                        ));
                    }
                } else {
                    return Err(format!(
                        "第 {line_no} 行:修改块内不能有完全空行(空行写成单个 \" \" 作上下文)"
                    ));
                }
            }
            None => {
                if !line.trim().is_empty() {
                    return Err(format!(
                        "第 {line_no} 行:期待 \"*** Add/Update/Delete File …\" 操作行"
                    ));
                }
            }
        }
        i += 1;
    }
    flush_cur(&mut cur, &mut ops)?;
    Ok(ops)
}

/// 从头部行取路径(前缀匹配后取余下并去首尾空白;路径内的空格保留)
fn header_path(line: &str, header: &str) -> Option<String> {
    line.strip_prefix(header)
        .map(|rest| rest.trim().to_string())
}

/// hunk 缓冲 → Hunk(before = ' '/'-' 行,after = ' '/'+' 行)
fn build_hunk(buf: Vec<(char, String)>, line_no: usize) -> Hunk {
    let before: Vec<String> = buf
        .iter()
        .filter(|(p, _)| *p == ' ' || *p == '-')
        .map(|(_, s)| s.clone())
        .collect();
    let after: Vec<String> = buf
        .iter()
        .filter(|(p, _)| *p == ' ' || *p == '+')
        .map(|(_, s)| s.clone())
        .collect();
    Hunk {
        before,
        after,
        line_no,
    }
}

/// 文件行切分(行尾归一):(行文本, 行尾风格, 是否有尾换行)。
/// 全部换行均为 \r\n → CRLF;其余(含混合)→ LF。行文本不含 \r。
fn split_lines(content: &str) -> (Vec<String>, &'static str, bool) {
    if content.is_empty() {
        return (Vec::new(), "\n", false);
    }
    let had_nl = content.ends_with('\n');
    let mut parts: Vec<&str> = content.split('\n').collect();
    if had_nl {
        parts.pop();
    }
    let mut lines = Vec::with_capacity(parts.len());
    let mut all_crlf = !parts.is_empty();
    for p in parts {
        match p.strip_suffix('\r') {
            Some(s) => lines.push(s.to_string()),
            None => {
                all_crlf = false;
                lines.push(p.to_string());
            }
        }
    }
    let eol = if all_crlf { "\r\n" } else { "\n" };
    (lines, eol, had_nl)
}

fn join_lines(lines: &[String], eol: &str, had_nl: bool) -> String {
    let mut out = lines.join(eol);
    if had_nl && !lines.is_empty() {
        out.push_str(eol);
    }
    out
}

/// 在 lines 中唯一查找 before 块;0 处 / 多处均给出可行动的原因。
fn find_unique(lines: &[String], before: &[String]) -> Result<usize, String> {
    if before.is_empty() {
        return Err("该修改块没有定位上下文(全是 + 行),无法确定插入位置;请带上一两行上下文".into());
    }
    if before.len() > lines.len() {
        return Err("文件内容不足以容纳该上下文块(检查上下文是否抄自当前版本)".into());
    }
    let mut hit: Option<usize> = None;
    let mut count = 0usize;
    for start in 0..=(lines.len() - before.len()) {
        if lines[start..start + before.len()] == before[..] {
            count += 1;
            hit = Some(start);
        }
    }
    match count {
        0 => Err("未找到与上下文匹配的旧内容(确认已 fs_read 最新版、空白与行序一致)".into()),
        1 => Ok(hit.unwrap_or(0)),
        k => Err(format!("上下文匹配到 {k} 处、不唯一;请带足上下文使其唯一")),
    }
}

/// 取某个路径的「当前」文本(虚拟态优先:同一条补丁内后续操作看到前面操作的结果)。
/// 盘上文件读取时做与 fs_read 同款的护栏:必须存在、是文件、≤ 8 MiB、非二进制、UTF-8。
fn current_text(
    path: &Path,
    raw: &str,
    vstate: &HashMap<PathBuf, Option<String>>,
) -> Result<Option<String>, String> {
    if let Some(v) = vstate.get(path) {
        return Ok(v.clone());
    }
    if !path.exists() {
        return Ok(None);
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("读取失败({raw}):{e}"))?;
    if !meta.is_file() {
        return Err(format!("{raw} 不是文件"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "文件过大({} 字节,上限 {MAX_FILE_BYTES});请改用 fs_edit 分段处理",
            meta.len()
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("读取失败({raw}):{e}"))?;
    if bytes.contains(&0) {
        return Err(format!("{raw} 含 NUL 字节,判定为二进制文件,本工具不改"));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("{raw} 不是 UTF-8 文本,本工具不改;请用 bash 处理"))?;
    Ok(Some(text))
}

/// 校验并演算整条补丁(不落盘)。返回 (动作序列, 摘要行) 或全部问题清单。
fn plan_patch(
    deps: &ToolDeps,
    ctx: &ToolContext,
    ops: &[PatchOp],
) -> Result<(Vec<PlannedAction>, Vec<String>), Vec<String>> {
    let scope = match scope_of(ctx) {
        Ok(s) => s,
        Err(e) => return Err(vec![e]),
    };
    // 虚拟文件态:None = 在该操作发生时不存在(已删 / 尚未建)
    let mut vstate: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut actions: Vec<PlannedAction> = Vec::new();
    let mut summaries: Vec<String> = Vec::new();
    let mut problems: Vec<String> = Vec::new();

    for op in ops {
        match op {
            PatchOp::Add { path: raw, lines } => {
                let path = match safe_workspace_path(scope.workspace(), raw, Some(&deps.data_dir)) {
                    Ok(p) => p,
                    Err(e) => {
                        problems.push(format!("新增 {raw}:{e}"));
                        continue;
                    }
                };
                match current_text(&path, raw, &vstate) {
                    Ok(Some(_)) => {
                        problems.push(format!("新增 {raw}:文件已存在(要改它请用 Update File)"));
                        continue;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        problems.push(format!("新增 {raw}:{e}"));
                        continue;
                    }
                }
                let content = if lines.is_empty() {
                    String::new()
                } else {
                    let mut s = lines.join("\n");
                    s.push('\n');
                    s
                };
                let rel = display_rel(scope.workspace(), &path);
                vstate.insert(path.clone(), Some(content.clone()));
                actions.push(PlannedAction::Write {
                    path,
                    rel: rel.clone(),
                    content,
                });
                summaries.push(format!("新增 {rel}({} 行)", lines.len()));
            }
            PatchOp::Update {
                path: raw,
                move_to,
                hunks,
            } => {
                let path = match safe_workspace_path(scope.workspace(), raw, Some(&deps.data_dir)) {
                    Ok(p) => p,
                    Err(e) => {
                        problems.push(format!("修改 {raw}:{e}"));
                        continue;
                    }
                };
                let content = match current_text(&path, raw, &vstate) {
                    Ok(Some(c)) => c,
                    Ok(None) => {
                        problems.push(format!("修改 {raw}:文件不存在(新建请用 Add File)"));
                        continue;
                    }
                    Err(e) => {
                        problems.push(format!("修改 {raw}:{e}"));
                        continue;
                    }
                };
                // 先读后写:本补丁已触碰过的文件跳过(前面的写入会刷新读记录);
                // 其余与 fs_edit 同口径——没读过不许改
                if !vstate.contains_key(&path) {
                    if let Err(e) = scope.check_read_before_write(&path) {
                        problems.push(format!("修改 {raw}:{e}"));
                        continue;
                    }
                }
                let (mut lines, eol, had_nl) = split_lines(&content);
                let mut hunk_fail: Option<String> = None;
                for hunk in hunks {
                    match find_unique(&lines, &hunk.before) {
                        Ok(idx) => {
                            lines.splice(idx..idx + hunk.before.len(), hunk.after.iter().cloned());
                        }
                        Err(e) => {
                            hunk_fail =
                                Some(format!("修改 {raw}:第 {} 行附近的修改块:{e}", hunk.line_no));
                            break;
                        }
                    }
                }
                if let Some(e) = hunk_fail {
                    problems.push(e);
                    continue;
                }
                let new_content = join_lines(&lines, eol, had_nl);
                if new_content.len() > MAX_FILE_BYTES as usize {
                    problems.push(format!(
                        "修改 {raw}:结果超过单文件上限 {MAX_FILE_BYTES} 字节"
                    ));
                    continue;
                }
                let rel = display_rel(scope.workspace(), &path);

                // Move:先写新路径(create),再删旧路径(delete)——两笔都进台账,回滚可逆
                if let Some(target_raw) = move_to {
                    let target = match safe_workspace_path(
                        scope.workspace(),
                        target_raw,
                        Some(&deps.data_dir),
                    ) {
                        Ok(p) => p,
                        Err(e) => {
                            problems.push(format!("移动 {raw} → {target_raw}:{e}"));
                            continue;
                        }
                    };
                    if target == path {
                        problems.push(format!("移动 {raw}:目标与原路径相同"));
                        continue;
                    }
                    match current_text(&target, target_raw, &vstate) {
                        Ok(Some(_)) => {
                            problems.push(format!("移动 {raw} → {target_raw}:目标已存在"));
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) => {
                            problems.push(format!("移动 {raw} → {target_raw}:{e}"));
                            continue;
                        }
                    }
                    let rel_new = display_rel(scope.workspace(), &target);
                    vstate.insert(target.clone(), Some(new_content.clone()));
                    vstate.insert(path.clone(), None);
                    actions.push(PlannedAction::Write {
                        path: target,
                        rel: rel_new.clone(),
                        content: new_content,
                    });
                    actions.push(PlannedAction::Delete {
                        path,
                        rel: rel.clone(),
                    });
                    if hunks.is_empty() {
                        summaries.push(format!("移动 {rel} → {rel_new}"));
                    } else {
                        summaries.push(format!("移动 {rel} → {rel_new}({} 处修改)", hunks.len()));
                    }
                } else {
                    vstate.insert(path.clone(), Some(new_content.clone()));
                    actions.push(PlannedAction::Write {
                        path,
                        rel: rel.clone(),
                        content: new_content,
                    });
                    summaries.push(format!("修改 {rel}({} 处)", hunks.len()));
                }
            }
            PatchOp::Delete { path: raw } => {
                let path = match safe_workspace_path(scope.workspace(), raw, Some(&deps.data_dir)) {
                    Ok(p) => p,
                    Err(e) => {
                        problems.push(format!("删除 {raw}:{e}"));
                        continue;
                    }
                };
                match current_text(&path, raw, &vstate) {
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        problems.push(format!("删除 {raw}:文件不存在"));
                        continue;
                    }
                    Err(e) => {
                        problems.push(format!("删除 {raw}:{e}"));
                        continue;
                    }
                }
                if !vstate.contains_key(&path) {
                    if let Err(e) = scope.check_read_before_write(&path) {
                        problems.push(format!("删除 {raw}:{e}"));
                        continue;
                    }
                }
                let rel = display_rel(scope.workspace(), &path);
                vstate.insert(path.clone(), None);
                actions.push(PlannedAction::Delete {
                    path,
                    rel: rel.clone(),
                });
                summaries.push(format!("删除 {rel}"));
            }
        }
    }

    if problems.is_empty() {
        Ok((actions, summaries))
    } else {
        Err(problems)
    }
}

pub(super) fn register_patch_tool(registry: &ToolRegistry, deps: Arc<ToolDeps>) {
    registry.register(
        ToolDefinition {
            name: PATCH_TOOL.into(),
            description: "对工作区内文件应用结构化补丁(Codex 风格):一次调用可跨多文件新增/修改/删除/移动,先整体校验后落盘——任一问题则全部不应用。适合批量重构;单文件小改用 fs_edit 更省。"
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "patch": { "type": "string", "description": "结构化补丁文本:以 *** Add/Update/Delete File: 开头分块,Update 块内 \"@@\" 分隔多个修改块,\" \" 上下文行、\"-\" 删除行、\"+\" 新增行;可整体包在 *** Begin Patch / *** End Patch 之间" }
                },
                "required": ["patch"]
            }),
        },
        Arc::new(move |args: serde_json::Value, ctx: ToolContext| {
            let deps = deps.clone();
            Box::pin(async move { run_patch(&deps, &ctx, &args) })
        }),
    );
}

/// 工具执行入口(注册与单测共用)
fn run_patch(
    deps: &ToolDeps,
    ctx: &ToolContext,
    args: &serde_json::Value,
) -> Result<String, String> {
    let raw = args.get("patch").and_then(|v| v.as_str()).unwrap_or("");
    if raw.trim().is_empty() {
        return Err("patch 不能为空:请给出结构化补丁文本".into());
    }
    if raw.len() > MAX_PATCH_BYTES {
        return Err(format!(
            "补丁过大({} 字节,上限 {MAX_PATCH_BYTES});请拆分为多条 fs_patch 调用",
            raw.len()
        ));
    }
    let ops = parse_patch(raw)?;
    if ops.is_empty() {
        return Err("补丁不包含任何操作(没有 *** Add/Update/Delete File 行)".into());
    }
    if ops.len() > MAX_PATCH_OPS {
        return Err(format!(
            "操作数过多({},上限 {MAX_PATCH_OPS});请拆分为多条 fs_patch 调用",
            ops.len()
        ));
    }
    let (actions, summaries) = plan_patch(deps, ctx, &ops).map_err(|mut problems| {
        let mut msg = format!("补丁未应用(共 {} 个问题;所有文件保持原样):", problems.len());
        for (i, p) in problems.drain(..).enumerate() {
            msg.push_str(&format!("\n{}. {p}", i + 1));
        }
        msg
    })?;

    let scope = scope_of(ctx)?;
    // TMR-4:落盘前统一认领整批目标(Write 的新路径 + Delete/Move 的源路径)。
    // 任一冲突则整条补丁不应用——与 plan_patch「先整体校验后落盘」同语义;
    // 部分认领残留是安全的(仍归本 owner,重试可继续)。
    let mut conflicts: Vec<String> = Vec::new();
    for action in &actions {
        let path = match action {
            PlannedAction::Write { path, .. } | PlannedAction::Delete { path, .. } => path,
        };
        if let Err(e) = scope.reserve_write(path) {
            conflicts.push(e);
        }
    }
    if !conflicts.is_empty() {
        let mut msg = format!(
            "补丁未应用(文件所有权冲突,共 {} 处;所有文件保持原样):",
            conflicts.len()
        );
        for (i, p) in conflicts.iter().enumerate() {
            msg.push_str(&format!("\n{}. {p}", i + 1));
        }
        return Err(msg);
    }
    let total = actions.len();
    for (done, action) in actions.iter().enumerate() {
        let res = match action {
            PlannedAction::Write { path, rel, content } => {
                let baseline = task_change_service::Baseline::capture(path);
                match crate::utils::fs_atomic::write_atomic(path, content.as_bytes()) {
                    Ok(()) => {
                        // 写后刷新读记录(与 fs_write 同款:否则同会话连续操作会被自己拦下)
                        if let Ok(stamp) = ExecScope::stamp_of(path) {
                            scope.note_read(path, stamp);
                        }
                        note_change(deps, ctx, rel, path, &baseline);
                        Ok(())
                    }
                    Err(e) => Err(format!("{rel}:{e}")),
                }
            }
            PlannedAction::Delete { path, rel } => {
                // 基线必须在删除**之前** capture(同 fs_write 口径),否则回滚无源
                let baseline = task_change_service::Baseline::capture(path);
                match std::fs::remove_file(path) {
                    Ok(()) => {
                        if let Some(task_id) = task_change_service::task_id_of(&ctx.session_id) {
                            // PRODCAP-1:记账 + file_changed 事件(与 fs_write/fs_edit 同口径)
                            let tasks = deps.tasks.get().and_then(|w| w.upgrade());
                            task_change_service::record_and_notify(
                                &deps.db,
                                tasks.as_deref(),
                                &task_id,
                                rel,
                                "delete",
                                "tool",
                                &baseline,
                                None,
                            );
                        }
                        Ok(())
                    }
                    Err(e) => Err(format!("{rel}:{e}")),
                }
            }
        };
        if let Err(e) = res {
            return Err(format!(
                "补丁**部分应用**:已完成 {done}/{total} 项,在 {e} 失败;后续 {} 项未执行。已落盘的改动均已记账,可用任务回滚收拾",
                total - done - 1
            ));
        }
    }

    let mut out = format!("已应用补丁(共 {} 项操作):", summaries.len());
    for s in &summaries {
        out.push_str(&format!("\n- {s}"));
    }
    Ok(out)
}

/// fs_patch 的「工作状态锚点」:补丁里的目标路径清单(去重、按出现顺序、至多 3 个)。
///
/// 供 `agents/engine/messages/trim.rs` 的锚点消费(批次 3 机制)取值——补丁是结构化工具,
/// 首行("*** Begin Patch")没有信息量,锚点应是目标文件坐标。这里只做轻量行扫描
/// (与 parse 共用同一套头部前缀常量);锚点消费在历史裁剪热路径上,对畸形补丁
/// **尽力而为**、绝不报错。
pub(crate) fn patch_anchor(name: &str, arguments: &str) -> Option<String> {
    if name != PATCH_TOOL {
        return None;
    }
    let patch = serde_json::from_str::<serde_json::Value>(arguments)
        .ok()?
        .get("patch")?
        .as_str()?
        .to_string();
    let mut paths: Vec<String> = Vec::new();
    for line in patch.lines() {
        let t = line.trim_start();
        for header in [ADD_HEADER, UPDATE_HEADER, DELETE_HEADER, MOVE_HEADER] {
            if let Some(rest) = t.strip_prefix(header) {
                let p = rest.trim();
                if !p.is_empty() && !paths.iter().any(|x| x == p) {
                    paths.push(p.to_string());
                }
            }
            if paths.len() >= 3 {
                break;
            }
        }
        if paths.len() >= 3 {
            break;
        }
    }
    if paths.is_empty() {
        None
    } else {
        Some(paths.join(", "))
    }
}

#[cfg(test)]
#[path = "agent_tools_fs_patch_tests.rs"]
mod tests;
