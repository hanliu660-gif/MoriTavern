// SillyTavern 7 类只读扫描预览 + 依赖有序迁入执行器
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::parsing::character_card::parse_character_card;
use crate::parsing::chat_jsonl::parse_st_jsonl;
use crate::parsing::regex_script::normalize_script;
use crate::parsing::st_persona::{parse_st_personas_json, ParsedStPersonas};
use crate::parsing::st_preset::parse_st_preset_native;
use crate::services::quick_reply_service::QuickReplyRecord;
use crate::services::user_persona_service::UserPersonaItem;

use super::source::{stem_of, StSource};
use super::{
    ScanCategorySummary, StMigrateOptions, StMigrateReport, StMigrateServices, StScanReport,
};

fn extract_settings_regex(settings: &Value) -> Vec<Value> {
    settings
        .get("extension_settings")
        .and_then(|e| e.get("regex"))
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default()
}

/// 从 `settings.json` 解析 `world_info.charLore`（角色额外世界书绑定）和 `world_info.globalSelect`
/// 兼容旧版 ST（顶层 `world_info`）与 TauriTavern / 新版 ST（`world_info_settings.world_info`）
fn extract_world_info_bindings(
    settings: &Value,
) -> (HashMap<String, Vec<String>>, HashSet<String>) {
    let mut char_lore: HashMap<String, Vec<String>> = HashMap::new();
    let mut global_select: HashSet<String> = HashSet::new();
    let wi = settings.get("world_info").or_else(|| {
        settings
            .get("world_info_settings")
            .and_then(|w| w.get("world_info"))
    });
    let Some(wi) = wi else {
        return (char_lore, global_select);
    };
    if let Some(arr) = wi.get("charLore").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(name) = item
                .get("name")
                .or_else(|| item.get("file"))
                .and_then(|v| v.as_str())
                .map(str::trim)
            else {
                continue;
            };
            let books: Vec<String> = item
                .get("extraBooks")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if !name.is_empty() && !books.is_empty() {
                char_lore.insert(name.to_lowercase(), books);
            }
        }
    }
    if let Some(arr) = wi.get("globalSelect").and_then(|v| v.as_array()) {
        for v in arr {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                global_select.insert(s.to_lowercase());
            }
        }
    }
    (char_lore, global_select)
}

/// 从角色卡 raw JSON 提取 `extensions.world` 与内嵌 `character_book` 存在性
fn inspect_card_world_link(data_raw: &Value) -> (Option<String>, Option<String>, bool) {
    let root = data_raw.get("data").unwrap_or(data_raw);
    let ext_world = root
        .get("extensions")
        .and_then(|e| e.get("world"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());
    let cb = root.get("character_book");
    let cb_name = cb
        .and_then(|b| b.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());
    let has_embedded = !crate::parsing::world_book::character_book_entries(data_raw).is_empty();
    (ext_world, cb_name, has_embedded)
}

/// 解析 ST `QuickReplies/*.json`（兼容 v2 `{ qrList: [...] }` 与条目数组）
fn parse_st_qr_entries(raw: &Value) -> Vec<QuickReplyRecord> {
    let list = raw
        .as_array()
        .or_else(|| raw.get("qrList").and_then(|v| v.as_array()));
    let Some(items) = list else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let content = obj
            .get("message")
            .or_else(|| obj.get("content"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let label = obj
            .get("label")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let name = obj
            .get("title")
            .or_else(|| obj.get("name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| label.clone());
        if name.is_empty() && content.is_empty() {
            continue;
        }
        let enabled = obj
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| {
                !obj.get("disabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
            });
        out.push(QuickReplyRecord {
            id: 0,
            name: if name.is_empty() {
                format!("快捷词 {}", idx + 1)
            } else {
                name
            },
            label,
            content,
            enabled,
            position: 0,
            sort_order: idx as i64,
            created_at: String::new(),
            updated_at: String::new(),
        });
    }
    out
}

/// 只读扫描 ST 数据源并返回 7 类清单、冲突计数与风险提示
pub fn scan_st_source(source: &StSource, svcs: &StMigrateServices<'_>) -> StScanReport {
    let (users, active_user) = source.users_info();
    let (skipped_secrets, skipped_backups) = source.detect_skipped_noise();
    let mut warnings = Vec::new();

    let existing_chars: HashSet<String> = svcs
        .characters
        .list()
        .into_iter()
        .flat_map(|c| [c.name.to_lowercase(), c.chara_name.to_lowercase()])
        .collect();
    let existing_wbs: HashSet<String> = svcs
        .world_books
        .list()
        .into_iter()
        .map(|w| w.name.to_lowercase())
        .collect();
    let existing_presets: HashSet<String> = svcs
        .preset_library
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .list()
        .into_iter()
        .map(|p| p.name.to_lowercase())
        .collect();
    let existing_qrs: HashSet<String> = svcs
        .quick_replies
        .list(false)
        .into_iter()
        .map(|q| q.name.to_lowercase())
        .collect();
    let existing_personas: HashSet<String> = svcs
        .user_persona
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get()
        .personas
        .iter()
        .map(|p| p.name.to_lowercase())
        .collect();

    // 1. 角色卡（流式单文件读取，解析完立刻释放字节，杜绝 2GB 大包爆内存）
    let mut characters = ScanCategorySummary::default();
    let mut known_char_keys: HashSet<String> = existing_chars.clone();
    source.for_each_subdir_file(
        "characters",
        &["png", "charx", "json"],
        |rel_name, bytes| {
            let stem = stem_of(rel_name);
            let parsed_name = parse_character_card(&bytes, rel_name)
                .ok()
                .map(|c| c.name)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| stem.clone());
            characters.count += 1;
            if existing_chars.contains(&parsed_name.to_lowercase())
                || existing_chars.contains(&stem.to_lowercase())
            {
                characters.conflicts += 1;
            }
            known_char_keys.insert(stem.to_lowercase());
            known_char_keys.insert(parsed_name.to_lowercase());
            if characters.items.len() < 12 {
                characters.items.push(parsed_name);
            }
        },
    );

    // 2. 聊天记录 .jsonl（流式逐条校验，校验完立刻释放内存）
    let mut chats = ScanCategorySummary::default();
    let mut unmatched_chats = Vec::new();
    source.for_each_chat_file(|folder, fname, bytes| {
        if bytes.is_empty() {
            warnings.push(format!("跳过空聊天文件：{folder}/{fname}"));
            return;
        }
        let text = String::from_utf8_lossy(&bytes);
        if let Err(e) = parse_st_jsonl(&text) {
            warnings.push(format!("聊天文件损坏已跳过：{folder}/{fname}（{e}）"));
            return;
        }
        if !known_char_keys.contains(&folder.to_lowercase()) {
            unmatched_chats.push(format!("{folder}/{fname}"));
            return;
        }
        chats.count += 1;
        if chats.items.len() < 12 {
            chats.items.push(format!("{folder} / {}", stem_of(fname)));
        }
    });

    // 3. 世界书（扫描阶段仅读文件名，零磁盘 I/O）
    let mut worldbooks = ScanCategorySummary::default();
    source.for_each_subdir_name("worlds", &["json"], |rel_name| {
        let name = stem_of(rel_name);
        worldbooks.count += 1;
        if existing_wbs.contains(&name.to_lowercase()) {
            worldbooks.conflicts += 1;
        }
        if worldbooks.items.len() < 12 {
            worldbooks.items.push(name);
        }
    });

    // 4. ST 预设（仅 Chat Completion：必须含 prompts 数组）
    let mut presets = ScanCategorySummary::default();
    let mut skipped_non_cc = 0usize;
    source.for_each_subdir_file("OpenAI Settings", &["json"], |rel_name, bytes| {
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
            return;
        };
        if !v.get("prompts").is_some_and(Value::is_array) {
            skipped_non_cc += 1;
            return;
        }
        let name = stem_of(rel_name);
        presets.count += 1;
        if existing_presets.contains(&name.to_lowercase()) {
            presets.conflicts += 1;
        }
        if presets.items.len() < 12 {
            presets.items.push(name);
        }
    });
    if skipped_non_cc > 0 {
        warnings.push(format!(
            "已自动过滤 {skipped_non_cc} 份非 Chat Completion 预设（缺少 prompts 数组）"
        ));
    }

    // 5. 全局正则 & 7. Persona（来自 settings.json）
    let mut regex_scripts = ScanCategorySummary::default();
    let mut personas = ScanCategorySummary::default();
    if let Some(settings) = source.read_settings_json() {
        let raw_regex = extract_settings_regex(&settings);
        for item in &raw_regex {
            if let Some(norm) = normalize_script(item) {
                regex_scripts.count += 1;
                if regex_scripts.items.len() < 12 {
                    regex_scripts.items.push(norm.script_name);
                }
            }
        }
        if let Ok(ParsedStPersonas { items, .. }) = parse_st_personas_json(&settings) {
            for p in items {
                personas.count += 1;
                if existing_personas.contains(&p.name.to_lowercase()) {
                    personas.conflicts += 1;
                }
                if personas.items.len() < 12 {
                    personas.items.push(p.name);
                }
            }
        }
    }

    // 6. 快速回复 QR
    let mut quick_replies = ScanCategorySummary::default();
    source.for_each_subdir_file("QuickReplies", &["json"], |_rel_name, bytes| {
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            for entry in parse_st_qr_entries(&v) {
                quick_replies.count += 1;
                if existing_qrs.contains(&entry.name.to_lowercase()) {
                    quick_replies.conflicts += 1;
                }
                if quick_replies.items.len() < 12 {
                    quick_replies.items.push(entry.name);
                }
            }
        }
    });

    if skipped_secrets {
        warnings.push("已按安全红线自动屏蔽 secrets.json（绝不读取或迁入 ST API 密钥）".into());
    }
    if skipped_backups > 0 {
        warnings.push(format!(
            "已跳过 backups/ 下 {skipped_backups} 个自动备份文件（不混入正式会话）"
        ));
    }

    StScanReport {
        source_label: source.label(),
        resolved_user_dir: source.resolved_dir(),
        users,
        active_user,
        characters,
        chats,
        worldbooks,
        presets,
        regex_scripts,
        quick_replies,
        personas,
        unmatched_chats,
        warnings,
        skipped_secrets,
        skipped_backups,
    }
}

/// 按依赖顺序执行 7 类 ST 一键迁入
pub fn execute_st_import(
    source: &StSource,
    svcs: &StMigrateServices<'_>,
    opts: &StMigrateOptions,
) -> StMigrateReport {
    let mut report = StMigrateReport {
        ok: true,
        ..Default::default()
    };
    let skip_existing = opts.conflict != "copy";
    let settings_val = source.read_settings_json();

    // 映射表：avatar_stem / chara_name (lowercase) -> Kedai character_id
    let mut char_lookup: HashMap<String, String> = HashMap::new();
    // 角色卡无内嵌 character_book 时的外链世界书（ext.world -> cid）
    let mut char_world_only_links: HashMap<String, String> = HashMap::new();
    // 已有内嵌 character_book 的角色卡同名世界书（TT/ST 会在 worlds/ 另存副本，避免重复双倍注入）
    let mut embedded_book_names: HashSet<String> = HashSet::new();
    for c in svcs.characters.list() {
        char_lookup.insert(c.name.to_lowercase(), c.id.clone());
        char_lookup.insert(c.chara_name.to_lowercase(), c.id.clone());
        if let Some(raw) = c.data_raw.as_ref() {
            let (ext_w, cb_n, has_emb) = inspect_card_world_link(raw);
            if has_emb {
                if let Some(w) = ext_w {
                    embedded_book_names.insert(w);
                }
                if let Some(n) = cb_n {
                    embedded_book_names.insert(n);
                }
            } else if let Some(w) = ext_w {
                char_world_only_links
                    .entry(w)
                    .or_insert_with(|| c.id.clone());
            }
        }
    }

    // 1. 角色卡（流式单文件落库）
    if opts.characters {
        source.for_each_subdir_file(
            "characters",
            &["png", "charx", "json"],
            |rel_name, bytes| {
                let stem = stem_of(rel_name);
                let parsed = parse_character_card(&bytes, rel_name).ok();
                let parsed_name = parsed
                    .as_ref()
                    .map(|c| c.name.clone())
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| stem.clone());
                let dup = char_lookup
                    .get(&parsed_name.to_lowercase())
                    .or_else(|| char_lookup.get(&stem.to_lowercase()))
                    .cloned();
                if skip_existing && dup.is_some() {
                    if let Some(cid) = dup {
                        char_lookup.insert(stem.to_lowercase(), cid.clone());
                        if let Some(card) = parsed.as_ref() {
                            let (ext_w, cb_n, has_emb) = inspect_card_world_link(&card.data);
                            if has_emb {
                                if let Some(w) = ext_w {
                                    embedded_book_names.insert(w);
                                }
                                if let Some(n) = cb_n {
                                    embedded_book_names.insert(n);
                                }
                            } else if let Some(w) = ext_w {
                                char_world_only_links.entry(w).or_insert(cid);
                            }
                        }
                    }
                    report.characters.skipped += 1;
                    return;
                }
                match svcs.characters.upload(&bytes, rel_name) {
                    Ok(rec) => {
                        char_lookup.insert(stem.to_lowercase(), rec.id.clone());
                        char_lookup.insert(rec.chara_name.to_lowercase(), rec.id.clone());
                        char_lookup.insert(rec.name.to_lowercase(), rec.id.clone());
                        if let Some(card) = parsed.as_ref() {
                            let (ext_w, cb_n, has_emb) = inspect_card_world_link(&card.data);
                            if has_emb {
                                if let Some(w) = ext_w {
                                    embedded_book_names.insert(w);
                                }
                                if let Some(n) = cb_n {
                                    embedded_book_names.insert(n);
                                }
                            } else if let Some(w) = ext_w {
                                char_world_only_links
                                    .entry(w)
                                    .or_insert_with(|| rec.id.clone());
                            }
                        }
                        report.characters.imported += 1;
                    }
                    Err(e) => {
                        report.characters.failed += 1;
                        report.characters.details.push(format!("{rel_name}：{e}"));
                    }
                }
            },
        );
    }

    // 2. 世界书 + 还原 world_info.charLore / globalSelect 绑定（防重复注入与非全局书误全开）
    if opts.worldbooks {
        let (char_lore, global_select) = settings_val
            .as_ref()
            .map(extract_world_info_bindings)
            .unwrap_or_default();
        let mut book_to_char: HashMap<String, String> = HashMap::new();
        for (char_key, books) in &char_lore {
            let stem_key = stem_of(char_key).trim().to_lowercase();
            let cid = char_lookup
                .get(char_key)
                .or_else(|| char_lookup.get(&stem_key))
                .cloned();
            if let Some(cid) = cid {
                for b in books {
                    book_to_char
                        .entry(b.trim().to_lowercase())
                        .or_insert_with(|| cid.clone());
                }
            }
        }
        let existing_wbs: HashSet<String> = svcs
            .world_books
            .list()
            .into_iter()
            .map(|w| w.name.trim().to_lowercase())
            .collect();

        let mut auto_disabled_count = 0usize;
        source.for_each_subdir_file("worlds", &["json"], |rel_name, bytes| {
            let name = stem_of(rel_name);
            let lower = name.trim().to_lowercase();
            if skip_existing && existing_wbs.contains(&lower) {
                report.worldbooks.skipped += 1;
                return;
            }
            // 归属策略（对齐 ST/TT 语义）：
            // 1) charLore.extraBooks 明确绑定的扩展书 → 绑到对应角色并启用；
            // 2) 角色卡无内嵌 character_book 时的 ext.world 外链书 → 绑到对应角色并启用；
            // 3) settings 中 globalSelect 明确勾选的全局书 → 全局启用；
            // 4) 其余（含角色卡已有内嵌 character_book 的 worlds/ 重复副本、未在全局启用的书）→
            //    保留导入但默认置为禁用，绝不污染所有角色或双倍注入 Token！
            let bind_cid = book_to_char
                .get(&lower)
                .or_else(|| char_world_only_links.get(&lower))
                .map(String::as_str);
            let is_global_selected = global_select.contains(&lower);
            let is_embedded_dup = embedded_book_names.contains(&lower) && !is_global_selected;
            let should_enable = if bind_cid.is_some() {
                !is_embedded_dup
            } else {
                is_global_selected
            };
            match svcs.world_books.upload(&bytes, rel_name, bind_cid) {
                Ok(wb) => {
                    if !should_enable {
                        let _ = svcs.world_books.update(&wb.id, Some(false), None, None);
                        auto_disabled_count += 1;
                    }
                    report.worldbooks.imported += 1;
                }
                Err(e) => {
                    report.worldbooks.failed += 1;
                    report.worldbooks.details.push(format!("{name}：{e}"));
                }
            }
        });
        if auto_disabled_count > 0 {
            report.warnings.push(format!(
                "已自动将 {auto_disabled_count} 本非全局或角色卡内嵌重复副本的世界书设为默认关闭（可在世界书管理中随时手动启用），避免跨角色串台与 Token 翻倍"
            ));
        }
    }

    // 3. 聊天记录 .jsonl（流式单会话导入 + 无损还原 MVU variables.stat_data 变量进度）
    if opts.chats {
        source.for_each_chat_file(|folder, fname, bytes| {
            if bytes.is_empty() {
                report.chats.skipped += 1;
                return;
            }
            let Some(cid) = char_lookup.get(&folder.to_lowercase()).cloned() else {
                report.chats.skipped += 1;
                report
                    .warnings
                    .push(format!("未匹配到角色，已跳过会话：{folder}/{fname}"));
                return;
            };
            let text = String::from_utf8_lossy(&bytes);
            let parsed = match parse_st_jsonl(&text) {
                Ok(p) => p,
                Err(e) => {
                    report.chats.failed += 1;
                    report.chats.details.push(format!("{folder}/{fname}：{e}"));
                    return;
                }
            };
            // 提取最后一楼带 MVU stat_data 的快照，导入后直接写入会话变量树
            let last_mvu_stat = parsed.messages.iter().rev().find_map(|m| {
                m.extra
                    .as_ref()
                    .and_then(|e| e.get("mvu"))
                    .and_then(|v| v.get("stat_data"))
                    .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
                    .cloned()
            });
            let title = format!("ST 迁入 · {}", stem_of(fname));
            match svcs.sessions.create(&cid, Some(&title)) {
                Ok(sess) => match svcs.sessions.import_chat(&sess.id, parsed.messages) {
                    Ok(_) => {
                        if let Some(stat_data) = last_mvu_stat {
                            let avars =
                                crate::parsing::assistant::AssistantVars::from_value(stat_data);
                            let _ = svcs.sessions.save_assistant_vars(&sess.id, &avars);
                        }
                        report.chats.imported += 1;
                    }
                    Err(e) => {
                        report.chats.failed += 1;
                        report.chats.details.push(format!("{folder}/{fname}：{e}"));
                    }
                },
                Err(e) => {
                    report.chats.failed += 1;
                    report.chats.details.push(format!("{folder}/{fname}：{e}"));
                }
            }
        });
    }

    // 4. ST 预设（OpenAI Settings）
    if opts.presets {
        let mut lib = svcs
            .preset_library
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut existing: HashSet<String> = lib
            .list()
            .into_iter()
            .map(|p| p.name.to_lowercase())
            .collect();
        source.for_each_subdir_file("OpenAI Settings", &["json"], |rel_name, bytes| {
            let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
                return;
            };
            if !v.get("prompts").is_some_and(Value::is_array) {
                return;
            }
            let name = stem_of(rel_name);
            if skip_existing && existing.contains(&name.to_lowercase()) {
                report.presets.skipped += 1;
                return;
            }
            let text = String::from_utf8_lossy(&bytes);
            match parse_st_preset_native(&text, Some(&name)).and_then(|doc| lib.create(doc)) {
                Ok(entry) => {
                    existing.insert(entry.name.to_lowercase());
                    report.presets.imported += 1;
                }
                Err(e) => {
                    report.presets.failed += 1;
                    report.presets.details.push(format!("{name}：{e}"));
                }
            }
        });
    }

    // 5. 全局正则（settings.json -> extension_settings.regex）
    if opts.regex_scripts {
        if let Some(ref settings) = settings_val {
            let raw_regex = extract_settings_regex(settings);
            let normalized: Vec<_> = raw_regex.iter().filter_map(normalize_script).collect();
            if !normalized.is_empty() {
                let mut rsvc = svcs.regex.lock().unwrap_or_else(|e| e.into_inner());
                let before = rsvc.get().scripts.len();
                match rsvc.append_scripts(normalized) {
                    Ok(after) => {
                        let added = after.saturating_sub(before);
                        report.regex_scripts.imported = added;
                        report.regex_scripts.skipped = raw_regex.len().saturating_sub(added);
                    }
                    Err(e) => {
                        report.regex_scripts.failed = raw_regex.len();
                        report.regex_scripts.details.push(e);
                    }
                }
            }
        }
    }

    // 6. 快速回复 QR
    if opts.quick_replies {
        let mut existing: HashSet<String> = svcs
            .quick_replies
            .list(false)
            .into_iter()
            .map(|q| q.name.to_lowercase())
            .collect();
        source.for_each_subdir_file("QuickReplies", &["json"], |_rel_name, bytes| {
            let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
                return;
            };
            for rec in parse_st_qr_entries(&v) {
                let key = rec.name.to_lowercase();
                if skip_existing && existing.contains(&key) {
                    report.quick_replies.skipped += 1;
                    continue;
                }
                match svcs.quick_replies.create(rec) {
                    Ok(created) => {
                        existing.insert(created.name.to_lowercase());
                        report.quick_replies.imported += 1;
                    }
                    Err(e) => {
                        report.quick_replies.failed += 1;
                        report.quick_replies.details.push(e);
                    }
                }
            }
        });
    }

    // 7. 人设面具 Persona（含角色锁还原）
    if opts.personas {
        if let Some(ref settings) = settings_val {
            if let Ok(parsed) = parse_st_personas_json(settings) {
                let mut psvc = svcs.user_persona.lock().unwrap_or_else(|e| e.into_inner());
                let mut cfg = psvc.get().clone();
                let mut existing_by_name: HashMap<String, String> = cfg
                    .personas
                    .iter()
                    .map(|p| (p.name.to_lowercase(), p.id.clone()))
                    .collect();
                let mut changed = false;

                for item in parsed.items {
                    let lower_name = item.name.to_lowercase();
                    let persona_id = if skip_existing && existing_by_name.contains_key(&lower_name)
                    {
                        report.personas.skipped += 1;
                        existing_by_name[&lower_name].clone()
                    } else {
                        let new_id = format!("st-{}", uuid::Uuid::new_v4().simple());
                        let new_id_short: String = new_id.chars().take(16).collect();
                        cfg.personas.push(UserPersonaItem {
                            id: new_id_short.clone(),
                            name: item.name.clone(),
                            description: item.description.clone(),
                            visual_tags: String::new(),
                        });
                        existing_by_name.insert(lower_name, new_id_short.clone());
                        report.personas.imported += 1;
                        cfg.enabled = true;
                        changed = true;
                        new_id_short
                    };

                    if parsed.default_avatar.as_deref() == Some(item.avatar_key.as_str()) {
                        cfg.default_persona_id = persona_id.clone();
                        cfg.enabled = true;
                        changed = true;
                    }
                    for link in &item.char_links {
                        let stem = stem_of(link).to_lowercase();
                        if let Some(cid) = char_lookup
                            .get(&link.to_lowercase())
                            .or_else(|| char_lookup.get(&stem))
                        {
                            cfg.character_bindings
                                .insert(cid.clone(), persona_id.clone());
                            changed = true;
                        }
                    }
                }
                if changed {
                    cfg.normalize();
                    if let Err(e) = psvc.set(cfg) {
                        report.personas.failed += 1;
                        report.personas.details.push(e);
                    }
                }
            }
        }
    }

    report
}

#[cfg(test)]
mod tt_audit_tests {
    use super::*;
    use crate::parsing::assistant::{
        collect_init_vars, render_assistant_content_diag, RenderCtx, RenderCtxData,
    };
    use crate::parsing::preset::extract_st_preset_regex_scripts;
    use crate::parsing::world_book::{character_book_entries, collect_entries};
    use crate::services::st_migrate::open_zip_file_st_source;
    use std::path::Path;

    #[test]
    #[ignore]
    fn audit_real_tt_archive() {
        let zip_path = std::env::var("TT_AUDIT_ZIP").expect("请设置环境变量 TT_AUDIT_ZIP");
        let src = open_zip_file_st_source(Path::new(&zip_path), "tt-audit.zip")
            .expect("打开 TT ZIP 失败");
        println!("=== Source: {} ===", src.resolved_dir());
        let (skipped_secrets, skipped_backups) = src.detect_skipped_noise();
        println!("skipped_secrets={skipped_secrets}, skipped_backups={skipped_backups}");

        let mut card_ok = 0usize;
        let mut card_err = 0usize;
        let mut ejs_total = 0usize;
        let mut ejs_ok = 0usize;
        let mut ejs_fail = 0usize;
        println!("\n=== 1. Characters & Real EJS Entries ===");
        src.for_each_subdir_file("characters", &["png", "charx", "json"], |name, bytes| {
            match parse_character_card(&bytes, name) {
                Ok(card) => {
                    card_ok += 1;
                    let entries = character_book_entries(&card.data);
                    let mut avars = collect_init_vars(&entries);
                    let mut c_ejs = 0usize;
                    let mut c_err = 0usize;
                    for e in &entries {
                        if !e.content.contains("<%") {
                            continue;
                        }
                        ejs_total += 1;
                        c_ejs += 1;
                        let mut rctx = RenderCtx {
                            vars: &mut avars,
                            data: RenderCtxData {
                                world_entries: Some(&entries),
                                ..Default::default()
                            },
                        };
                        let (_out, errs, fell) =
                            render_assistant_content_diag(&e.content, &mut rctx);
                        if errs.is_empty() {
                            ejs_ok += 1;
                        } else {
                            ejs_fail += 1;
                            c_err += 1;
                            println!(
                                "  [EJS FAIL] card={} entry={} (enabled={}, fell={}): {:?}",
                                card.name, e.comment, e.enabled, fell, errs
                            );
                        }
                    }
                    println!(
                        "  [CARD OK] {} ({name}) entries={} init_vars={} ejs={}/{} ok",
                        card.name,
                        entries.len(),
                        avars.tree().as_object().map(|o| o.len()).unwrap_or(0),
                        c_ejs - c_err,
                        c_ejs
                    );
                }
                Err(e) => {
                    card_err += 1;
                    println!("  [CARD FAIL] {name}: {e}");
                }
            }
        });

        println!("\n=== 2. Presets (OpenAI Settings) ===");
        let mut pr_ok = 0usize;
        let mut pr_err = 0usize;
        let mut total_preset_regex = 0usize;
        src.for_each_subdir_file("OpenAI Settings", &["json"], |name, bytes| {
            let text = String::from_utf8_lossy(&bytes);
            match parse_st_preset_native(&text, Some(name)) {
                Ok(doc) => {
                    pr_ok += 1;
                    let regs = extract_st_preset_regex_scripts(&text).unwrap_or_default();
                    total_preset_regex += regs.len();
                    println!(
                        "  [PRESET OK] {} prompts={} order={} preset_regex={}",
                        doc.name,
                        doc.prompts.len(),
                        doc.prompt_order.len(),
                        regs.len()
                    );
                }
                Err(e) => {
                    pr_err += 1;
                    println!("  [PRESET FAIL] {name}: {e}");
                }
            }
        });

        println!("\n=== 3. Worldbooks ===");
        let mut wb_ok = 0usize;
        let mut wb_err = 0usize;
        src.for_each_subdir_file(
            "worlds",
            &["json"],
            |name, bytes| match serde_json::from_slice::<Value>(&bytes) {
                Ok(v) => {
                    let ents = collect_entries(&v);
                    wb_ok += 1;
                    println!("  [WB OK] {name} entries={}", ents.len());
                }
                Err(e) => {
                    wb_err += 1;
                    println!("  [WB FAIL] {name}: {e}");
                }
            },
        );

        println!("\n=== 4. Chats ===");
        let mut ch_ok = 0usize;
        let mut ch_err = 0usize;
        src.for_each_chat_file(|folder, fname, bytes| {
            let text = String::from_utf8_lossy(&bytes);
            match parse_st_jsonl(&text) {
                Ok(p) => {
                    ch_ok += 1;
                    let mvu_msgs = p
                        .messages
                        .iter()
                        .filter(|m| m.extra.as_ref().and_then(|e| e.get("mvu")).is_some())
                        .count();
                    println!(
                        "  [CHAT OK] {folder}/{fname} msgs={} mvu_snapshots={}",
                        p.messages.len(),
                        mvu_msgs
                    );
                }
                Err(e) => {
                    ch_err += 1;
                    println!("  [CHAT FAIL] {folder}/{fname}: {e}");
                }
            }
        });

        println!(
            "\n=== SUMMARY ===\ncards: {card_ok} ok / {card_err} fail\npresets: {pr_ok} ok / {pr_err} fail (preset_regex_total={total_preset_regex})\nworldbooks: {wb_ok} ok / {wb_err} fail\nchats: {ch_ok} ok / {ch_err} fail\nejs: {ejs_ok}/{ejs_total} ok ({ejs_fail} fail)"
        );
        assert_eq!(card_err, 0);
        assert_eq!(pr_err, 0);
        assert_eq!(wb_err, 0);
        assert_eq!(ch_err, 0);
        assert_eq!(ejs_fail, 0, "全部真实卡片 EJS 应 100% 通过");
    }

    #[test]
    fn extract_world_info_bindings_reads_tt_nested_settings_and_global_select() {
        let tt_settings = serde_json::json!({
            "world_info_settings": {
                "world_info": {
                    "globalSelect": ["全局书A"],
                    "charLore": [
                        { "file": "雨宮家.png", "extraBooks": ["附加书B"] }
                    ]
                }
            }
        });
        let (char_lore, globals) = extract_world_info_bindings(&tt_settings);
        assert!(globals.contains("全局书a"));
        assert_eq!(
            char_lore.get("雨宮家.png").map(Vec::as_slice),
            Some(&["附加书B".to_string()][..])
        );

        let empty_global = serde_json::json!({
            "world_info_settings": {
                "world_info": { "globalSelect": [], "charLore": [] }
            }
        });
        let (c2, g2) = extract_world_info_bindings(&empty_global);
        assert!(g2.is_empty());
        assert!(c2.is_empty());
    }

    #[test]
    fn inspect_card_world_link_distinguishes_embedded_book_from_external_world() {
        let embedded = serde_json::json!({
            "data": {
                "extensions": { "world": "雨宫家" },
                "character_book": { "name": "雨宫家", "entries": [{ "content": "hi" }] }
            }
        });
        let (ext_world, embedded_name, has_embedded) = inspect_card_world_link(&embedded);
        assert_eq!(ext_world.as_deref(), Some("雨宫家"));
        assert_eq!(embedded_name.as_deref(), Some("雨宫家"));
        assert!(has_embedded);

        let external_only = serde_json::json!({
            "data": {
                "extensions": { "world": "外挂世界书" }
            }
        });
        let (ext_world2, embedded_name2, has_embedded2) = inspect_card_world_link(&external_only);
        assert_eq!(ext_world2.as_deref(), Some("外挂世界书"));
        assert_eq!(embedded_name2, None);
        assert!(!has_embedded2);
    }
}
