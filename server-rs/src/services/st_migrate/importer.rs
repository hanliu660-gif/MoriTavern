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
fn extract_world_info_bindings(settings: &Value) -> (HashMap<String, Vec<String>>, HashSet<String>) {
    let mut char_lore: HashMap<String, Vec<String>> = HashMap::new();
    let mut global_select: HashSet<String> = HashSet::new();
    let Some(wi) = settings.get("world_info") else {
        return (char_lore, global_select);
    };
    if let Some(arr) = wi.get("charLore").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(name) = item.get("name").and_then(|v| v.as_str()).map(str::trim) else {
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
        let Some(obj) = item.as_object() else { continue };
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
            .unwrap_or_else(|| !obj.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false));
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

    // 1. 角色卡
    let char_files = source.list_subdir_files("characters", &["png", "charx", "json"]);
    let mut characters = ScanCategorySummary::default();
    let mut known_char_keys: HashSet<String> = existing_chars.clone();
    for f in &char_files {
        let stem = stem_of(&f.rel_name);
        let parsed_name = parse_character_card(&f.bytes, &f.rel_name)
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
    }

    // 2. 聊天记录 .jsonl
    let chat_files = source.list_chat_files();
    let mut chats = ScanCategorySummary::default();
    let mut unmatched_chats = Vec::new();
    for (folder, fname, bytes) in &chat_files {
        if bytes.is_empty() {
            warnings.push(format!("跳过空聊天文件：{folder}/{fname}"));
            continue;
        }
        let text = String::from_utf8_lossy(bytes);
        if let Err(e) = parse_st_jsonl(&text) {
            warnings.push(format!("聊天文件损坏已跳过：{folder}/{fname}（{e}）"));
            continue;
        }
        if !known_char_keys.contains(&folder.to_lowercase()) {
            unmatched_chats.push(format!("{folder}/{fname}"));
            continue;
        }
        chats.count += 1;
        if chats.items.len() < 12 {
            chats.items.push(format!("{folder} / {}", stem_of(fname)));
        }
    }

    // 3. 世界书
    let wb_files = source.list_subdir_files("worlds", &["json"]);
    let mut worldbooks = ScanCategorySummary::default();
    for f in &wb_files {
        let name = stem_of(&f.rel_name);
        worldbooks.count += 1;
        if existing_wbs.contains(&name.to_lowercase()) {
            worldbooks.conflicts += 1;
        }
        if worldbooks.items.len() < 12 {
            worldbooks.items.push(name);
        }
    }

    // 4. ST 预设（仅 Chat Completion：必须含 prompts 数组）
    let preset_files = source.list_subdir_files("OpenAI Settings", &["json"]);
    let mut presets = ScanCategorySummary::default();
    let mut skipped_non_cc = 0usize;
    for f in &preset_files {
        let Ok(v) = serde_json::from_slice::<Value>(&f.bytes) else {
            continue;
        };
        if !v.get("prompts").is_some_and(Value::is_array) {
            skipped_non_cc += 1;
            continue;
        }
        let name = stem_of(&f.rel_name);
        presets.count += 1;
        if existing_presets.contains(&name.to_lowercase()) {
            presets.conflicts += 1;
        }
        if presets.items.len() < 12 {
            presets.items.push(name);
        }
    }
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
    let qr_files = source.list_subdir_files("QuickReplies", &["json"]);
    let mut quick_replies = ScanCategorySummary::default();
    for f in &qr_files {
        if let Ok(v) = serde_json::from_slice::<Value>(&f.bytes) {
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
    }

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
    for c in svcs.characters.list() {
        char_lookup.insert(c.name.to_lowercase(), c.id.clone());
        char_lookup.insert(c.chara_name.to_lowercase(), c.id.clone());
    }

    // 1. 角色卡
    if opts.characters {
        for f in source.list_subdir_files("characters", &["png", "charx", "json"]) {
            let stem = stem_of(&f.rel_name);
            let parsed_name = parse_character_card(&f.bytes, &f.rel_name)
                .ok()
                .map(|c| c.name)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| stem.clone());
            let dup = char_lookup
                .get(&parsed_name.to_lowercase())
                .or_else(|| char_lookup.get(&stem.to_lowercase()))
                .cloned();
            if skip_existing && dup.is_some() {
                if let Some(cid) = dup {
                    char_lookup.insert(stem.to_lowercase(), cid);
                }
                report.characters.skipped += 1;
                continue;
            }
            match svcs.characters.upload(&f.bytes, &f.rel_name) {
                Ok(rec) => {
                    char_lookup.insert(stem.to_lowercase(), rec.id.clone());
                    char_lookup.insert(rec.chara_name.to_lowercase(), rec.id.clone());
                    char_lookup.insert(rec.name.to_lowercase(), rec.id.clone());
                    report.characters.imported += 1;
                }
                Err(e) => {
                    report.characters.failed += 1;
                    report
                        .characters
                        .details
                        .push(format!("{}：{}", f.rel_name, e));
                }
            }
        }
    }

    // 2. 世界书 + 还原 world_info.charLore / globalSelect 绑定
    if opts.worldbooks {
        let (char_lore, global_select) = settings_val
            .as_ref()
            .map(extract_world_info_bindings)
            .unwrap_or_default();
        let mut book_to_char: HashMap<String, String> = HashMap::new();
        for (char_key, books) in &char_lore {
            let stem_key = stem_of(char_key).to_lowercase();
            let cid = char_lookup
                .get(char_key)
                .or_else(|| char_lookup.get(&stem_key))
                .cloned();
            if let Some(cid) = cid {
                for b in books {
                    book_to_char
                        .entry(b.to_lowercase())
                        .or_insert_with(|| cid.clone());
                }
            }
        }
        let existing_wbs: HashSet<String> = svcs
            .world_books
            .list()
            .into_iter()
            .map(|w| w.name.to_lowercase())
            .collect();

        for f in source.list_subdir_files("worlds", &["json"]) {
            let name = stem_of(&f.rel_name);
            let lower = name.to_lowercase();
            if skip_existing && existing_wbs.contains(&lower) {
                report.worldbooks.skipped += 1;
                continue;
            }
            let bind_cid = book_to_char.get(&lower).map(String::as_str);
            match svcs.world_books.upload(&f.bytes, &f.rel_name, bind_cid) {
                Ok(wb) => {
                    if bind_cid.is_none() && !global_select.is_empty() {
                        let should_enable = global_select.contains(&lower);
                        if !should_enable {
                            let _ = svcs.world_books.update(&wb.id, Some(false), None, None);
                        }
                    }
                    report.worldbooks.imported += 1;
                }
                Err(e) => {
                    report.worldbooks.failed += 1;
                    report.worldbooks.details.push(format!("{name}：{e}"));
                }
            }
        }
    }

    // 3. 聊天记录 .jsonl
    if opts.chats {
        for (folder, fname, bytes) in source.list_chat_files() {
            if bytes.is_empty() {
                report.chats.skipped += 1;
                continue;
            }
            let Some(cid) = char_lookup.get(&folder.to_lowercase()).cloned() else {
                report.chats.skipped += 1;
                report
                    .warnings
                    .push(format!("未匹配到角色，已跳过会话：{folder}/{fname}"));
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let parsed = match parse_st_jsonl(&text) {
                Ok(p) => p,
                Err(e) => {
                    report.chats.failed += 1;
                    report
                        .chats
                        .details
                        .push(format!("{folder}/{fname}：{e}"));
                    continue;
                }
            };
            let title = format!("ST 迁入 · {}", stem_of(&fname));
            match svcs.sessions.create(&cid, Some(&title)) {
                Ok(sess) => match svcs.sessions.import_chat(&sess.id, parsed.messages) {
                    Ok(_) => report.chats.imported += 1,
                    Err(e) => {
                        report.chats.failed += 1;
                        report
                            .chats
                            .details
                            .push(format!("{folder}/{fname}：{e}"));
                    }
                },
                Err(e) => {
                    report.chats.failed += 1;
                    report
                        .chats
                        .details
                        .push(format!("{folder}/{fname}：{e}"));
                }
            }
        }
    }

    // 4. ST 预设（OpenAI Settings）
    if opts.presets {
        let mut lib = svcs
            .preset_library
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut existing: HashSet<String> =
            lib.list().into_iter().map(|p| p.name.to_lowercase()).collect();
        for f in source.list_subdir_files("OpenAI Settings", &["json"]) {
            let Ok(v) = serde_json::from_slice::<Value>(&f.bytes) else {
                continue;
            };
            if !v.get("prompts").is_some_and(Value::is_array) {
                continue;
            }
            let name = stem_of(&f.rel_name);
            if skip_existing && existing.contains(&name.to_lowercase()) {
                report.presets.skipped += 1;
                continue;
            }
            let text = String::from_utf8_lossy(&f.bytes);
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
        }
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
        for f in source.list_subdir_files("QuickReplies", &["json"]) {
            let Ok(v) = serde_json::from_slice::<Value>(&f.bytes) else {
                continue;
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
        }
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
