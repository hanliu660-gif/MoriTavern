// 结构化记忆表格服务（Phase 3.1）：
// - 内置 4 张开箱即用默认表（人物与关系 / 当前服装与外貌 / 重要物品与地点 / 关键事件线）
// - 会话表数据随楼层快照存于 `message.extra.memory_table_snapshot`（删楼层/重生成/分叉天然回滚，零串线）
// - 仅注入非空行至系统提示词，并可将「当前服装与外貌」等标记表自动联动至生图副 API
// - 支持副 API 增量 Delta JSON 补丁更新，低 token 且容错强
use crate::models::types::MessageRecord;
use crate::services::prompt_kit::untrusted_boundary;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const FILE_NAME: &str = "memory_tables.json";
pub const SNAPSHOT_EXTRA_KEY: &str = "memory_table_snapshot";
const MAX_TABLES: usize = 12;
const MAX_COLUMNS: usize = 10;
const MAX_ROWS_PER_TABLE: usize = 60;
const MAX_CELL_CHARS: usize = 240;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryTableColumn {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryTableSchema {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub inject_to_prompt: bool,
    #[serde(default)]
    pub inject_to_image: bool,
    #[serde(default)]
    pub columns: Vec<MemoryTableColumn>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryTableConfig {
    /// 主开关：开启后将非空记忆表注入对话上下文（默认关闭，零无感注入）
    #[serde(default)]
    pub enabled: bool,
    /// 每次助手回复后自动调用副 API 异步增量更新（需先开启 enabled）
    #[serde(default)]
    pub auto_update: bool,
    /// 复用连接池中的副 API 连接 ID（空串 = 使用当前激活聊天连接）
    #[serde(default)]
    pub connection_id: String,
    /// 可选覆盖模型名（空串 = 沿用连接默认模型）
    #[serde(default)]
    pub model_override: String,
    /// 注入系统提示词时的标题
    #[serde(default = "default_heading")]
    pub inject_heading: String,
    /// 自定义抽取补充规则（空串时使用内置默认规则）
    #[serde(default)]
    pub custom_extract_prompt: String,
    #[serde(default = "default_tables")]
    pub tables: Vec<MemoryTableSchema>,
}

/// 楼层快照：table_id -> 二维单元格数组（每行长度对齐 schema.columns）
pub type MemoryTableSnapshot = HashMap<String, Vec<Vec<String>>>;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ResolvedSessionSnapshot {
    pub snapshot: MemoryTableSnapshot,
    pub source_message_id: Option<i64>,
    pub floor_index: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
struct DeltaEnvelope {
    #[serde(default)]
    ops: Vec<DeltaOp>,
}

#[derive(Debug, Clone, Deserialize)]
struct DeltaOp {
    table_id: String,
    #[serde(default = "default_upsert")]
    op: String,
    #[serde(default)]
    key_col: usize,
    #[serde(default)]
    row: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_upsert() -> String {
    "upsert".to_string()
}

fn default_heading() -> String {
    "【当前剧情结构化记忆表】".to_string()
}

pub fn default_tables() -> Vec<MemoryTableSchema> {
    vec![
        MemoryTableSchema {
            id: "characters_rel".to_string(),
            name: "人物与关系".to_string(),
            description: "追踪登场角色、身份、好感度/关系及当前情绪状态".to_string(),
            enabled: true,
            inject_to_prompt: true,
            inject_to_image: false,
            columns: vec![
                MemoryTableColumn {
                    key: "name".into(),
                    label: "人物".into(),
                },
                MemoryTableColumn {
                    key: "role".into(),
                    label: "身份".into(),
                },
                MemoryTableColumn {
                    key: "relation".into(),
                    label: "关系/态度".into(),
                },
                MemoryTableColumn {
                    key: "status".into(),
                    label: "当前状态".into(),
                },
            ],
        },
        MemoryTableSchema {
            id: "outfit_appearance".to_string(),
            name: "当前服装与外貌".to_string(),
            description: "追踪角色当前衣着、发型配饰与外貌变化（自动联动生图防穿帮）".to_string(),
            enabled: true,
            inject_to_prompt: true,
            inject_to_image: true,
            columns: vec![
                MemoryTableColumn {
                    key: "name".into(),
                    label: "人物".into(),
                },
                MemoryTableColumn {
                    key: "outfit".into(),
                    label: "当前着装".into(),
                },
                MemoryTableColumn {
                    key: "accessories".into(),
                    label: "发型/配饰".into(),
                },
                MemoryTableColumn {
                    key: "detail".into(),
                    label: "外貌/状态细节".into(),
                },
            ],
        },
        MemoryTableSchema {
            id: "items_locations".to_string(),
            name: "重要物品与地点".to_string(),
            description: "记录关键道具归属、当前场景地点与环境线索".to_string(),
            enabled: true,
            inject_to_prompt: true,
            inject_to_image: false,
            columns: vec![
                MemoryTableColumn {
                    key: "name".into(),
                    label: "名称".into(),
                },
                MemoryTableColumn {
                    key: "kind".into(),
                    label: "类型".into(),
                },
                MemoryTableColumn {
                    key: "holder".into(),
                    label: "归属/位置".into(),
                },
                MemoryTableColumn {
                    key: "note".into(),
                    label: "备注".into(),
                },
            ],
        },
        MemoryTableSchema {
            id: "event_timeline".to_string(),
            name: "关键事件线".to_string(),
            description: "按顺序沉淀已发生的重要剧情节点、约定与伏笔".to_string(),
            enabled: true,
            inject_to_prompt: true,
            inject_to_image: false,
            columns: vec![
                MemoryTableColumn {
                    key: "time".into(),
                    label: "时间/阶段".into(),
                },
                MemoryTableColumn {
                    key: "place".into(),
                    label: "地点".into(),
                },
                MemoryTableColumn {
                    key: "summary".into(),
                    label: "事件摘要".into(),
                },
                MemoryTableColumn {
                    key: "impact".into(),
                    label: "影响/伏笔".into(),
                },
            ],
        },
    ]
}

impl Default for MemoryTableConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_update: false,
            connection_id: String::new(),
            model_override: String::new(),
            inject_heading: default_heading(),
            custom_extract_prompt: String::new(),
            tables: default_tables(),
        }
    }
}

fn sanitize_cell(raw: &str) -> String {
    raw.replace(['\r', '\n', '|'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_CELL_CHARS)
        .collect()
}

fn sanitize_config(mut cfg: MemoryTableConfig) -> MemoryTableConfig {
    cfg.connection_id = cfg.connection_id.trim().to_string();
    cfg.model_override = cfg.model_override.trim().to_string();
    cfg.custom_extract_prompt = cfg
        .custom_extract_prompt
        .trim()
        .chars()
        .take(1200)
        .collect();
    let heading = cfg.inject_heading.trim().to_string();
    cfg.inject_heading = if heading.is_empty() {
        default_heading()
    } else {
        heading.chars().take(64).collect()
    };
    if cfg.tables.is_empty() {
        cfg.tables = default_tables();
    }
    let mut seen = std::collections::HashSet::new();
    let mut clean_tables = Vec::new();
    for (idx, mut t) in cfg.tables.into_iter().take(MAX_TABLES).enumerate() {
        let id = t.id.trim().to_string();
        let id = if id.is_empty() || !seen.insert(id.clone()) {
            format!("table_{}", idx + 1)
        } else {
            id
        };
        t.id = id;
        t.name = t.name.trim().chars().take(40).collect();
        if t.name.is_empty() {
            t.name = format!("自定义表 {}", idx + 1);
        }
        t.description = t.description.trim().chars().take(160).collect();
        let mut clean_cols = Vec::new();
        for (cidx, mut col) in t.columns.into_iter().take(MAX_COLUMNS).enumerate() {
            col.label = col.label.trim().chars().take(24).collect();
            if col.label.is_empty() {
                continue;
            }
            col.key = col.key.trim().to_string();
            if col.key.is_empty() {
                col.key = format!("col_{}", cidx + 1);
            }
            clean_cols.push(col);
        }
        if clean_cols.is_empty() {
            clean_cols.push(MemoryTableColumn {
                key: "col_1".into(),
                label: "名称".into(),
            });
            clean_cols.push(MemoryTableColumn {
                key: "col_2".into(),
                label: "内容".into(),
            });
        }
        t.columns = clean_cols;
        clean_tables.push(t);
    }
    cfg.tables = clean_tables;
    cfg
}

pub fn sanitize_snapshot(
    cfg: &MemoryTableConfig,
    raw: &MemoryTableSnapshot,
) -> MemoryTableSnapshot {
    let mut out = MemoryTableSnapshot::new();
    for table in &cfg.tables {
        let col_len = table.columns.len();
        if col_len == 0 {
            continue;
        }
        let Some(rows) = raw.get(&table.id) else {
            continue;
        };
        let mut clean_rows = Vec::new();
        for row in rows.iter().take(MAX_ROWS_PER_TABLE) {
            let mut normalized = Vec::with_capacity(col_len);
            for i in 0..col_len {
                normalized.push(sanitize_cell(row.get(i).map(|s| s.as_str()).unwrap_or("")));
            }
            if normalized.iter().any(|cell| !cell.is_empty()) {
                clean_rows.push(normalized);
            }
        }
        if !clean_rows.is_empty() {
            out.insert(table.id.clone(), clean_rows);
        }
    }
    out
}

/// 从会话消息列表中解析截至指定楼层（默认末尾）的最新记忆表快照。
/// 因为快照直接存在 `message.extra.memory_table_snapshot` 上，
/// 删除楼层、重生成、创建分支会自动回滚到对应楼层的快照。
pub fn resolve_session_snapshot(
    messages: &[MessageRecord],
    up_to_message_id: Option<i64>,
) -> ResolvedSessionSnapshot {
    for (idx, msg) in messages.iter().enumerate().rev() {
        if let Some(limit_id) = up_to_message_id {
            if msg.id > limit_id {
                continue;
            }
        }
        if let Some(val) = msg.extra.get(SNAPSHOT_EXTRA_KEY) {
            if let Ok(snap) = serde_json::from_value::<MemoryTableSnapshot>(val.clone()) {
                return ResolvedSessionSnapshot {
                    snapshot: snap,
                    source_message_id: Some(msg.id),
                    floor_index: Some(idx + 1),
                };
            }
        }
    }
    ResolvedSessionSnapshot::default()
}

/// 组装系统提示词注入块（未启用或所有启用表均无非空行时返回 None，零冗余注入）。
pub fn format_prompt_block(
    cfg: &MemoryTableConfig,
    snapshot: &MemoryTableSnapshot,
) -> Option<String> {
    if !cfg.enabled {
        return None;
    }
    let mut sections = Vec::new();
    for table in &cfg.tables {
        if !table.enabled || !table.inject_to_prompt || table.columns.is_empty() {
            continue;
        }
        let Some(rows) = snapshot.get(&table.id) else {
            continue;
        };
        let non_empty: Vec<&Vec<String>> = rows
            .iter()
            .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
            .collect();
        if non_empty.is_empty() {
            continue;
        }
        let header = table
            .columns
            .iter()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        let sep = table
            .columns
            .iter()
            .map(|_| "---")
            .collect::<Vec<_>>()
            .join(" | ");
        let mut lines = vec![
            format!("### {}", table.name),
            format!("| {header} |"),
            format!("| {sep} |"),
        ];
        for row in non_empty {
            let cells = (0..table.columns.len())
                .map(|i| sanitize_cell(row.get(i).map(|s| s.as_str()).unwrap_or("")))
                .collect::<Vec<_>>()
                .join(" | ");
            lines.push(format!("| {cells} |"));
        }
        sections.push(lines.join("\n"));
    }
    if sections.is_empty() {
        return None;
    }
    let body = format!("{}\n{}", cfg.inject_heading, sections.join("\n\n"));
    Some(untrusted_boundary("memory_tables", &body))
}

/// 组装生图副 API 联动摘要（仅提取 `inject_to_image == true` 且有非空行的表，例如当前服装与外貌）。
pub fn format_image_context(
    cfg: &MemoryTableConfig,
    snapshot: &MemoryTableSnapshot,
) -> Option<String> {
    if !cfg.enabled {
        return None;
    }
    let mut lines = Vec::new();
    for table in &cfg.tables {
        if !table.enabled || !table.inject_to_image || table.columns.is_empty() {
            continue;
        }
        let Some(rows) = snapshot.get(&table.id) else {
            continue;
        };
        for row in rows {
            if !row.iter().any(|c| !c.trim().is_empty()) {
                continue;
            }
            let pairs: Vec<String> = table
                .columns
                .iter()
                .enumerate()
                .filter_map(|(i, col)| {
                    let val = sanitize_cell(row.get(i).map(|s| s.as_str()).unwrap_or(""));
                    if val.is_empty() {
                        None
                    } else {
                        Some(format!("{}={}", col.label, val))
                    }
                })
                .collect();
            if !pairs.is_empty() {
                lines.push(format!("[{}] {}", table.name, pairs.join("；")));
            }
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(format!(
            "【当前记忆表服装/状态实时同步】\n{}",
            lines.join("\n")
        ))
    }
}

/// 生成给副 API 的增量表格抽取提示词（低 token JSON delta 协议）。
pub fn build_delta_prompt(
    cfg: &MemoryTableConfig,
    current: &MemoryTableSnapshot,
    recent_turns: &[(String, String)],
) -> (String, String) {
    let schema_desc: Vec<Value> = cfg
        .tables
        .iter()
        .filter(|t| t.enabled)
        .map(|t| {
            json!({
                "table_id": t.id,
                "name": t.name,
                "description": t.description,
                "columns": t.columns.iter().map(|c| &c.label).collect::<Vec<_>>(),
            })
        })
        .collect();

    let mut system = "你是角色扮演长剧状态记录员。请根据最新剧情，只输出需要新增、修改或删除的表格增量补丁，严格输出单个 JSON 对象，不要输出解释或多余文本。\n\
输出格式：\n\
{\"ops\":[{\"table_id\":\"表ID\",\"op\":\"upsert\",\"key_col\":0,\"row\":[\"列1\",\"列2\",...]}]}\n\
规则：\n\
1. 仅记录剧情中明确出现或发生变化的事实（人物关系、换装/外貌变化、重要物品归属、关键事件），禁止臆造。\n\
2. op 可选 \"upsert\"（按 key_col 主键列更新已有行或追加新行）或 \"delete\"（按 key_col 匹配值删除已失效行）。\n\
3. 若本轮无任何状态变化，返回 {\"ops\":[]}。\n\
4. 每个单元格简明扼要（不超过 40 字）。"
        .to_string();
    if !cfg.custom_extract_prompt.trim().is_empty() {
        system.push_str("\n\n用户补充抽取规则：\n");
        system.push_str(cfg.custom_extract_prompt.trim());
    }

    let turns_text = recent_turns
        .iter()
        .map(|(role, content)| {
            let trimmed: String = content.chars().take(1800).collect();
            format!("[{role}]\n{trimmed}")
        })
        .collect::<Vec<_>>()
        .join("\n\n");

    let user = format!(
        "## 表结构定义\n{}\n\n## 当前表格快照\n{}\n\n## 最新剧情片段\n{}",
        serde_json::to_string(&schema_desc).unwrap_or_else(|_| "[]".into()),
        serde_json::to_string(current).unwrap_or_else(|_| "{}".into()),
        turns_text
    );

    (system, user)
}

/// 从 LLM 原始输出中容错提取 JSON 并应用增量补丁到旧快照。
pub fn parse_and_apply_delta(
    cfg: &MemoryTableConfig,
    base: &MemoryTableSnapshot,
    raw_llm_output: &str,
) -> Result<(MemoryTableSnapshot, usize), String> {
    let json_text = extract_json_object(raw_llm_output)
        .ok_or_else(|| "副 API 未返回合法 JSON 补丁".to_string())?;
    let env: DeltaEnvelope =
        serde_json::from_str(&json_text).map_err(|e| format!("解析增量补丁 JSON 失败：{e}"))?;

    let mut next = sanitize_snapshot(cfg, base);
    let mut applied = 0usize;

    for op in env.ops {
        let Some(schema) = cfg.tables.iter().find(|t| t.enabled && t.id == op.table_id) else {
            continue;
        };
        let col_len = schema.columns.len();
        if col_len == 0 {
            continue;
        }
        let key_col = op.key_col.min(col_len - 1);
        let mut norm_row = Vec::with_capacity(col_len);
        for i in 0..col_len {
            norm_row.push(sanitize_cell(
                op.row.get(i).map(|s| s.as_str()).unwrap_or(""),
            ));
        }
        let key_val = norm_row.get(key_col).cloned().unwrap_or_default();
        if key_val.is_empty() && norm_row.iter().all(|c| c.is_empty()) {
            continue;
        }

        let rows = next.entry(schema.id.clone()).or_default();
        if op.op.eq_ignore_ascii_case("delete") {
            let before = rows.len();
            rows.retain(|r| {
                !r.get(key_col)
                    .map(|v| v.eq_ignore_ascii_case(&key_val))
                    .unwrap_or(false)
            });
            if rows.len() != before {
                applied += 1;
            }
        } else {
            if !key_val.is_empty() {
                if let Some(existing) = rows.iter_mut().find(|r| {
                    r.get(key_col)
                        .map(|v| v.eq_ignore_ascii_case(&key_val))
                        .unwrap_or(false)
                }) {
                    for (i, cell) in norm_row.into_iter().enumerate() {
                        if !cell.is_empty() {
                            if let Some(slot) = existing.get_mut(i) {
                                *slot = cell;
                            }
                        }
                    }
                    applied += 1;
                    continue;
                }
            }
            if rows.len() < MAX_ROWS_PER_TABLE {
                rows.push(norm_row);
                applied += 1;
            }
        }
    }

    Ok((sanitize_snapshot(cfg, &next), applied))
}

fn extract_json_object(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return Some(trimmed.to_string());
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end > start {
        Some(trimmed[start..=end].to_string())
    } else {
        None
    }
}

pub struct MemoryTableService {
    path: PathBuf,
    config: MemoryTableConfig,
}

impl MemoryTableService {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let config = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<MemoryTableConfig>(&s).ok())
            .map(sanitize_config)
            .unwrap_or_default();
        Self { path, config }
    }

    pub fn reload(&mut self) {
        if let Ok(raw) = fs::read_to_string(&self.path) {
            if let Ok(parsed) = serde_json::from_str::<MemoryTableConfig>(&raw) {
                self.config = sanitize_config(parsed);
            }
        }
    }

    pub fn get(&self) -> MemoryTableConfig {
        self.config.clone()
    }

    pub fn update(&mut self, incoming: MemoryTableConfig) -> Result<MemoryTableConfig, String> {
        let clean = sanitize_config(incoming);
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        let body = serde_json::to_string_pretty(&clean).map_err(|e| format!("序列化失败: {e}"))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| format!("写入临时文件失败: {e}"))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("保存配置失败: {e}"))?;
        self.config = clean.clone();
        Ok(clean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(id: i64, role: &str, extra: Value) -> MessageRecord {
        MessageRecord {
            id,
            session_id: "s1".into(),
            role: role.into(),
            content: "hi".into(),
            extra,
            created_at: "2026-12-05T00:00:00Z".into(),
        }
    }

    #[test]
    fn default_has_four_tables_and_disabled_injection_by_default() {
        let cfg = MemoryTableConfig::default();
        assert!(!cfg.enabled);
        assert_eq!(cfg.tables.len(), 4);
        assert!(cfg
            .tables
            .iter()
            .any(|t| t.id == "outfit_appearance" && t.inject_to_image));
        let mut snap = MemoryTableSnapshot::new();
        snap.insert(
            "outfit_appearance".into(),
            vec![vec![
                "矢车菊".into(),
                "浅杏色开衫".into(),
                "蓝发卡".into(),
                "".into(),
            ]],
        );
        assert!(format_prompt_block(&cfg, &snap).is_none());
        assert!(format_image_context(&cfg, &snap).is_none());
    }

    #[test]
    fn floor_snapshot_rolls_back_automatically_when_tail_messages_removed() {
        let mut s1 = MemoryTableSnapshot::new();
        s1.insert(
            "outfit_appearance".into(),
            vec![vec!["矢车菊".into(), "校服".into(), "".into(), "".into()]],
        );
        let mut s2 = MemoryTableSnapshot::new();
        s2.insert(
            "outfit_appearance".into(),
            vec![vec!["矢车菊".into(), "睡衣".into(), "".into(), "".into()]],
        );

        let msgs = vec![
            msg(1, "assistant", json!({ SNAPSHOT_EXTRA_KEY: s1 })),
            msg(2, "user", json!({})),
            msg(3, "assistant", json!({ SNAPSHOT_EXTRA_KEY: s2 })),
        ];
        let latest = resolve_session_snapshot(&msgs, None);
        assert_eq!(latest.source_message_id, Some(3));
        assert_eq!(latest.snapshot["outfit_appearance"][0][1], "睡衣");

        // 模拟删楼层/分叉回滚到第 1 楼
        let rolled = resolve_session_snapshot(&msgs, Some(2));
        assert_eq!(rolled.source_message_id, Some(1));
        assert_eq!(rolled.snapshot["outfit_appearance"][0][1], "校服");
    }

    #[test]
    fn delta_patch_upserts_deletes_and_formats_prompt_and_image_context() {
        let cfg = MemoryTableConfig {
            enabled: true,
            ..MemoryTableConfig::default()
        };

        let mut base = MemoryTableSnapshot::new();
        base.insert(
            "outfit_appearance".into(),
            vec![vec![
                "矢车菊".into(),
                "白衬衫".into(),
                "金铃铛".into(),
                "微汗".into(),
            ]],
        );

        let raw = "```json\n{\"ops\":[\
            {\"table_id\":\"outfit_appearance\",\"op\":\"upsert\",\"key_col\":0,\"row\":[\"矢车菊\",\"浅杏色针织开衫\",\"\",\"眼角泛红\"]},\
            {\"table_id\":\"event_timeline\",\"op\":\"upsert\",\"key_col\":0,\"row\":[\"午后\",\"卧室\",\"喝桂花酒酿\",\"约好晚饭\"]}\
        ]}\n```";
        let (next, applied) = parse_and_apply_delta(&cfg, &base, raw).unwrap();
        assert_eq!(applied, 2);
        // 空单元格不覆盖原有「金铃铛」
        assert_eq!(next["outfit_appearance"][0][1], "浅杏色针织开衫");
        assert_eq!(next["outfit_appearance"][0][2], "金铃铛");
        assert_eq!(next["outfit_appearance"][0][3], "眼角泛红");
        assert_eq!(next["event_timeline"].len(), 1);

        let prompt_block = format_prompt_block(&cfg, &next).unwrap();
        assert!(prompt_block.contains("当前服装与外貌"));
        assert!(prompt_block.contains("浅杏色针织开衫"));
        assert!(prompt_block.contains("关键事件线"));

        let img_ctx = format_image_context(&cfg, &next).unwrap();
        assert!(img_ctx.contains("当前着装=浅杏色针织开衫"));
        assert!(!img_ctx.contains("关键事件线"));

        // delete op
        let del =
            r#"{"ops":[{"table_id":"event_timeline","op":"delete","key_col":0,"row":["午后"]}]}"#;
        let (after_del, del_applied) = parse_and_apply_delta(&cfg, &next, del).unwrap();
        assert_eq!(del_applied, 1);
        assert!(!after_del.contains_key("event_timeline"));
    }
}
