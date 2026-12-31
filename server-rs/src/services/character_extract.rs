//! 通用「从重型/多角色卡提取单人角色」服务。
//!
//! 解决中文酒馆/社区多角色 RPG 卡（单卡包含世界观、几十条数值/MVU规则与多名角色）难以直接拆出
//! 某一位干净单人角色用于单聊或跨卡群聊的痛点：
//! 1. `scan_character_candidates`：零 LLM 开销，确定性扫描角色卡内嵌 `character_book` 与卡面元数据，
//!    识别「人物角色」分区或独立人物条目，自动过滤 `[mvu_update]` / `[InitVar]` / 规则与数值条目；
//! 2. `build_extract_character_prompt`：仅汇总与目标人物相关的原文片段（自动剔除 MVU/状态栏/数值锁），
//!    让副 API 或当前模型蒸馏出一张干净、便携、无原卡死剧情绑定的标准 ST V2 单人角色卡。

use crate::models::types::CharacterRecord;
use crate::parsing::world_book::{character_book_entries, WorldEntry};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractCandidate {
    pub name: String,
    pub preview: String,
    pub source_entries: usize,
    pub char_len: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedCharacterSpec {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub personality: String,
    #[serde(default)]
    pub scenario: String,
    #[serde(default)]
    pub first_mes: String,
}

/// 判定是否为单卡专属的技术/RPG系统/变量/格式锁条目（拆单人与群聊世界书合并均应自动跳过）。
pub fn is_solo_rpg_system_entry(e: &WorldEntry) -> bool {
    let c = e.comment.trim();
    let lower = c.to_lowercase();
    if lower.contains("mvu")
        || lower.contains("initvar")
        || lower.contains("initialvariables")
        || lower.contains("statusplaceholder")
    {
        return true;
    }
    const SYS_KEYWORDS: &[&str] = &[
        "变量更新",
        "变量输出",
        "变量列表",
        "格式增强",
        "防掉格式",
        "状态栏",
        "数值体系",
        "划扣规则",
        "时间流逝规则",
        "动态平衡",
        "硬锁规则",
        "封口铁律",
        "防阈值剧透",
        "抗绝望",
        "请勿打开",
    ];
    SYS_KEYWORDS.iter().any(|kw| c.contains(kw))
}

fn is_section_divider(comment: &str, content_len: usize) -> bool {
    let t = comment.trim();
    content_len == 0
        || (t.starts_with("---") && t.ends_with("---"))
        || (t.starts_with("===") && t.ends_with("==="))
}

fn is_character_section_header(comment: &str) -> bool {
    let t = comment.trim();
    t.contains("人物") || t.contains("角色列表") || t.contains("出场角色") || t.contains("主要角色")
}

fn is_non_character_comment(comment: &str) -> bool {
    let t = comment.trim();
    if t.is_empty() {
        return true;
    }
    let lower = t.to_lowercase();
    if lower.contains("{{user}}")
        || lower.contains("<user>")
        || lower.contains("mvu")
        || lower.contains("initvar")
        || lower.contains("npc")
    {
        return true;
    }
    const NOISE: &[&str] = &[
        "世界观",
        "世界总览",
        "规则",
        "机制",
        "制度",
        "体系",
        "流程",
        "地图",
        "区域",
        "结局",
        "终局",
        "生存",
        "气候",
        "生态",
        "道具",
        "黑市",
        "战服",
        "文风",
        "指南",
        "铁律",
        "社会与文化",
        "强制纯爱",
        "全女世界",
        "玩家主权",
        "法则",
        "原则",
        "越狱",
        "离岛",
        "处刑",
        "调教",
        "受孕",
        "异种",
        "亲密",
        "堕落",
        "起名",
        "变量",
        "格式",
        "状态栏",
        "开场",
        "管理区",
        "特别管理",
        "守卫逻辑",
        "日常氛围",
        "番外",
        "配角登场",
        "出场契机",
    ];
    NOISE.iter().any(|kw| t.contains(kw))
}

/// 从世界书条目标题提取干净的候选角色名（剥除括号备注、`角色/xxx/衣柜` 等前后缀）。
fn clean_candidate_name(raw_comment: &str) -> Option<String> {
    let mut s = raw_comment.trim();
    if s.is_empty() {
        return None;
    }
    // 支持 `角色/星野梦见/衣柜` -> `星野梦见`
    if let Some(rest) = s
        .strip_prefix("角色/")
        .or_else(|| s.strip_prefix("人物/"))
        .or_else(|| s.strip_prefix("角色:"))
        .or_else(|| s.strip_prefix("角色："))
    {
        s = rest.split('/').next().unwrap_or(rest).trim();
    }
    // 剥离尾部括号备注，如 `星宫澪（按需）` / `苏天晴（想玩姐妹花就开启）`
    if let Some(idx) = s.find(['（', '(', '【', '[']) {
        let head = s[..idx].trim();
        if !head.is_empty() {
            s = head;
        }
    }
    // 剥离 `xxx线·...` 路线标题
    if s.contains('·') || s.contains("线") && s.chars().count() > 6 {
        return None;
    }
    let clean = s.trim_matches(['-', '=', ':', '：', ' ', '\t']);
    let len = clean.chars().count();
    if len == 0 || len > 16 {
        return None;
    }
    if is_non_character_comment(clean) {
        return None;
    }
    Some(clean.to_string())
}

fn preview_snippet(text: &str, max_chars: usize) -> String {
    let compact: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= max_chars {
        compact
    } else {
        let head: String = compact.chars().take(max_chars).collect();
        format!("{head}…")
    }
}

/// 确定性扫描一张角色卡内可提取的人物候选清单（零 LLM 调用，毫秒级返回）。
pub fn scan_character_candidates(ch: &CharacterRecord) -> Vec<ExtractCandidate> {
    let entries = ch
        .data_raw
        .as_ref()
        .map(character_book_entries)
        .unwrap_or_default();

    let mut in_char_section = false;
    let mut ranked: Vec<(u8, ExtractCandidate)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for e in &entries {
        let comment = e.comment.trim();
        if is_section_divider(comment, e.content.trim().len()) {
            in_char_section = is_character_section_header(comment);
            continue;
        }
        if is_solo_rpg_system_entry(e) {
            continue;
        }
        let has_char_prefix = comment.starts_with("角色/")
            || comment.starts_with("人物/")
            || comment.starts_with("角色:")
            || comment.starts_with("角色：");
        if !in_char_section && !has_char_prefix && is_non_character_comment(comment) {
            continue;
        }
        let Some(name) = clean_candidate_name(comment) else {
            continue;
        };
        if !seen.insert(name.clone()) {
            continue;
        }
        let priority = if in_char_section || has_char_prefix {
            0
        } else {
            1
        };
        ranked.push((
            priority,
            ExtractCandidate {
                name,
                preview: preview_snippet(&e.content, 64),
                source_entries: 1,
                char_len: e.content.chars().count(),
            },
        ));
    }

    // 若标题本身像具体人名（短且不含常见剧情书名后缀），且未出现在候选中，也作为兜底候选补入
    let card_name = if ch.chara_name.trim().is_empty() {
        ch.name.trim()
    } else {
        ch.chara_name.trim()
    };
    if !card_name.is_empty()
        && card_name.chars().count() <= 12
        && !seen.contains(card_name)
        && !is_non_character_comment(card_name)
    {
        ranked.push((
            2,
            ExtractCandidate {
                name: card_name.to_string(),
                preview: preview_snippet(&ch.description, 64),
                source_entries: 0,
                char_len: ch.description.chars().count(),
            },
        ));
    }

    ranked.sort_by_key(|(prio, _)| *prio);
    ranked.into_iter().map(|(_, c)| c).take(16).collect()
}

/// 收集与目标人物相关的卡面设定与世界书条目，构造「单人纯人设提取」提示词。
pub fn build_extract_character_prompt(ch: &CharacterRecord, target_name: &str) -> (String, String) {
    let target = target_name.trim();
    let target_lower = target.to_lowercase();
    let mut source_blocks = Vec::new();
    let mut budget_left: usize = 14_000;

    fn push_block(blocks: &mut Vec<String>, budget_left: &mut usize, title: &str, body: &str) {
        let trimmed = body.trim();
        if trimmed.is_empty() || *budget_left == 0 {
            return;
        }
        let take_chars = (*budget_left).min(4_500);
        let slice: String = trimmed.chars().take(take_chars).collect();
        *budget_left = budget_left.saturating_sub(slice.chars().count());
        blocks.push(format!("### {title}\n{slice}"));
    }

    if !ch.description.trim().is_empty() {
        push_block(
            &mut source_blocks,
            &mut budget_left,
            "原卡描述",
            &ch.description,
        );
    }
    if let Some(raw) = ch.data_raw.as_ref() {
        for (key, label) in [("personality", "原卡性格"), ("scenario", "原卡背景")] {
            if let Some(s) = raw
                .get(key)
                .or_else(|| raw.get("data").and_then(|d| d.get(key)))
                .and_then(|v| v.as_str())
            {
                push_block(&mut source_blocks, &mut budget_left, label, s);
            }
        }
        let entries = character_book_entries(raw);
        // 1) 优先塞入标题或关键词直接命中目标人物的世界书条目
        let mut matched_idx = HashSet::new();
        for (i, e) in entries.iter().enumerate() {
            if is_solo_rpg_system_entry(e) || e.content.trim().is_empty() {
                continue;
            }
            let title_hit = e.comment.to_lowercase().contains(&target_lower);
            let key_hit = e
                .keys
                .iter()
                .any(|k| k.to_lowercase().contains(&target_lower));
            if title_hit || key_hit {
                matched_idx.insert(i);
                push_block(
                    &mut source_blocks,
                    &mut budget_left,
                    &format!("世界书条目：{}", e.comment.trim()),
                    &e.content,
                );
            }
        }
        // 2) 其次补充正文提到目标人物的条目（跳过路线结局与 MVU 规则）
        for (i, e) in entries.iter().enumerate() {
            if matched_idx.contains(&i)
                || is_solo_rpg_system_entry(e)
                || e.content.trim().is_empty()
                || budget_left < 600
            {
                continue;
            }
            if e.content.to_lowercase().contains(&target_lower) {
                push_block(
                    &mut source_blocks,
                    &mut budget_left,
                    &format!("关联设定：{}", e.comment.trim()),
                    &e.content,
                );
            }
        }
    }

    let source_text = if source_blocks.is_empty() {
        format!(
            "（原卡「{}」正文极简，请结合角色名「{target}」补全清晰自然的人物设定）",
            ch.chara_name
        )
    } else {
        source_blocks.join("\n\n")
    };

    let sys = "你是专业的角色扮演卡片提纯编辑。请从给定的重型/多角色源卡片资料中，**仅提取指定这一位单人角色**的完整纯人设，制作成一张独立、干净、可放进任意世界观或群聊的通用单人角色卡。\
        硬性原则：\
        1. 忠实保留该角色的外貌、体型、穿搭、性格反差、说话语气/口癖、身份背景、核心能力与对玩家（{{user}}）的态度；\
        2. **彻底剥离**原卡里的 RPG 数值体系、MVU 变量更新指令、状态栏/代码格式锁、强制奴隶/积分/调教规则、原卡死剧情开局以及其它无关 NPC 的冗长设定；\
        3. 用 `{{user}}` 指代玩家，不要硬编码具体玩家网名；\
        4. 严格只输出一个 JSON 对象，不要附加任何解释或 Markdown 代码块以外的废话，格式如下：\
        {\"name\":\"角色真名\",\"description\":\"完整纯人设（外貌/身份/背景/能力/性格与关系，300~750字）\",\"personality\":\"简练性格标签与说话风格\",\"scenario\":\"通用日常定位（不绑死原卡剧情）\",\"first_mes\":\"自然通用的初次见面开场白（60~180字）\"}";

    let user = format!(
        "源角色卡名称：{}\n要提取的目标单人角色：{target}\n\n源卡片相关资料：\n{source_text}\n\n请只提取「{target}」的独立单人角色卡 JSON：",
        ch.chara_name
    );
    (sys.to_string(), user)
}

/// 解析模型返回的提取 JSON，缺失字段安全兜底。
pub fn parse_extracted_spec(
    raw: &str,
    fallback_name: &str,
) -> Result<ExtractedCharacterSpec, String> {
    let Some(obj) = crate::services::phone_sim_service::extract_json_object(raw) else {
        return Err("模型未返回有效 JSON 格式的角色设定，请重试".into());
    };
    let get_str = |key: &str| -> String {
        obj.get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };
    let name = {
        let n = get_str("name");
        if n.is_empty() {
            fallback_name.trim().to_string()
        } else {
            n.chars().take(32).collect()
        }
    };
    let description = get_str("description");
    if description.is_empty() {
        return Err("提取结果缺少角色 description 正文，请重试".into());
    }
    Ok(ExtractedCharacterSpec {
        name,
        description,
        personality: get_str("personality"),
        scenario: get_str("scenario"),
        first_mes: get_str("first_mes"),
    })
}

/// 组装干净的标准 SillyTavern V2 单人角色卡 JSON（无污染世界书、无状态栏脚本）。
pub fn build_clean_v2_card_json(spec: &ExtractedCharacterSpec, source_card_name: &str) -> Value {
    let notes = format!("由 MoriTavern 单人角色提取器提纯自「{source_card_name}」");
    json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "name": spec.name,
        "description": spec.description,
        "personality": spec.personality,
        "scenario": spec.scenario,
        "first_mes": spec.first_mes,
        "mes_example": "",
        "creator_notes": notes,
        "data": {
            "name": spec.name,
            "description": spec.description,
            "personality": spec.personality,
            "scenario": spec.scenario,
            "first_mes": spec.first_mes,
            "mes_example": "",
            "creator_notes": notes,
            "tags": ["extracted-single"],
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card_with_wb(name: &str, desc: &str, entries: Value) -> CharacterRecord {
        CharacterRecord {
            tags: vec![],
            id: "c-heavy".into(),
            name: name.into(),
            chara_name: name.into(),
            description: desc.into(),
            file_path: String::new(),
            avatar_path: None,
            data_raw: Some(json!({
                "name": name,
                "description": desc,
                "character_book": { "name": "book", "entries": entries }
            })),
            first_mes: None,
            alternate_greetings: None,
            regex_scripts: None,
            card_plugins: None,
            creator: None,
            character_version: None,
            creator_notes: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn scans_character_section_and_filters_mvu_and_world_rules() {
        let ch = card_with_wb(
            "魔法少女的星庇岛逃离计划",
            "孤岛管理区",
            json!([
                { "comment": "------世界观设定------", "content": "", "constant": true, "enabled": true },
                { "comment": "星庇特别管理区", "content": "世界观正文", "constant": true, "enabled": true },
                { "comment": "P点经济学与自动划扣规则", "content": "规则正文", "constant": true, "enabled": true },
                { "comment": "------人物角色------", "content": "", "constant": true, "enabled": true },
                { "comment": "{{user}}", "content": "玩家", "constant": true, "enabled": true },
                { "comment": "星宫澪", "content": "浅粉长发，温柔隐忍的魔法少女", "constant": true, "enabled": true },
                { "comment": "艾露（按需）", "content": "甜点店老板娘", "constant": false, "enabled": true },
                { "comment": "-----其他规则-----", "content": "", "constant": true, "enabled": true },
                { "comment": "[mvu_update]变量更新规则", "content": "3万字MVU规则", "constant": true, "enabled": true },
                { "comment": "角色/星野梦见/衣柜", "content": "常服与制服", "constant": false, "enabled": true }
            ]),
        );

        let cands = scan_character_candidates(&ch);
        let names: Vec<&str> = cands.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"星宫澪"), "names={names:?}");
        assert!(names.contains(&"艾露"), "names={names:?}");
        assert!(names.contains(&"星野梦见"), "names={names:?}");
        assert!(!names
            .iter()
            .any(|n| n.contains("mvu") || n.contains("规则") || n.contains("user")));

        let (sys, usr) = build_extract_character_prompt(&ch, "星宫澪");
        assert!(sys.contains("彻底剥离"));
        assert!(usr.contains("浅粉长发"));
        assert!(!usr.contains("3万字MVU规则"));
    }

    #[test]
    fn parses_extracted_spec_and_builds_clean_v2_json() {
        let raw = "```json\n{\"name\":\"星宫澪\",\"description\":\"浅粉长发，温柔体贴\",\"personality\":\"隐忍温柔\",\"scenario\":\"都市日常\",\"first_mes\":\"你醒啦？\"}\n```";
        let spec = parse_extracted_spec(raw, "星宫澪").unwrap();
        assert_eq!(spec.name, "星宫澪");
        let v2 = build_clean_v2_card_json(&spec, "魔法少女的星庇岛逃离计划");
        assert_eq!(v2["spec"], "chara_card_v2");
        assert_eq!(v2["data"]["name"], "星宫澪");
        assert!(v2.get("character_book").is_none());
    }
}
