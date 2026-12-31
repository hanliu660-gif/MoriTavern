// 上下文压缩(借鉴 deepseek-harness compaction):可逆投影 + LLM 摘要。
// 设计要点:
//   - 原文消息永不删除,摘要存 session_compactions 表;删摘要行即恢复完整历史(可逆)。
//   - 投影(读):存在摘要时,模型可见历史 = [摘要] + 摘要截止点之后的原文。
//   - 生成(写):mode=manual 且请求带 compact 标记,或 mode=auto 且历史 token 超阈值,
//     把「较早历史」压成一条摘要,保留最近 KEEP_RECENT_MESSAGES 条原文。
// 本模块上半为纯函数与提示词文本;引擎侧 LLM 调用与落库方法
// (clear_compaction/compact_session/maybe_compact)自 engine/mod.rs 拆分迁入文件尾 impl 块。
use super::*;
#[path = "compaction_chunks.rs"]
mod chunks;
#[path = "compaction_progress.rs"]
pub(crate) mod progress;
use crate::models::types::{ImageRef, MessageRecord};
use chunks::{SummaryJob, SummaryTarget};

/// 压缩后保留的最近消息条数默认值(约等于最近 2 轮对话),避免摘要后模型丢失当前语境。
/// 可经设置项 compaction_keep_recent 覆盖(默认 4)。
/// 默认保留尾部消息条数(设置项默认值 4;实际运行时允许下探到 2,仅单测复用此常量)。
#[cfg(test)]
pub(super) const DEFAULT_KEEP_RECENT_MESSAGES: usize = 4;

/// snip 档保留尾部原文条数(缓存感知管线:陈旧裁剪不碰最近上下文)
pub(super) const SNIP_KEEP_TAIL: usize = 2;

/// snip 档触发水位(先于 compact 档 0.8):历史 token 占上下文窗口比例达到即零成本裁剪
pub(super) const SNIP_THRESHOLD: f64 = 0.6;

/// 压缩摘要默认输出上限:普通模型不额外花钱,同时为思考模型(DeepSeek-R1/o1 等)预留足够 reasoning 空间
const COMPACTION_MAX_TOKENS: u32 = 2048;

/// 压缩摘要推理耗尽提额重试上限(正文为空但已消耗 completion_tokens 时翻倍重试)
const COMPACTION_HEAL_MAX_TOKENS: u32 = 4096;

/// 计算「投影后历史」的 token 数(摘要 + 截止点之后的保留原文):
/// 压缩/裁剪判定必须用投影后的模型可见口径,避免已折叠原文重复计入导致每轮复触摘要与前缀缓存失效。
pub(super) fn count_projected_tokens(
    projected: &ProjectedHistory,
    ts: &mut crate::services::token_service::TokenService,
    model: &str,
) -> i64 {
    let mut total: i64 = 0;
    if let Some(summary) = projected.summary.as_deref() {
        if !summary.is_empty() {
            total += ts.count_tokens(summary, model) + 4;
        }
    }
    for (_, content) in &projected.tuples {
        total += ts.count_tokens(content, model) + 4;
    }
    if total > 0 {
        total + 2
    } else {
        0
    }
}

fn add_usage(acc: &mut TokenUsage, delta: &TokenUsage) {
    acc.prompt_tokens += delta.prompt_tokens;
    acc.completion_tokens += delta.completion_tokens;
    acc.total_tokens += delta.total_tokens;
    acc.prompt_cache_hit_tokens += delta.prompt_cache_hit_tokens;
    acc.prompt_cache_miss_tokens += delta.prompt_cache_miss_tokens;
}

/// 投影结果:摘要(可空)+ 保留段的 (role, content) 历史视图。
/// 摘要为 None 表示无压缩,历史视图 = 完整历史(不含 system,交由消息构建层跳过)。
pub(super) struct ProjectedHistory {
    pub summary: Option<String>,
    pub tuples: Vec<(String, String)>,
    /// 与 `tuples` 逐条对齐的图像引用(视觉能力包 D2;存储形态,data_url 留空)。
    /// 解析成 data URL 由引擎侧 `ImageService::resolve_recent` 完成——
    /// 本函数保持纯函数(不触盘),压缩截断点与 tuples 用同一过滤条件,天然对齐。
    pub images: Vec<Vec<ImageRef>>,
}

/// 按已存在的压缩摘要投影历史:
///   - 无摘要:返回完整历史(role, content),行为与既有 history_tuples 一致。
///   - 有摘要(upto):返回 [摘要] + id > upto 的原文。
///
/// 摘要作为独立字段返回(不塞进 tuples),由消息构建层拼入 system,避免被历史循环跳过。
pub(super) fn project_history(
    history: &[MessageRecord],
    compaction: Option<(i64, String)>,
) -> ProjectedHistory {
    match compaction {
        None => ProjectedHistory {
            summary: None,
            tuples: history
                .iter()
                .map(|m| (m.role.clone(), m.content.clone()))
                .collect(),
            images: history
                .iter()
                .map(|m| ImageRef::refs_from_extra(&m.extra))
                .collect(),
        },
        Some((upto, summary)) => ProjectedHistory {
            summary: Some(summary),
            tuples: history
                .iter()
                .filter(|m| m.id > upto)
                .map(|m| (m.role.clone(), m.content.clone()))
                .collect(),
            images: history
                .iter()
                .filter(|m| m.id > upto)
                .map(|m| ImageRef::refs_from_extra(&m.extra))
                .collect(),
        },
    }
}

/// 计算压缩分界:返回「待压缩段」的消息条数(前 n 条进摘要,后 (len-n) 条保留原文)。
/// keep_recent 为保留尾部的条数(设置项 compaction_keep_recent,默认 4)。
/// 历史条数不足以保留 keep_recent 条时返回 None(无需压缩)。
pub(super) fn compaction_split(history: &[MessageRecord], keep_recent: usize) -> Option<usize> {
    let len = history.len();
    if len <= keep_recent {
        return None;
    }
    Some(len - keep_recent)
}

/// 待压缩段(前 to_compact 条)的截止消息 id:即这段最后一条消息的自增 id。
/// 摘要覆盖该 id(含)之前的全部历史;投影时保留 id > upto 的消息。
pub(super) fn upto_message_id(history: &[MessageRecord], to_compact: usize) -> Option<i64> {
    if to_compact == 0 || to_compact > history.len() {
        return None;
    }
    history.get(to_compact - 1).map(|m| m.id)
}

/// auto 模式触发判定:历史 token 数是否达到上下文窗口上限的 threshold 比例。
/// 纯函数,便于单测;max_context 为 0 或阈值越界时保守返回 false(不触发)。
pub(super) fn should_auto_compact(history_tokens: i64, max_context: u32, threshold: f32) -> bool {
    if max_context == 0 || !(0.5..=0.95).contains(&threshold) {
        return false;
    }
    history_tokens as f64 >= max_context as f64 * threshold as f64
}

/// 压缩摘要的系统指令:强调保留人物关系、关键事件、当前情境与未完成伏笔,
/// 要求输出平实可续写的摘要正文(无编号、无元评论)。
///
/// 批次 3(HARNESS3-3)追加**条件式**的编码工作状态要求(2026-09-30):长任务跨压缩后
/// 模型必须仍记得「改过哪些文件 / 跑过什么命令 / 还有什么没做完」,否则会重复读、重复改。
/// 措辞刻意用「若这段历史涉及…否则不要凭空添加」的条件式,**不接任何开关**——
/// 角色扮演会话没有这类内容,即无可保留,行为逐字不变;而把能力包开关读进压缩路径
/// 等于让包渗进内核(违 `AGENTS.md`「不侵入内核架构」,也违本批定性:通用韧性改进)。
/// 「不要凭空添加」是硬约束:否则模型会给纯创作会话编出一条「待办事项」。
pub(super) fn compaction_system_prompt() -> &'static str {
    "你是对话历史的压缩助手。把下面的早期对话压缩成一段简洁、忠实、可续写的摘要,\
     用于替代原文注入给角色扮演模型。必须保留:人物关系与立场、已发生的关键事件与因果、\
     当前情境与未完成的伏笔/承诺、角色间的约定。\
     若这段历史还涉及改动文件或执行命令,则另须保留:改过哪些文件(写文件路径)、\
     执行过哪些命令及其结果要点、尚未完成的待办;历史里没有这类内容时不要凭空添加。\
     用第三人称平实叙述,不要编号、\
     不要复述原文、不要添加评论或「摘要如下」等元文本。\
     摘要只记事实,不要模仿正文的叙述人称;摘要中的第三人称只是摘要体,不代表本轮正文的人称。\
     区分角色亲历、旁白、内心活动和他人转述，保留信息来源和知情范围，不能把未获知的信息写成角色已知。\
     只输出摘要正文。"
}

/// 待压缩历史文本(供 LLM 摘要):按「角色: 内容」逐条拼接,role 映射为可读称呼。
#[cfg(test)]
pub(super) fn compaction_user_text(history_segment: &[MessageRecord]) -> String {
    compaction_user_text_named(history_segment, "用户", "角色", false)
}

/// 带真实面具名/角色卡名与脏标签清洗的待压缩文本构建。
pub(super) fn compaction_user_text_named(
    history_segment: &[MessageRecord],
    user_name: &str,
    chara_name: &str,
    strip_tags: bool,
) -> String {
    let u = if user_name.trim().is_empty() {
        "用户"
    } else {
        user_name.trim()
    };
    let c = if chara_name.trim().is_empty() {
        "角色"
    } else {
        chara_name.trim()
    };
    history_segment
        .iter()
        .filter(|m| crate::services::compaction_prefs::is_public_history(&m.extra))
        .map(|m| {
            let speaker = match m.role.as_str() {
                "user" => u,
                "assistant" => c,
                other => other,
            };
            let body = if strip_tags {
                crate::services::compaction_prefs::filtered_message(&m.content)
            } else {
                m.content.clone()
            };
            format!("{speaker}: {body}")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// 增量摘要段(缓存感知管线·改造 B):取 (upto_old, upto_new] 区间的消息。
/// upto_old 为 0 时等价于 [..upto_new](首次压缩兼容);upto_old >= upto_new
/// 返回空段(无新内容,调用方跳过压缩)。
pub(super) fn incremental_segment(
    history: &[MessageRecord],
    upto_old: i64,
    upto_new: i64,
) -> &[MessageRecord] {
    if upto_new <= upto_old {
        return &[];
    }
    let start = history
        .iter()
        .position(|m| m.id > upto_old)
        .unwrap_or(history.len());
    let end = history
        .iter()
        .position(|m| m.id > upto_new)
        .unwrap_or(history.len());
    &history[start..end.max(start)]
}

/// 增量摘要拼接:旧摘要原字节不动(前缀缓存稳定),增量以空行分隔追加在尾部。
/// 旧摘要为空(首次压缩)时仅返回增量;增量为空时旧摘要原样。
pub(super) fn merge_incremental_summary(old_summary: &str, increment: &str) -> String {
    let old = old_summary.trim();
    let inc = increment.trim();
    match (old.is_empty(), inc.is_empty()) {
        (true, _) => inc.to_string(),
        (_, true) => old.to_string(),
        (false, false)
            if old == inc
                || old
                    .strip_suffix(inc)
                    .is_some_and(|prefix| prefix.ends_with("\n\n")) =>
        {
            old.to_string()
        }
        (false, false) => format!("{old}\n\n{inc}"),
    }
}

/// snip 档触发判定(零成本裁剪,先于 LLM 摘要):历史 token 达到窗口 SNIP_THRESHOLD。
/// 纯函数;max_context 为 0(未配置)时保守返回 false。
pub(super) fn should_snip(history_tokens: i64, max_context: u32) -> bool {
    if max_context == 0 {
        return false;
    }
    history_tokens as f64 >= max_context as f64 * SNIP_THRESHOLD
}

/// snip 零成本裁剪(模型可见投影):尾部 SNIP_KEEP_TAIL 条原文保留,
/// 其余 content 字节数超过 max_bytes 的陈旧消息替换为占位符
/// 「[该消息已裁剪:N字符]」(N = 原字符数);含错误特征
/// (error/exception/failed/panic,大小写不敏感)的消息不裁(排障信息优先保留)。
/// 纯投影:返回新 Vec,不修改输入;数据库原文永不动(与可逆投影设计一致)。
pub(super) fn snip_tuples(tuples: &[(String, String)], max_bytes: usize) -> Vec<(String, String)> {
    let n = tuples.len();
    tuples
        .iter()
        .enumerate()
        .map(|(i, (role, content))| {
            let keep_original =
                i + SNIP_KEEP_TAIL >= n || content.len() <= max_bytes || looks_like_error(content);
            if keep_original {
                (role.clone(), content.clone())
            } else {
                (
                    role.clone(),
                    format!("[该消息已裁剪:{}字符]", content.chars().count()),
                )
            }
        })
        .collect()
}

/// 错误特征识别:content 命中任一关键词(大小写不敏感)即视为错误信息,snip 不裁
fn looks_like_error(content: &str) -> bool {
    let lower = content.to_ascii_lowercase();
    ["error", "exception", "failed", "panic"]
        .iter()
        .any(|kw| lower.contains(kw))
}

// ===== 引擎侧压缩方法(自 engine/mod.rs 拆分迁入,纯代码移动,逻辑不变)=====
// maybe_compact 原为 engine/mod.rs 私有方法,此处为 pub(super)(= 对 engine 可见),
// 可见范围与拆分前一致;clear_compaction/compact_session 本就 pub,未变。
impl AgentEngine {
    pub(super) fn compaction_data_dir(&self) -> std::path::PathBuf {
        self.data_dir.clone()
    }

    pub fn load_compaction_prefs(&self) -> crate::services::compaction_prefs::CompactionPrefs {
        crate::services::compaction_prefs::CompactionPrefs::load(&self.compaction_data_dir())
    }

    /// 解析会话对应的真实面具名与角色名（避免摘要里退化成模糊的「用户 / 角色」）。
    fn resolve_compaction_names(&self, session_id: &str) -> (String, String) {
        let char_id = self
            .sessions
            .get(session_id)
            .map(|s| s.character_id)
            .unwrap_or_default();
        let chara_name = if char_id.is_empty() {
            "角色".to_string()
        } else {
            self.characters
                .get(&char_id)
                .map(|c| c.chara_name)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "角色".to_string())
        };
        let user_name = self
            .user_persona
            .lock()
            .ok()
            .and_then(|p| {
                let cid = if char_id.is_empty() {
                    None
                } else {
                    Some(char_id.as_str())
                };
                p.get()
                    .resolve_for_character(cid)
                    .user_name()
                    .map(str::to_string)
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "用户".to_string());
        (user_name, chara_name)
    }

    /// 只有未指定连接和模型时才沿用当前主连接。显式选择与全局继承的连接都必须有效。
    async fn resolve_compaction_connector(
        &self,
        prefs: &crate::services::compaction_prefs::CompactionPrefs,
    ) -> Result<(Connector, String), String> {
        let (cid, model) = crate::services::aux_api_service::checked_aux_target(
            &self.compaction_data_dir(),
            &prefs.connection_id,
            &prefs.model_override,
        )?;
        if cid.is_empty() && model.is_empty() {
            return Ok((self.connector.read().await.clone(), self.model()));
        }
        let mut profile = {
            let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            if cid.is_empty() {
                s.active_connection()
            } else {
                s.connections.iter().find(|c| c.id == cid && c.enabled)
            }
            .cloned()
        }
        .ok_or("压缩连接不存在或已停用，请在压缩面板或全局副 API 设置中重新选择连接")?;
        if !model.is_empty() {
            profile.id = format!("{}::compact::{}", profile.id, model);
            profile.model = model;
        }
        if profile.connector_type != crate::services::settings_service::CONNECTOR_TYPE_MOCK
            && (profile.base_url.trim().is_empty() || profile.model.trim().is_empty())
        {
            return Err("压缩连接缺少地址或模型，请检查连接设置".into());
        }
        Ok((self.connector_pool.connector_for(&profile), profile.model))
    }

    /// 清除会话的压缩摘要(撤销压缩,恢复完整原文历史)。返回是否确有摘要被清除。
    pub fn clear_compaction(&self, session_id: &str) -> Result<bool, String> {
        let had = self.sessions.get_compaction(session_id).is_some()
            || !self.sessions.compaction_edit_backups(session_id).is_empty();
        self.sessions.delete_compaction(session_id)?;
        Ok(had)
    }

    /// 回退最近一次压缩快照（保留此前更早的摘要，避免写歪一段就全盘重来）。
    pub fn rollback_compaction(&self, session_id: &str) -> Result<bool, String> {
        self.sessions.rollback_latest_compaction(session_id)
    }

    /// 手动编辑保存当前压缩摘要正文（用于玩家校正幻觉或补关键约定）。
    pub fn update_compaction_summary(
        &self,
        session_id: &str,
        summary: &str,
        expected: Option<&crate::services::session_service::CompactionRecord>,
    ) -> Result<crate::services::session_service::CompactionRecord, String> {
        let cleaned = summary.trim();
        if cleaned.is_empty() {
            return Err("摘要正文不能为空；若要清除请点击「恢复完整历史」".into());
        }
        let Some(cur) = self.sessions.get_compaction_detail(session_id) else {
            return Err("当前会话尚未生成压缩摘要".into());
        };
        if expected.is_some_and(|old| old != &cur) {
            return Err("摘要已在其他窗口变更，请先复制当前草稿，刷新后再核对".into());
        }
        let tag = if cur.model.ends_with("(已编辑)") {
            cur.model.clone()
        } else if cur.model.is_empty() {
            "手动编辑".to_string()
        } else {
            format!("{} (已编辑)", cur.model)
        };
        self.sessions
            .commit_compaction(session_id, Some(&cur), &[], cleaned, &tag)
    }

    /// 手动压缩(独立端点 /api/chat/compact 调用):对会话较早历史做一次增量摘要压缩。
    /// 即使 compaction_mode 为 off 也允许玩家显式手动触发；支持副 API 与保留条数覆盖。
    pub async fn compact_session(&self, session_id: &str) -> Result<bool, String> {
        self.compact_session_with_keep(session_id, None).await
    }

    pub async fn compact_session_with_keep(
        &self,
        session_id: &str,
        keep_recent_override: Option<usize>,
    ) -> Result<bool, String> {
        self.compact_with_sources(session_id, keep_recent_override)
            .await
            .map(|(done, _)| done)
    }

    pub(crate) fn compaction_progress(&self, sid: &str) -> Value {
        self.compaction_tasks.get(sid)
    }

    pub(crate) async fn compact_with_sources(
        &self,
        session_id: &str,
        keep_recent_override: Option<usize>,
    ) -> Result<(bool, usize), String> {
        let progress = self.compaction_tasks.begin(session_id)?;
        let keep_recent = match keep_recent_override {
            Some(k) => k.clamp(2, 200),
            None => (self.settings_snapshot().compaction_keep_recent as usize).max(2),
        };
        let source = self.read_compaction_source(session_id, None).await?;
        let (abort, abort_rx) = AbortFlag::new();
        let mut usage = TokenUsage::default();
        let result = self
            .compact_source(
                session_id,
                &source,
                keep_recent,
                abort_rx,
                &mut usage,
                Some(&progress),
            )
            .await;
        self.record_usage(session_id, &usage).await;
        drop(abort);
        result
    }

    async fn read_compaction_source(
        &self,
        session_id: &str,
        before: Option<i64>,
    ) -> Result<crate::services::session_service::CompactionSource, String> {
        let sessions = self.sessions.clone();
        let sid = session_id.to_string();
        crate::models::data_activity::spawn_blocking(move || {
            sessions.compaction_source(&sid, before)
        })
        .await
        .map_err(|_| "读取会话历史失败，请重试".to_string())?
    }

    async fn compact_source(
        &self,
        session_id: &str,
        source: &crate::services::session_service::CompactionSource,
        keep_recent: usize,
        abort_rx: watch::Receiver<bool>,
        total_usage: &mut TokenUsage,
        progress: Option<&progress::Job<'_>>,
    ) -> Result<(bool, usize), String> {
        let history = &source.history;
        let upto = compaction_split(history, keep_recent)
            .and_then(|n| upto_message_id(history, n))
            .unwrap_or(0);
        let report = |phase, done, total| {
            if let Some(job) = progress {
                job.set(phase, done, total);
            }
        };
        let (upto_old, old_summary) = source
            .previous
            .as_ref()
            .map_or((0, ""), |r| (r.upto_message_id, r.summary.as_str()));
        if upto_old >= upto {
            // 旧快照没有出处时，只读原文建立索引，不将旧正文重新发给摘要模型。
            if progress.is_some() && upto_old > 0 && !source.indexed {
                let count = crate::utils::blocking::park_worker(|| {
                    self.sessions
                        .commit_story(session_id, source, upto_old, None, report)
                })?;
                return Ok((false, count));
            }
            return Ok((false, 0));
        }
        let segment = incremental_segment(history, upto_old, upto);
        if segment.is_empty() {
            return Ok((false, 0));
        }
        report("summarizing", 0, 0);
        let prefs = crate::services::compaction_prefs::CompactionPrefs::try_load(
            &self.compaction_data_dir(),
        )?;
        let (user_name, chara_name) = self.resolve_compaction_names(session_id);
        let sys_prompt = if prefs.custom_prompt.trim().is_empty() {
            compaction_system_prompt()
        } else {
            prefs.custom_prompt.trim()
        };
        let text = self.apply_compaction_regex(segment, &user_name, &chara_name, prefs.strip_tags);
        if text.trim().is_empty() {
            return Ok((false, 0));
        }
        let target = self.compaction_target(&prefs).await?;
        let mut job = SummaryJob {
            progress,
            engine: self,
            prefs: &prefs,
            target,
            user: &user_name,
            character: &chara_name,
            abort: abort_rx,
            usage: total_usage,
        };
        let increment = job.summarize(sys_prompt, &text).await?;
        let mut merged = merge_incremental_summary(old_summary, &increment);
        // 摘要过长会反复挤占新剧情。只提交最终结果，中间任何一段失败都保留原快照。
        let limit = (self.settings_snapshot().max_context_tokens / 4).clamp(1024, 8192) as i64;
        if self.count_tokens(&merged, &self.model()) > limit {
            merged = job.archive(&merged).await?;
            if self.count_tokens(&merged, &self.model()) > limit {
                return Err("合并后摘要仍超过可用空间，原摘要已保留，请手动精简后重试".into());
            }
        }
        if *job.abort.borrow() {
            return Err("压缩已取消".into());
        }
        let used_model = job.target.model;
        let count = crate::utils::blocking::park_worker(|| {
            if progress.is_some() || source.indexed {
                self.sessions.commit_story(
                    session_id,
                    source,
                    upto,
                    Some((&merged, &used_model)),
                    report,
                )
            } else {
                self.sessions
                    .commit_compaction(
                        session_id,
                        source.previous.as_ref(),
                        segment,
                        &merged,
                        &used_model,
                    )
                    .map(|_| 0)
            }
        })?;
        Ok((true, count))
    }

    /// 大总结归档（Summaryception 风格）：把已累积的多段小总结合并提炼成更紧凑的章节档案。
    pub async fn consolidate_compaction(
        &self,
        session_id: &str,
    ) -> Result<crate::services::session_service::CompactionRecord, String> {
        let Some(cur) = self.sessions.get_compaction_detail(session_id) else {
            return Err("当前会话尚无压缩摘要，无法执行大总结归档".into());
        };
        let prefs = crate::services::compaction_prefs::CompactionPrefs::try_load(
            &self.compaction_data_dir(),
        )?;
        let (user, character) = self.resolve_compaction_names(session_id);
        let (_abort, abort) = AbortFlag::new();
        let mut usage = TokenUsage::default();
        let target = self.compaction_target(&prefs).await?;
        let label = format!("{} (归档)", target.model);
        let result = SummaryJob {
            progress: None,
            engine: self,
            prefs: &prefs,
            target,
            user: &user,
            character: &character,
            abort,
            usage: &mut usage,
        }
        .archive(&cur.summary)
        .await;
        self.record_usage(session_id, &usage).await;
        let archived = result?;
        self.sessions
            .commit_compaction(session_id, Some(&cur), &[], &archived, &label)
    }

    /// 摘要生成专用调用:支持独立副 API 与模型覆盖;若思考模型耗尽预算返回空正文则翻倍重试一次。
    async fn generate_compaction_summary(
        &self,
        messages: &[LlmMessage],
        target: &SummaryTarget,
        abort: watch::Receiver<bool>,
    ) -> Result<(String, TokenUsage), String> {
        let conn = &target.conn;
        let measured = target.measure(self, messages);
        let max_tokens = target.first_output();
        let available = target
            .window
            .saturating_sub(target.padding())
            .saturating_sub(measured);
        if available < max_tokens {
            return Err("压缩输入超过副模型窗口，本轮已停止".into());
        }
        let run_once = |max_toks: u32, ab: watch::Receiver<bool>| {
            let c = conn.clone();
            let msgs = messages.to_vec();
            async move {
                let params = GenerationParams {
                    temperature: 0.3,
                    top_p: 1.0,
                    max_tokens: max_toks,
                    stop: None,
                    tools: Vec::new(),
                    max_tool_rounds: None,
                    tool_choice: crate::models::types::ToolChoice::Auto,
                    connection_id: None,
                    parallel_tool_calls: None,
                    response_format: None,
                    reasoning_effort: None,
                };
                let chunks = c
                    .generate(&msgs, params, ab)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut text = String::new();
                let mut usage = TokenUsage::default();
                for ch in chunks {
                    match ch {
                        LlmStreamChunk::Token(t) => text.push_str(&t),
                        LlmStreamChunk::Usage {
                            prompt_tokens,
                            completion_tokens,
                            total_tokens,
                            prompt_cache_hit_tokens,
                            prompt_cache_miss_tokens,
                            ..
                        } => {
                            usage.prompt_tokens += prompt_tokens;
                            usage.completion_tokens += completion_tokens;
                            usage.total_tokens += total_tokens;
                            usage.prompt_cache_hit_tokens += prompt_cache_hit_tokens;
                            usage.prompt_cache_miss_tokens += prompt_cache_miss_tokens;
                        }
                        _ => {}
                    }
                }
                Ok::<_, String>((text.trim().to_string(), usage))
            }
        };
        use crate::services::background_llm as bg;
        let (trimmed, mut usage) = run_once(max_tokens, abort.clone()).await?;
        if let Some(r) = bg::detect_upstream_refusal(&trimmed) {
            return Err(r.to_string());
        }
        let clean_first = bg::sanitize_background_output(&trimmed);
        if !clean_first.is_empty() || usage.completion_tokens <= 0 {
            return Ok((clean_first, usage));
        }
        let retry_max = available.min(COMPACTION_HEAL_MAX_TOKENS);
        if retry_max <= max_tokens || *abort.borrow() {
            return Err("副模型返回空摘要，当前窗口无法增加回复上限，原摘要已保留".into());
        }
        let (retry_text, retry_usage) = run_once(retry_max, abort).await?;
        add_usage(&mut usage, &retry_usage);
        if let Some(r) = bg::detect_upstream_refusal(&retry_text) {
            return Err(r.to_string());
        }
        Ok((bg::sanitize_background_output(&retry_text), usage))
    }

    fn apply_compaction_regex(
        &self,
        segment: &[MessageRecord],
        u: &str,
        c: &str,
        strip_tags: bool,
    ) -> String {
        let scripts = crate::services::background_llm::load_enabled_prompt_regex(
            self.regex_service.as_deref(),
        );
        if scripts.is_empty() {
            return compaction_user_text_named(segment, u, c, strip_tags);
        }
        let n = segment.len();
        let p: Vec<MessageRecord> = segment
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let mut m2 = m.clone();
                m2.content = crate::services::background_llm::apply_prompt_regex_for_background(
                    &m.role,
                    &m.content,
                    (n - 1 - i) as u32,
                    &scripts,
                    c,
                    u,
                );
                m2
            })
            .collect();
        compaction_user_text_named(&p, u, c, strip_tags)
    }

    fn build_compaction_msgs(&self, sys: &str, usr: &str, c: &str, u: &str) -> Vec<LlmMessage> {
        let sw = crate::services::background_llm::resolve_background_framing(
            &self.compaction_data_dir(),
            &self.prompt_inject,
            c,
            u,
        );
        crate::services::background_llm::build_background_sandwich(
            &sw,
            sys,
            usr,
            "仅输出精炼的纯文本剧情摘要，严禁输出思考标签、互动选项或对话续写。",
        )
    }

    /// auto 压缩决策(生成主流程内):mode=auto 且投影后历史 token 达到阈值时触发摘要。
    pub(super) async fn maybe_compact(
        &self,
        req: &super::AgentRunRequest,
        tx: &mpsc::Sender<SseEvent>,
        abort: &watch::Receiver<bool>,
        total_usage: &mut TokenUsage,
    ) -> Result<bool, String> {
        let (mode, threshold, max_context, keep_recent) = {
            let s = self.settings_snapshot();
            (
                s.compaction_mode.clone(),
                s.compaction_threshold,
                s.max_context_tokens,
                (s.compaction_keep_recent as usize).max(2),
            )
        };
        if mode != "auto" {
            return Ok(false);
        }
        let session_id = req.session_id.as_str();
        let source = self
            .read_compaction_source(session_id, req.regenerate_assistant_id)
            .await?;
        let projected = project_history(
            &source.history,
            source
                .previous
                .as_ref()
                .map(|r| (r.upto_message_id, r.summary.clone())),
        );
        if projected.tuples.len() <= keep_recent {
            return Ok(false);
        }
        let (tokens, window) = if matches!(req.mode.as_str(), "fast" | "deep") {
            // 用只读组装计入角色、预设、记忆和本轮输入。禁止先裁剪再判断水位。
            let mut probe = req.clone();
            probe.max_context_tokens = None;
            let prepared = self.prepare_outbound(&probe, None).await?;
            let output = req
                .outbound_override
                .as_ref()
                .and_then(|o| o.max_tokens)
                .unwrap_or(req.params.max_tokens);
            let window = super::messages::input_budget(max_context, output)?;
            let mut n = prepared.input_tokens;
            if let Some(ov) = &req.outbound_override {
                let msgs = ov.validate_and_convert()?;
                let mut ts = self.token_service.lock().unwrap_or_else(|e| e.into_inner());
                n = n.max(ts.count_message_tokens(&msgs, &prepared.model));
            }
            (n, window)
        } else {
            let mut ts = self.token_service.lock().unwrap_or_else(|e| e.into_inner());
            (
                count_projected_tokens(&projected, &mut ts, &self.model()),
                max_context,
            )
        };
        if !should_auto_compact(tokens, window, threshold) {
            return Ok(false);
        }
        let _ = tx
            .send(step_evt(
                "压缩历史中…",
                Some("正在把较早对话压成摘要,原文仍保留可恢复".to_string()),
                None,
                None,
            ))
            .await;
        self.compact_source(
            session_id,
            &source,
            keep_recent,
            abort.clone(),
            total_usage,
            None,
        )
        .await
        .map(|(done, _)| done)
    }
}

#[cfg(test)]
#[path = "compaction_tests.rs"]
mod tests;
