//! 会话压缩高级偏好配置与文本清洗（落盘至 `DATA_DIR/compaction_prefs.json`）。
//!
//! 独立于核心 `settings.json`，用于承载社区高阶压缩能力：
//! - 独立副 API（connection_id + model_override），避免用昂贵主模型做压缩；
//! - 自定义小总结 / 大总结提示词；
//! - 角色扮演模式保护（默认禁用破坏性 snip 字节截断，防长文正文被静默替换成占位符）；
//! - 送入总结模型前的脏标签清洗（`<think>` / `<details>` / 生图标签 / HTML 卡片）。

use crate::utils::fs_atomic::write_atomic;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

pub const COMPACTION_PREFS_FILE: &str = "compaction_prefs.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionPrefs {
    /// 副 API 连接 ID（空串表示跟随当前主连接）
    #[serde(default)]
    pub connection_id: String,
    /// 副模型名称覆盖（空串表示沿用所选连接的默认模型）
    #[serde(default)]
    pub model_override: String,
    /// 副模型独立上下文窗口，0 表示沿用主窗口。
    #[serde(default)]
    pub context_window: u32,
    /// 自定义小总结提示词（空串表示使用内置默认提示词）
    #[serde(default)]
    pub custom_prompt: String,
    /// 自定义大总结（章节归档）提示词（空串表示使用内置归档提示词）
    #[serde(default)]
    pub consolidate_prompt: String,
    /// 角色扮演模式禁用破坏性 snip 字节裁剪（默认 true，防止正常长文被抹成占位符）
    #[serde(default = "default_true")]
    pub disable_rp_snip: bool,
    /// 压缩前自动剥离思考标签/生图标签/状态栏 HTML（默认 true）
    #[serde(default = "default_true")]
    pub strip_tags: bool,
    /// 累积多少段小总结后在面板提示执行「大总结归档」（默认 6，0 = 不提示）
    #[serde(default = "default_consolidate_segments")]
    pub auto_consolidate_segments: u32,
}

fn default_true() -> bool {
    true
}

fn default_consolidate_segments() -> u32 {
    6
}

impl Default for CompactionPrefs {
    fn default() -> Self {
        Self {
            connection_id: String::new(),
            model_override: String::new(),
            context_window: 0,
            custom_prompt: String::new(),
            consolidate_prompt: String::new(),
            disable_rp_snip: true,
            strip_tags: true,
            auto_consolidate_segments: default_consolidate_segments(),
        }
    }
}

impl CompactionPrefs {
    pub fn load(data_dir: &Path) -> Self {
        Self::try_load(data_dir).unwrap_or_default()
    }

    pub(crate) fn try_load(data_dir: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(data_dir.join(COMPACTION_PREFS_FILE)) {
            Ok(raw) => {
                let prefs: Self = serde_json::from_str(&raw)
                    .map_err(|_| "压缩配置损坏，请重新保存配置".to_string())?;
                prefs.check_window()?;
                Ok(prefs)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("无法读取压缩配置，请检查文件权限".into()),
        }
    }

    pub(crate) fn check_window(&self) -> Result<(), String> {
        if self.context_window != 0 && !(4096..=2_097_152).contains(&self.context_window) {
            return Err("压缩窗口应为 4096 到 2097152，填 0 沿用主窗口".into());
        }
        Ok(())
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        self.check_window()?;
        let mut clean = self.clone();
        clean.connection_id = clean.connection_id.trim().to_string();
        clean.model_override = clean.model_override.trim().to_string();
        clean.custom_prompt = clean.custom_prompt.trim().to_string();
        clean.consolidate_prompt = clean.consolidate_prompt.trim().to_string();
        clean.auto_consolidate_segments = clean.auto_consolidate_segments.min(50);
        let text = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
        write_atomic(&data_dir.join(COMPACTION_PREFS_FILE), text.as_bytes())
            .map_err(|e| format!("保存压缩配置失败: {e}"))
    }
}

/// 内置「大总结归档」提示词（Summaryception 分层归档思想）：
/// 将多段累积的小总结进一步提炼为更紧凑的编年体章节档案，去掉已完结琐事、保留核心因果与最新状态。
pub fn default_consolidate_prompt() -> &'static str {
    "你是长篇角色扮演剧情的章节归档编辑。下方是此前多轮累积的阶段性小总结，可能存在重复或已过时的临时细节。\
     请将其合并提炼成一份结构清晰、篇幅缩减 40%~60% 的「阶段大总结」，供后续对话长期记忆使用：\
     1. 必须保留：所有重要角色及当前关系/立场变化、决定性的剧情转折与因果、当前所在地点与时间线、尚未解决的伏笔/约定/伤势/关键物品。\
     2. 合并删减：合并重复提及的日常琐事，略去已完全解决且不再影响后续的过渡细节；但最近一段的关键语境保留更细的颗粒度。\
     3. 格式要求：使用第三人称平实叙述，按时间推进分段（不要使用花哨标题或评论、不要输出「整理如下」等元文本），只输出归档后的摘要正文。"
}

/// 统计摘要内包含的小总结段数（按空行分段）。
pub fn count_summary_segments(summary: &str) -> usize {
    summary
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .count()
}

/// 摘要和旧文回查都不得把隐藏或私密消息当成公开剧情。
pub(crate) fn is_public_history(extra: &serde_json::Value) -> bool {
    if extra.is_null() {
        return true;
    }
    let Some(fields) = extra.as_object() else {
        return false;
    };
    let restricted = ["hidden", "is_hidden", "private", "is_private", "whisper_to"]
        .iter()
        .any(|key| fields.get(*key).is_some_and(|v| !v.is_null() && v != false));
    !restricted
        && fields
            .get("visibility")
            .is_none_or(|v| v.is_null() || v == false || v == "public")
}

/// 清洗送入摘要模型的单条消息正文：剥离思考链、折叠块、生图标记与内联样式/脚本，
/// 避免把无关的 HTML 卡片与 CoT 噪音烧掉总结 Token 或带偏摘要。
pub fn clean_message_for_compaction(raw: &str) -> String {
    let cleaned = filtered_message(raw);
    if cleaned.is_empty() {
        raw.trim().to_string()
    } else {
        cleaned
    }
}

/// 摘要专用。全部被过滤时也不能把原文重新送给副模型。
pub(crate) fn filtered_message(raw: &str) -> String {
    static RE_BLOCKS: OnceLock<Vec<Regex>> = OnceLock::new();
    let regexes = RE_BLOCKS.get_or_init(|| {
        vec![
            Regex::new(r"(?is)<think(?:ing)?>.*?</think(?:ing)?>")
                .unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)<thought>.*?</thought>")
                .unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)<details[^>]*>.*?</details>")
                .unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)<style[^>]*>.*?</style>")
                .unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)<script[^>]*>.*?</script>")
                .unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)<images>.*?</images>")
                .unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)image###.*?###").unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)\[ILLUST:[^\]]*\]").unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)<UpdateVariable>.*?</UpdateVariable>")
                .unwrap_or_else(|_| unreachable!("static regex")),
            Regex::new(r"(?is)<status_bar[^>]*>.*?</status_bar>")
                .unwrap_or_else(|_| unreachable!("static regex")),
        ]
    });

    let mut out = raw.to_string();
    for re in regexes {
        out = re.replace_all(&out, " ").into_owned();
    }
    // 折叠连续空行，保留自然段结构
    static RE_BLANKS: OnceLock<Regex> = OnceLock::new();
    let re_blanks = RE_BLANKS
        .get_or_init(|| Regex::new(r"\n{3,}").unwrap_or_else(|_| unreachable!("static regex")));
    re_blanks.replace_all(out.trim(), "\n\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    #[test]
    fn clean_message_strips_think_and_illust_tags_but_keeps_story() {
        let raw = "<think>内部推演123</think>\n千夏轻轻推开门，看见桌上留着一张字条。\n<images><prompt>1girl</prompt></images>\n[ILLUST:sunset]\n“你终于回来了。”";
        let cleaned = clean_message_for_compaction(raw);
        assert!(!cleaned.contains("内部推演"));
        assert!(!cleaned.contains("1girl"));
        assert!(!cleaned.contains("ILLUST"));
        assert!(cleaned.contains("千夏轻轻推开门"));
        assert!(cleaned.contains("你终于回来了"));
    }

    #[test]
    fn prefs_roundtrip_and_defaults() {
        let dir = TempDataDir::new("compaction-prefs");
        let def = CompactionPrefs::load(dir.path());
        assert!(def.disable_rp_snip);
        assert!(def.strip_tags);
        assert_eq!(def.auto_consolidate_segments, 6);

        let mut custom = def;
        custom.connection_id = "conn-fast".into();
        custom.model_override = "gemini-2.5-flash".into();
        custom.custom_prompt = "按时间线总结".into();
        custom.save(dir.path()).unwrap();

        let reloaded = CompactionPrefs::load(dir.path());
        assert_eq!(reloaded.connection_id, "conn-fast");
        assert_eq!(reloaded.model_override, "gemini-2.5-flash");
        assert_eq!(reloaded.custom_prompt, "按时间线总结");
    }

    #[test]
    fn counts_summary_segments_accurately() {
        assert_eq!(count_summary_segments(""), 0);
        assert_eq!(
            count_summary_segments("第一段\n\n第二段\n\n  \n\n第三段"),
            3
        );
    }
}
