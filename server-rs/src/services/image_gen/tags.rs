// 社区 3 大主流内联生图标签解析 + 历史上下文剥离 + 画风/角色 DNA (@角色名 / #服装) 拼装。
//
// 原生兼容：
//   1. <images>...</images>               （智绘姬 / 电影大师世界书）
//   2. image###正向|负向###                （Starlight 星光）
//   3. [ILLUST: 自然语言描述 | Danbooru]   （V.Canvas 双语负载）
//   4. 可选自定义正则（捕获组 1）
use regex::Regex;
use std::sync::OnceLock;

use super::config::{CharacterDnaEntry, ImageProviderKind, StylePreset, TagRulesConfig};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedInlineTag {
    pub kind: String,
    /// 自然语言描述（如 [ILLUST] 左半段）
    pub description: String,
    /// Danbooru Tags 或主提示词
    pub tags: String,
    /// 内联负向提示词（如 image###pos|neg### 的右半段）
    pub negative: String,
    /// 命中的原文片段
    pub raw_match: String,
}

impl ParsedInlineTag {
    /// 按目标引擎方言选取最合适的提示词主体
    pub fn resolve_prompt(&self, provider: &ImageProviderKind, dialect: &str) -> String {
        let want_tags = match dialect {
            "danbooru" => true,
            "natural" => false,
            _ => provider.prefers_danbooru_tags(),
        };
        if want_tags {
            if !self.tags.trim().is_empty() {
                self.tags.trim().to_string()
            } else {
                self.description.trim().to_string()
            }
        } else if !self.description.trim().is_empty() {
            self.description.trim().to_string()
        } else {
            self.tags.trim().to_string()
        }
    }
}

fn re_images() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<images>([\s\S]*?)</images>").ok())
        .as_ref()
}

fn re_starlight() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)image###([\s\S]*?)###").ok())
        .as_ref()
}

fn re_illust() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)\[ILLUST\s*:\s*([^\]]+)\]").ok())
        .as_ref()
}

/// 从单条消息正文提取全部命中的内联生图标签（按出现顺序去重）。
pub fn extract_inline_tags(text: &str, rules: &TagRulesConfig) -> Vec<ParsedInlineTag> {
    let mut hits: Vec<(usize, ParsedInlineTag)> = Vec::new();

    if rules.parse_images_tag {
        if let Some(re) = re_images() {
            for cap in re.captures_iter(text) {
                if let (Some(full), Some(inner)) = (cap.get(0), cap.get(1)) {
                    let body = inner.as_str().trim();
                    if !body.is_empty() {
                        let (pos, neg) = split_pipe_pair(body);
                        hits.push((
                            full.start(),
                            ParsedInlineTag {
                                kind: "images".to_string(),
                                description: pos.clone(),
                                tags: pos,
                                negative: neg,
                                raw_match: full.as_str().to_string(),
                            },
                        ));
                    }
                }
            }
        }
    }

    if rules.parse_starlight_tag {
        if let Some(re) = re_starlight() {
            for cap in re.captures_iter(text) {
                if let (Some(full), Some(inner)) = (cap.get(0), cap.get(1)) {
                    let body = inner.as_str().trim();
                    if !body.is_empty() {
                        let (pos, neg) = split_pipe_pair(body);
                        hits.push((
                            full.start(),
                            ParsedInlineTag {
                                kind: "starlight".to_string(),
                                description: pos.clone(),
                                tags: pos,
                                negative: neg,
                                raw_match: full.as_str().to_string(),
                            },
                        ));
                    }
                }
            }
        }
    }

    if rules.parse_illust_tag {
        if let Some(re) = re_illust() {
            for cap in re.captures_iter(text) {
                if let (Some(full), Some(inner)) = (cap.get(0), cap.get(1)) {
                    let body = inner.as_str().trim();
                    if !body.is_empty() {
                        let (desc, tags) = split_pipe_pair(body);
                        hits.push((
                            full.start(),
                            ParsedInlineTag {
                                kind: "illust".to_string(),
                                description: desc,
                                tags,
                                negative: String::new(),
                                raw_match: full.as_str().to_string(),
                            },
                        ));
                    }
                }
            }
        }
    }

    let custom = rules.custom_regex.trim();
    if !custom.is_empty() {
        if let Ok(re) = Regex::new(custom) {
            for cap in re.captures_iter(text) {
                if let Some(full) = cap.get(0) {
                    let inner = cap
                        .get(1)
                        .map(|m| m.as_str())
                        .unwrap_or(full.as_str())
                        .trim();
                    if !inner.is_empty() {
                        hits.push((
                            full.start(),
                            ParsedInlineTag {
                                kind: "custom".to_string(),
                                description: inner.to_string(),
                                tags: inner.to_string(),
                                negative: String::new(),
                                raw_match: full.as_str().to_string(),
                            },
                        ));
                    }
                }
            }
        }
    }

    hits.sort_by_key(|(pos, _)| *pos);
    hits.into_iter().map(|(_, t)| t).collect()
}

/// 在发送历史上下文给主 LLM 前剥离内联生图标签，避免浪费 Token 和诱导复读。
pub fn strip_image_tags_for_context(text: &str, rules: &TagRulesConfig) -> String {
    if !rules.strip_from_context {
        return text.to_string();
    }
    let mut out = text.to_string();
    if rules.parse_images_tag {
        if let Some(re) = re_images() {
            out = re.replace_all(&out, "").into_owned();
        }
    }
    if rules.parse_starlight_tag {
        if let Some(re) = re_starlight() {
            out = re.replace_all(&out, "").into_owned();
        }
    }
    if rules.parse_illust_tag {
        if let Some(re) = re_illust() {
            out = re.replace_all(&out, "").into_owned();
        }
    }
    let custom = rules.custom_regex.trim();
    if !custom.is_empty() {
        if let Ok(re) = Regex::new(custom) {
            out = re.replace_all(&out, "").into_owned();
        }
    }
    out.trim().to_string()
}

/// 展开 `@角色名` 与 `@角色名#服装` 宏，并叠加激活画风预设的前后缀与通用负向词。
pub fn compose_final_prompt(
    raw_prompt: &str,
    raw_negative: &str,
    style: Option<&StylePreset>,
    dna_list: &[CharacterDnaEntry],
    character_id: Option<&str>,
) -> (String, String) {
    let expanded = expand_character_dna(raw_prompt, dna_list, character_id);

    let mut pos_parts: Vec<String> = Vec::new();
    let mut neg_parts: Vec<String> = Vec::new();

    if let Some(st) = style {
        if !st.prefix.trim().is_empty() {
            pos_parts.push(st.prefix.trim().to_string());
        }
        if !expanded.trim().is_empty() {
            pos_parts.push(expanded.trim().to_string());
        }
        if !st.suffix.trim().is_empty() {
            pos_parts.push(st.suffix.trim().to_string());
        }
        if !st.negative.trim().is_empty() {
            neg_parts.push(st.negative.trim().to_string());
        }
    } else if !expanded.trim().is_empty() {
        pos_parts.push(expanded.trim().to_string());
    }

    if !raw_negative.trim().is_empty() {
        neg_parts.push(raw_negative.trim().to_string());
    }

    (pos_parts.join(", "), neg_parts.join(", "))
}

/// 替换提示词中的 `@角色名` 或 `@角色名#服装名` 为对应永久体征 + 服装标签。
pub fn expand_character_dna(
    prompt: &str,
    dna_list: &[CharacterDnaEntry],
    character_id: Option<&str>,
) -> String {
    if dna_list.is_empty() || !prompt.contains('@') {
        return prompt.to_string();
    }
    let mut out = prompt.to_string();
    for entry in dna_list {
        // 仅允许全局 DNA 或匹配当前角色卡的 DNA
        if !entry.character_id.is_empty() {
            if let Some(cid) = character_id {
                if entry.character_id != cid {
                    continue;
                }
            }
        }
        let mut names = vec![entry.name.as_str()];
        for alias in &entry.aliases {
            if !alias.trim().is_empty() {
                names.push(alias.as_str());
            }
        }
        for name in names {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                continue;
            }
            // 先匹配显式服装 @角色名#服装名
            for outfit in &entry.outfits {
                let token = format!("@{}#{}", trimmed, outfit.name.trim());
                if out.contains(&token) {
                    let replacement = join_dna_tags(&entry.permanent_tags, &outfit.tags);
                    out = out.replace(&token, &replacement);
                }
            }
            // 再匹配 @角色名（自动附加 active_outfit）
            let token = format!("@{trimmed}");
            if out.contains(&token) {
                let outfit_tags = entry
                    .outfits
                    .iter()
                    .find(|o| o.name == entry.active_outfit)
                    .or_else(|| entry.outfits.first())
                    .map(|o| o.tags.as_str())
                    .unwrap_or("");
                let replacement = join_dna_tags(&entry.permanent_tags, outfit_tags);
                out = out.replace(&token, &replacement);
            }
        }
    }
    out
}

fn join_dna_tags(permanent: &str, outfit: &str) -> String {
    match (permanent.trim(), outfit.trim()) {
        ("", "") => String::new(),
        (a, "") => a.to_string(),
        ("", b) => b.to_string(),
        (a, b) => format!("{a}, {b}"),
    }
}

fn split_pipe_pair(raw: &str) -> (String, String) {
    if let Some((left, right)) = raw.split_once('|') {
        (left.trim().to_string(), right.trim().to_string())
    } else {
        (raw.trim().to_string(), String::new())
    }
}

/// 生成供副 API 导演阅读的完整角色外貌 DNA 摘要（自动跳过空条，保留 600 字完整体征与服装标签）。
pub fn summarize_dna_for_director(dna: &[CharacterDnaEntry], char_id: Option<&str>) -> String {
    let mut lines = Vec::new();
    for d in dna {
        if !d.character_id.is_empty() {
            if let Some(cid) = char_id {
                if d.character_id != cid {
                    continue;
                }
            }
        }
        let perm = d.permanent_tags.trim();
        let valid_outfits: Vec<&super::config::CharacterOutfit> = d
            .outfits
            .iter()
            .filter(|o| !o.name.trim().is_empty() && !o.tags.trim().is_empty())
            .collect();
        if perm.is_empty() && valid_outfits.is_empty() {
            continue;
        }
        let mut entry = format!("- @{}", d.name.trim());
        if !perm.is_empty() {
            let perm_clip: String = perm.chars().take(600).collect();
            entry.push_str(&format!(": {perm_clip}"));
        }
        if !valid_outfits.is_empty() {
            let outfit_desc: Vec<String> = valid_outfits
                .iter()
                .take(4)
                .map(|o| {
                    let tags_clip: String = o.tags.trim().chars().take(240).collect();
                    format!("{}({})", o.name.trim(), tags_clip)
                })
                .collect();
            entry.push_str(&format!(" | outfits: {}", outfit_desc.join("; ")));
        }
        lines.push(entry);
    }
    lines.join("\n")
}
