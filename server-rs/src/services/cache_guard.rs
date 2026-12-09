//! 通用「缓存护盾（Prompt Cache Guard）」与真实字节级前缀缓存诊断器：
//! 1. 配置持久化（`data/cache_guard.json`）：
//!    - `route_triggered_wb_to_tail`：非 constant 关键词动态触发世界书（原位 before_char/after_char）
//!      自动改挂最新用户消息前尾部，保护整段聊天历史前缀不被关键词闪断冲毁；
//!    - `depth_regex_bucket_stride`：对 `min_depth >= 2` / `max_depth >= 2` 的滑动深度 `prompt_only`
//!      正则按步长分桶更新边界，避免每轮原地改写一条中间楼层导致后方 20+ 轮全量缓存失活。
//! 2. `PrefixDiffTracker`：按 session 记录每轮实际下发消息指纹，逐轮比对计算本地理论稳定率与
//!    首个变动位置，帮助用户一眼区分「本地前缀被破坏」还是「上游公益站号池抖动」。

use crate::models::types::LlmMessage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const CACHE_GUARD_FILE: &str = "cache_guard.json";
const MAX_TRACKED_SESSIONS: usize = 32;

fn default_true() -> bool {
    true
}

fn default_stride() -> u32 {
    12
}

/// 缓存护盾配置（全预设通用，默认开启）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CacheGuardConfig {
    /// 缓存护盾总开关（默认开启）
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 非 constant 触发型 before_char / after_char 世界书自动尾置（常驻条目保持原位不动）
    #[serde(default = "default_true")]
    pub route_triggered_wb_to_tail: bool,
    /// 滑动深度 prompt_only 正则分桶步长（条数，默认 12 ≈ 6 轮；0 = 关闭分桶）
    #[serde(default = "default_stride")]
    pub depth_regex_bucket_stride: u32,
    /// 将位于 chatHistory 之后的静态规则（文风/格式/思考等，不含破限与动态宏）前置到历史前，大幅提升前缀缓存命中率
    #[serde(default = "default_true")]
    pub hoist_static_post_rules: bool,
    /// 稳定 `@D` / 作者注（ANTop/ANBottom）深度注入：纯静态蓝灯常驻条目自动提到 after_char 静态前缀，
    /// 动态或深层 `@D >= 2` 条目锚定到历史末尾 `@D0`，彻底避免每轮在历史中段滑动炸穿前缀缓存
    #[serde(default = "default_true")]
    pub stabilize_at_depth: bool,
}

impl Default for CacheGuardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            route_triggered_wb_to_tail: true,
            depth_regex_bucket_stride: default_stride(),
            hoist_static_post_rules: true,
            stabilize_at_depth: true,
        }
    }
}

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CACHE_GUARD_FILE)
}

pub fn load(data_dir: &Path) -> CacheGuardConfig {
    let p = config_path(data_dir);
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return CacheGuardConfig::default();
    };
    serde_json::from_str::<CacheGuardConfig>(&raw).unwrap_or_default()
}

pub fn save(data_dir: &Path, mut cfg: CacheGuardConfig) -> Result<CacheGuardConfig, String> {
    if cfg.depth_regex_bucket_stride > 64 {
        cfg.depth_regex_bucket_stride = 64;
    }
    if let Err(e) = std::fs::create_dir_all(data_dir) {
        return Err(format!("创建数据目录失败：{e}"));
    }
    let body = serde_json::to_string_pretty(&cfg).map_err(|e| format!("序列化失败：{e}"))?;
    let p = config_path(data_dir);
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, body).map_err(|e| format!("写入缓存护盾配置失败：{e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("落盘缓存护盾配置失败：{e}"))?;
    Ok(cfg)
}

/// 按步长分桶计算「冻结总长度」：在同一桶内，历史消息 i 的有效深度保持严格不变，
/// 连续多轮零历史改写，仅跨桶时批量推进一次裁剪边界。
pub fn bucketed_total_for_depth_regex(non_sys_total: usize, cfg: &CacheGuardConfig) -> usize {
    if !cfg.enabled || cfg.depth_regex_bucket_stride == 0 {
        return non_sys_total;
    }
    let stride = cfg.depth_regex_bucket_stride as usize;
    (non_sys_total / stride) * stride
}

/// 计算单条正则脚本对某条历史消息应使用的有效深度：
/// - `min_depth <= 1` 且无 `max_depth`（如「思维链对AI隐藏」`minDepth=1`）：始终使用真实深度，
///   最新回复首轮即被稳定剥除且此后不再变化，零缓存损伤；
/// - `min_depth >= 2` 或带 `max_depth`：使用分桶总长度计算有效深度，阻止每轮改写中段历史！
pub fn effective_regex_depth(
    non_sys_idx: usize,
    non_sys_total: usize,
    min_depth: Option<u32>,
    max_depth: Option<u32>,
    cfg: &CacheGuardConfig,
) -> u32 {
    let actual = non_sys_total.saturating_sub(1 + non_sys_idx) as u32;
    if !cfg.enabled || cfg.depth_regex_bucket_stride == 0 {
        return actual;
    }
    let needs_bucket = min_depth.is_some_and(|m| m >= 2) || max_depth.is_some();
    if !needs_bucket {
        return actual;
    }
    let bucket_total = bucketed_total_for_depth_regex(non_sys_total, cfg);
    bucket_total.saturating_sub(1 + non_sys_idx) as u32
}

// ==================== 真实字节级前缀缓存差异诊断器 ====================

#[derive(Debug, Clone)]
struct MsgFingerprint {
    role: String,
    hash: u64,
    est_tokens: u64,
}

/// 面向前端缓存健康面板的单轮前缀诊断报告
#[derive(Debug, Clone, Serialize)]
pub struct PrefixDiffReport {
    pub session_id: String,
    pub turn_count: u32,
    pub local_stable_tokens: u64,
    pub local_total_tokens: u64,
    /// 本地理论最高缓存命中率（0.0..=1.0；首轮无对比基线时为 None）
    pub local_stable_ratio: Option<f64>,
    /// 位于最后一条对话消息之后的后置预设/规则估算 token（天然无法被前缀缓存命中）
    pub post_history_tokens: u64,
    pub first_diff_index: Option<usize>,
    pub first_diff_role: Option<String>,
    /// "first_turn" | "normal_append" | "prefix_mutated" | "history_mutated" | "trimmed"
    pub first_diff_kind: String,
    pub diagnosis_zh: String,
}

#[derive(Debug, Clone)]
struct SessionPrefixState {
    last_msgs: Vec<MsgFingerprint>,
    last_report: PrefixDiffReport,
    seq: u64,
}

#[derive(Default)]
struct TrackerStore {
    seq: u64,
    latest_session: Option<String>,
    by_session: HashMap<String, SessionPrefixState>,
}

static TRACKER: OnceLock<Mutex<TrackerStore>> = OnceLock::new();

fn tracker() -> &'static Mutex<TrackerStore> {
    TRACKER.get_or_init(|| Mutex::new(TrackerStore::default()))
}

/// FNV-1a 64-bit 确定性内容哈希（跨调用稳定、零外部依赖）
fn fnv1a_64(role: &str, content: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in role
        .as_bytes()
        .iter()
        .chain([0xffu8].iter())
        .chain(content.as_bytes().iter())
    {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// 粗估单条消息 token（中文约 1.3 字/tok，英文约 4 字节/tok，仅用于占比诊断）
fn estimate_msg_tokens(content: &str) -> u64 {
    let mut ascii_bytes = 0u64;
    let mut non_ascii_chars = 0u64;
    for ch in content.chars() {
        if ch.is_ascii() {
            ascii_bytes += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    ((ascii_bytes / 4) + ((non_ascii_chars * 4) / 5) + 4).max(1)
}

/// 计算消息数组与上一轮的真实字节级前缀稳定率，并给出精准归因（兼容旧签名）。
pub fn record_sent_messages(session_id: &str, messages: &[LlmMessage]) -> PrefixDiffReport {
    record_sent_messages_with_boundary(session_id, messages, None)
}

/// 带真实 `post_history_start` 边界的前缀差异诊断（避免 Ny-Gemini 等历史后含 user/assistant 预填的预设误判）。
pub fn record_sent_messages_with_boundary(
    session_id: &str,
    messages: &[LlmMessage],
    post_history_start: Option<usize>,
) -> PrefixDiffReport {
    let cur: Vec<MsgFingerprint> = messages
        .iter()
        .map(|m| MsgFingerprint {
            role: m.role.clone(),
            hash: fnv1a_64(&m.role, &m.content),
            est_tokens: estimate_msg_tokens(&m.content),
        })
        .collect();
    let total_tokens: u64 = cur.iter().map(|m| m.est_tokens).sum();
    let last_dialog_idx = match post_history_start {
        Some(start) if start > 0 && start <= cur.len() => Some(start - 1),
        _ => cur
            .iter()
            .rposition(|m| m.role == "user" || m.role == "assistant"),
    };
    let post_history_tokens: u64 = match last_dialog_idx {
        Some(idx) if idx + 1 < cur.len() => cur[idx + 1..].iter().map(|m| m.est_tokens).sum(),
        _ => 0,
    };

    let mut guard = tracker().lock().unwrap_or_else(|e| e.into_inner());
    guard.seq += 1;
    let seq = guard.seq;

    let report = match guard.by_session.get(session_id) {
        None => PrefixDiffReport {
            session_id: session_id.to_string(),
            turn_count: 1,
            local_stable_tokens: 0,
            local_total_tokens: total_tokens,
            local_stable_ratio: None,
            post_history_tokens,
            first_diff_index: None,
            first_diff_role: None,
            first_diff_kind: "first_turn".to_string(),
            diagnosis_zh: if post_history_tokens > 0 && total_tokens > 0 {
                let post_pct = ((post_history_tokens * 100) / total_tokens).min(100);
                format!("本会话首轮建立基线（历史后置预设约占 {post_pct}%）；再聊一轮后将显示精确前缀稳定率")
            } else {
                "本会话首轮建立基线；再聊一轮后将显示精确前缀稳定率".to_string()
            },
        },
        Some(prev) => {
            let prev_msgs = &prev.last_msgs;
            let mut stable_tokens = 0u64;
            let mut diff_idx = None;
            let common = prev_msgs.len().min(cur.len());
            for i in 0..common {
                if prev_msgs[i].hash == cur[i].hash {
                    stable_tokens += cur[i].est_tokens;
                } else {
                    diff_idx = Some(i);
                    break;
                }
            }
            if diff_idx.is_none() && cur.len() != prev_msgs.len() {
                diff_idx = Some(common);
            }
            let ratio = if total_tokens > 0 {
                Some((stable_tokens as f64 / total_tokens as f64).clamp(0.0, 1.0))
            } else {
                None
            };
            let first_dialog_idx = cur
                .iter()
                .position(|m| m.role == "user" || m.role == "assistant")
                .unwrap_or(cur.len());
            let (kind, diag) = match diff_idx {
                None => (
                    "normal_append".to_string(),
                    "前缀 100% 稳定未发生任何变动".to_string(),
                ),
                Some(idx) if idx < first_dialog_idx => (
                    "prefix_mutated".to_string(),
                    format!(
                        "第 #{} 条前置系统消息（角色/世界书/预设前段）本轮发生变化，导致后方历史前缀失活；建议开启缓存护盾并检查前置动态宏",
                        idx + 1
                    ),
                ),
                Some(idx)
                    if last_dialog_idx.is_some_and(|last_d| idx + 2 >= last_d) =>
                {
                    let pct = ((stable_tokens * 100) / total_tokens.max(1)).min(100);
                    let post_pct = ((post_history_tokens * 100) / total_tokens.max(1)).min(100);
                    if post_pct >= 15 {
                        (
                            "normal_append".to_string(),
                            format!(
                                "本地前缀正常（理论可命中约 {pct}%；当前预设在历史后方挂有约 {post_pct}% 尾部规则不可缓存；若上游命中仍明显低于 {pct}%，通常为公益站多号池轮询）"
                            ),
                        )
                    } else {
                        (
                            "normal_append".to_string(),
                            format!(
                                "本地前缀正常（理论可命中约 {pct}%；若上游实际命中显著偏低，通常为通道/公益站多号池轮询或未启用缓存）"
                            ),
                        )
                    }
                }
                Some(idx) => {
                    let pct = ((stable_tokens * 100) / total_tokens.max(1)).min(100);
                    (
                        "history_mutated".to_string(),
                        format!(
                            "历史中段第 #{} 条消息发生变动（仅前 {pct}% 保持稳定），常见原因为滑动深度正则（minDepth≥2）或 @D 深度插入移位；开启「缓存护盾」可大幅改善",
                            idx + 1
                        ),
                    )
                }
            };
            PrefixDiffReport {
                session_id: session_id.to_string(),
                turn_count: prev.last_report.turn_count.saturating_add(1),
                local_stable_tokens: stable_tokens,
                local_total_tokens: total_tokens,
                local_stable_ratio: ratio,
                post_history_tokens,
                first_diff_index: diff_idx,
                first_diff_role: diff_idx.and_then(|i| cur.get(i).map(|m| m.role.clone())),
                first_diff_kind: kind,
                diagnosis_zh: diag,
            }
        }
    };

    guard.by_session.insert(
        session_id.to_string(),
        SessionPrefixState {
            last_msgs: cur,
            last_report: report.clone(),
            seq,
        },
    );
    guard.latest_session = Some(session_id.to_string());
    if guard.by_session.len() > MAX_TRACKED_SESSIONS {
        if let Some(oldest_key) = guard
            .by_session
            .iter()
            .min_by_key(|(_, st)| st.seq)
            .map(|(k, _)| k.clone())
        {
            guard.by_session.remove(&oldest_key);
        }
    }
    report
}

/// 读取某会话（或最近活跃会话）的最新前缀差异诊断
pub fn latest_prefix_diff(session_id: Option<&str>) -> Option<PrefixDiffReport> {
    let guard = tracker().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
        guard.by_session.get(sid).map(|s| s.last_report.clone())
    } else {
        guard
            .latest_session
            .as_deref()
            .and_then(|sid| guard.by_session.get(sid))
            .map(|s| s.last_report.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucketed_depth_keeps_historical_messages_stable_across_turns() {
        let cfg = CacheGuardConfig {
            enabled: true,
            route_triggered_wb_to_tail: true,
            depth_regex_bucket_stride: 12,
            hoist_static_post_rules: true,
            stabilize_at_depth: true,
        };
        // min_depth=1 不分桶，立即生效
        assert_eq!(effective_regex_depth(24, 26, Some(1), None, &cfg), 1);
        // min_depth=24 在 26/28/30/32/34 条（同一桶 24）期间，第 0 条深度恒为 23，绝不逐轮改写！
        for total in [26usize, 28, 30, 32, 34] {
            assert_eq!(
                effective_regex_depth(0, total, Some(24), None, &cfg),
                23,
                "total={total} 时同一桶内不应改写历史"
            );
        }
        // 到 36 条跨桶后，0..=11 一次性批量跨过 min_depth=24
        assert_eq!(effective_regex_depth(0, 36, Some(24), None, &cfg), 35);
        assert_eq!(effective_regex_depth(11, 36, Some(24), None, &cfg), 24);
        assert_eq!(effective_regex_depth(12, 36, Some(24), None, &cfg), 23);
    }

    #[test]
    fn prefix_diff_tracker_pinpoints_prefix_vs_history_vs_normal_append() {
        let sid = "test-prefix-diff-diag";
        let m_sys = LlmMessage::plain("system", "固定系统提示词".repeat(40).as_str());
        let m_u1 = LlmMessage::plain("user", "第一轮用户输入");
        let m_a1 = LlmMessage::plain("assistant", "第一轮回复正文内容".repeat(20).as_str());
        let m_u2 = LlmMessage::plain("user", "第二轮用户输入");
        let m_post = LlmMessage::plain("system", "后置预设规则".repeat(15).as_str());

        let r1 = record_sent_messages(
            sid,
            &[m_sys.clone(), m_u1.clone(), m_a1.clone(), m_post.clone()],
        );
        assert_eq!(r1.first_diff_kind, "first_turn");
        assert!(r1.post_history_tokens > 0);

        // 正常追加一轮：前 3 条完全稳定
        let r2 = record_sent_messages(
            sid,
            &[
                m_sys.clone(),
                m_u1.clone(),
                m_a1.clone(),
                m_u2.clone(),
                m_post.clone(),
            ],
        );
        assert_eq!(r2.first_diff_kind, "normal_append");
        assert!(r2.local_stable_ratio.unwrap() > 0.7);

        // 模拟前置系统（如动态世界书 before_char）变动
        let m_sys_changed = LlmMessage::plain("system", "变动后的系统提示词".repeat(40).as_str());
        let r3 = record_sent_messages(sid, &[m_sys_changed, m_u1, m_a1, m_u2, m_post]);
        assert_eq!(r3.first_diff_kind, "prefix_mutated");
        assert_eq!(r3.first_diff_index, Some(0));
    }
}
