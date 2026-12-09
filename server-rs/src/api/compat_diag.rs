// 角色卡 / 世界书 / MVU / 沙箱界面兼容性内部诊断接口（只读 + 脱敏，零密钥泄露）：
//   GET  /api/diagnostics/compat?character_id=...&session_id=...&top=40
//   POST /api/diagnostics/frame-telemetry
// 统一复用 security::guard 的本机回环 + Bearer Token 鉴权，专供「透视 → 世界书与诊断」
// 面板与开发调试快速定位世界书膨胀、EJS 门控报错、递归引爆、MVU 协议缺失与 iframe 运行异常。
use crate::agents::engine::worldbook::{
    collect_world_text_grouped_with_opts, effective_recursion_depth,
    inject_st_mvu_protocol_if_missing, WorldScanOptions,
};
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::parsing::assistant::{
    apply_entry_decorators, collect_generate_entries_with, collect_init_vars, parse_inject_tag,
    render_assistant_content_diag, InjectTag, RenderCtx,
};
use crate::parsing::regex_script::extract_regex_scripts;
use crate::parsing::world_book::{
    character_book_entries, character_book_recursive_scanning, entry_matches_texts,
    parse_entry_decorators, WorldEntry,
};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

const MAX_TELEMETRY_EVENTS: usize = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameTelemetryEvent {
    #[serde(default)]
    pub ts: i64,
    pub kind: String,
    pub message: String,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub meta: Option<Value>,
}

fn telemetry_ring() -> &'static Mutex<VecDeque<FrameTelemetryEvent>> {
    static RING: OnceLock<Mutex<VecDeque<FrameTelemetryEvent>>> = OnceLock::new();
    RING.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_TELEMETRY_EVENTS)))
}

#[derive(Debug, Deserialize)]
pub struct CompatDiagQuery {
    pub character_id: Option<String>,
    pub session_id: Option<String>,
    pub top: Option<usize>,
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn tail_chars(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        return s.to_string();
    }
    let skip = total - max_chars;
    let mut out = String::from("…");
    for ch in s.chars().skip(skip) {
        out.push(ch);
    }
    out
}

/// POST /api/diagnostics/frame-telemetry：接收前端沙箱 iframe 轻量运行态诊断事件（不含对话正文或密钥）
pub async fn push_frame_telemetry(JsonBody(mut ev): JsonBody<FrameTelemetryEvent>) -> Response {
    if ev.ts == 0 {
        ev.ts = chrono::Utc::now().timestamp_millis();
    }
    ev.kind = truncate_chars(ev.kind.trim(), 48);
    ev.message = truncate_chars(ev.message.trim(), 400);
    if let Some(m) = ev.method.as_mut() {
        *m = truncate_chars(m.trim(), 64);
    }
    if let Ok(mut guard) = telemetry_ring().lock() {
        if guard.len() >= MAX_TELEMETRY_EVENTS {
            guard.pop_front();
        }
        guard.push_back(ev);
    }
    Json(json!({ "ok": true })).into_response()
}

/// GET /api/diagnostics/compat：结构化兼容诊断报告（世界书逐条拆解、EJS 错误、递归对比、MVU 协议与 iframe 遥测）
pub async fn compat(
    State(state): State<Arc<AppState>>,
    Query(q): Query<CompatDiagQuery>,
) -> Response {
    let top_n = q.top.unwrap_or(30).clamp(5, 100);
    let cid_opt = q.character_id.clone();
    let sid_opt = q.session_id.clone();

    let character = cid_opt.as_deref().and_then(|cid| state.characters.get(cid));
    let messages = sid_opt
        .as_deref()
        .map(|sid| state.sessions.get_messages(sid))
        .unwrap_or_default();

    let (
        inject_mode,
        active_preset_name,
        preset_has_update_tag,
        preset_prompt_count,
        preset_regex_scripts,
    ) = {
        let mut cfg = state
            .prompt_inject
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get()
            .clone();
        if let Some(cid) = cid_opt.as_deref() {
            crate::services::preset_library_service::PresetLibraryService::apply_character_binding(
                &state.config.data_dir,
                cid,
                &mut cfg,
            );
        }
        let mode_str = format!("{:?}", cfg.mode);
        if let Some(doc) = cfg.st_preset.as_ref() {
            let has_uv = doc
                .prompts
                .iter()
                .any(|p| p.content.to_lowercase().contains("<updatevariable"));
            let pregs = if mode_str == "StPreset" {
                doc.extract_regex_scripts()
            } else {
                Vec::new()
            };
            (
                mode_str,
                Some(doc.name.clone()),
                has_uv,
                doc.prompts.len(),
                pregs,
            )
        } else {
            (mode_str, None, false, 0, Vec::new())
        }
    };

    let cb_entries: Vec<WorldEntry> = character
        .as_ref()
        .and_then(|c| c.data_raw.as_ref())
        .map(character_book_entries)
        .unwrap_or_default();
    let cb_recursive = character
        .as_ref()
        .and_then(|c| c.data_raw.as_ref())
        .and_then(character_book_recursive_scanning);
    let standalone_entries: Vec<WorldEntry> = cid_opt
        .as_deref()
        .map(|cid| state.world_books.collect_entries_for_character(cid))
        .unwrap_or_default();

    let cb_count = cb_entries.len();
    let standalone_count = standalone_entries.len();
    let mut all_entries: Vec<(WorldEntry, &'static str)> =
        Vec::with_capacity(cb_count + standalone_count);
    for e in cb_entries {
        all_entries.push((e, "character_book"));
    }
    for e in standalone_entries {
        all_entries.push((e, "standalone"));
    }
    let flat_entries: Vec<WorldEntry> = all_entries.iter().map(|(e, _)| e.clone()).collect();

    let init_avars = collect_init_vars(&flat_entries);
    let mut avars = init_avars.clone();
    if let Some(sid) = sid_opt.as_deref() {
        let saved = state.sessions.load_assistant_vars(sid);
        if !saved.is_empty() {
            avars = saved;
        }
    }
    let has_init_vars = !avars.is_empty();
    let var_keys: Vec<String> = avars
        .tree()
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    let diff_from_init_keys: Vec<String> = avars
        .tree()
        .as_object()
        .map(|cur| {
            let init_obj = init_avars.tree().as_object();
            cur.iter()
                .filter(|(k, v)| init_obj.and_then(|o| o.get(*k)) != Some(*v))
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();

    let mut rctx_filter = RenderCtx::new(&mut avars);
    let (gen_entries, normal_entries) =
        collect_generate_entries_with(&flat_entries, &mut rctx_filter);
    let filtered_wb: Vec<WorldEntry> = normal_entries
        .into_iter()
        .filter(|e| !crate::agents::engine::messages::is_inject_insertion_comment(&e.comment))
        .collect();
    let eff_rec_depth = effective_recursion_depth(cb_recursive, &filtered_wb);

    // 对比有效递归深度 vs 旧版硬编码递归深度 3 的字符量差异
    let cg = crate::services::cache_guard::load(&state.config.data_dir);
    let max_ctx = state.settings_snapshot().max_context_tokens;
    let max_triggered_chars = Some((((max_ctx.max(4096) / 4).max(4096)) as usize) * 3);

    let mut avars_eff = avars.clone();
    let mut rctx_eff = RenderCtx::new(&mut avars_eff);
    let mut buckets_eff = collect_world_text_grouped_with_opts(
        &filtered_wb,
        &messages,
        &mut rctx_eff,
        WorldScanOptions {
            max_recursion_depth: eff_rec_depth,
            max_triggered_chars,
            route_triggered_wb_to_tail: cg.enabled && cg.route_triggered_wb_to_tail,
            stabilize_at_depth: cg.enabled && cg.stabilize_at_depth,
            ..Default::default()
        },
    )
    .st_buckets;
    let wb_has_update_tag = buckets_eff.contains_case_insensitive("<updatevariable");
    let auto_injected_st_protocol =
        inject_st_mvu_protocol_if_missing(&mut buckets_eff, &avars_eff, None);

    let bucket_chars = |b: &crate::agents::engine::worldbook::StWorldBuckets| -> Value {
        let sum_v = |v: &[String]| -> usize { v.iter().map(|s| s.chars().count()).sum() };
        let depth_c: usize = b.at_depth.iter().map(|d| d.content.chars().count()).sum();
        let before_c = sum_v(&b.before_char);
        let after_c = sum_v(&b.after_char);
        json!({
            "before_char_chars": before_c,
            "after_char_chars": after_c,
            "at_depth_chars": depth_c,
            "total_chars": before_c + after_c + depth_c,
        })
    };

    let mut avars_rec3 = avars.clone();
    let mut rctx_rec3 = RenderCtx::new(&mut avars_rec3);
    let buckets_rec3 = collect_world_text_grouped_with_opts(
        &filtered_wb,
        &messages,
        &mut rctx_rec3,
        WorldScanOptions {
            max_recursion_depth: 3,
            max_triggered_chars: None,
            ..Default::default()
        },
    )
    .st_buckets;

    // 逐条追踪：常驻 / 关键词 / EJS 报错 / 回退原文
    let scan_texts: Vec<String> = messages
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| m.content.clone())
        .collect();
    let mut entry_traces: Vec<Value> = Vec::new();
    let mut ejs_error_entries: Vec<Value> = Vec::new();
    let mut render_templates: Vec<Value> = Vec::new();
    let mut enabled_count = 0usize;
    let mut constant_count = 0usize;

    let mut avars_trace = avars.clone();
    let mut rctx_trace = RenderCtx::new(&mut avars_trace);
    for (idx, (e, src)) in all_entries.iter().enumerate() {
        if e.enabled {
            enabled_count += 1;
        }
        if e.enabled && e.constant {
            constant_count += 1;
        }
        let inj_tag = parse_inject_tag(&e.comment);
        if matches!(inj_tag, InjectTag::RenderBefore | InjectTag::RenderAfter) {
            render_templates.push(json!({
                "id": e.id,
                "comment": e.comment,
                "source": src,
                "enabled": e.enabled,
                "tag": if matches!(inj_tag, InjectTag::RenderBefore) { "RENDER:BEFORE" } else { "RENDER:AFTER" },
                "raw_chars": e.content.chars().count(),
                "sent_to_llm": false,
            }));
            continue;
        }
        let dec = parse_entry_decorators(e);
        let force_activate = dec.has("@@activate");
        let activation = if !e.enabled {
            "disabled"
        } else if !force_activate && dec.has("@@dont_activate") {
            "skipped_dont_activate"
        } else if !apply_entry_decorators(e, &mut rctx_trace) {
            "skipped_decorator"
        } else if force_activate {
            "decorator_activate"
        } else if e.constant {
            "constant"
        } else if entry_matches_texts(e, &scan_texts) {
            "keyword_round0"
        } else {
            "not_matched"
        };
        let is_active = matches!(
            activation,
            "constant" | "decorator_activate" | "keyword_round0"
        );
        let has_ejs = e.content.contains("<%");
        let raw_chars = e.content.chars().count();
        let (rendered_chars, ejs_errors, fell_back) = if is_active {
            let (final_out, errs, fell) =
                render_assistant_content_diag(&e.content, &mut rctx_trace);
            (final_out.chars().count(), errs, fell)
        } else {
            (0, Vec::new(), false)
        };
        if !ejs_errors.is_empty() {
            ejs_error_entries.push(json!({
                "idx": idx,
                "id": e.id,
                "comment": e.comment,
                "source": src,
                "activation": activation,
                "raw_chars": raw_chars,
                "fell_back_to_raw": fell_back,
                "errors": ejs_errors,
                "raw_head": truncate_chars(&e.content, 180),
            }));
        }
        if is_active {
            entry_traces.push(json!({
                "id": e.id,
                "comment": e.comment,
                "source": src,
                "activation": activation,
                "position": e.position,
                "order": e.order,
                "constant": e.constant,
                "prevent_recursion": e.st.prevent_recursion,
                "exclude_recursion": e.st.exclude_recursion,
                "delay_until_recursion": e.st.delay_until_recursion,
                "ignore_budget": e.st.ignore_budget,
                "has_ejs": has_ejs,
                "ejs_error_count": ejs_errors.len(),
                "fell_back_to_raw": fell_back,
                "raw_chars": raw_chars,
                "rendered_chars": rendered_chars,
            }));
        }
    }
    entry_traces.sort_by(|a, b| {
        b["rendered_chars"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["rendered_chars"].as_u64().unwrap_or(0))
    });
    let active_entry_count = entry_traces.len();
    entry_traces.truncate(top_n);

    // 正则摘要（全局 + 角色卡）
    let mut regex_list: Vec<Value> = Vec::new();
    {
        let global = state
            .regex
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get()
            .scripts
            .clone();
        for s in global {
            regex_list.push(json!({
                "scope": "global",
                "name": s.script_name,
                "enabled": s.enabled,
                "placement": s.placement,
                "markdown_only": s.markdown_only,
                "prompt_only": s.prompt_only,
                "min_depth": s.min_depth,
                "max_depth": s.max_depth,
            }));
        }
    }
    for s in preset_regex_scripts {
        regex_list.push(json!({
            "scope": "preset",
            "name": s.script_name,
            "enabled": s.enabled,
            "placement": s.placement,
            "markdown_only": s.markdown_only,
            "prompt_only": s.prompt_only,
            "min_depth": s.min_depth,
            "max_depth": s.max_depth,
        }));
    }
    if let Some(raw) = character.as_ref().and_then(|c| c.data_raw.as_ref()) {
        for s in extract_regex_scripts(raw) {
            regex_list.push(json!({
                "scope": "character",
                "name": s.script_name,
                "enabled": s.enabled,
                "placement": s.placement,
                "markdown_only": s.markdown_only,
                "prompt_only": s.prompt_only,
                "min_depth": s.min_depth,
                "max_depth": s.max_depth,
            }));
        }
    }

    let msg_summary: Vec<Value> = messages
        .iter()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|m| {
            let lower = m.content.to_lowercase();
            json!({
                "id": m.id,
                "role": m.role,
                "chars": m.content.chars().count(),
                "has_update_variable": lower.contains("<updatevariable"),
                "has_mvu_snapshot": m.extra.get("mvu").is_some(),
                "has_html_doc": lower.contains("<!doctype") || lower.contains("<html"),
                "tail_preview": tail_chars(&m.content, 180),
            })
        })
        .collect();

    let telemetry: Vec<FrameTelemetryEvent> = telemetry_ring()
        .lock()
        .map(|g| g.iter().rev().take(25).cloned().collect())
        .unwrap_or_default();

    let char_summary = character.as_ref().map(|c| {
        let pick = |k: &str| {
            c.data_raw
                .as_ref()
                .and_then(|r| r.get(k).or_else(|| r.get("data").and_then(|d| d.get(k))))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .chars()
                .count()
        };
        json!({
            "id": c.id,
            "name": c.chara_name,
            "description_chars": c.description.chars().count(),
            "first_mes_chars": c.first_mes.as_deref().map(|s| s.chars().count()).unwrap_or(0),
            "alternate_greetings_count": c.alternate_greetings.as_ref().map(|v| v.len()).unwrap_or(0),
            "system_prompt_chars": pick("system_prompt"),
            "post_history_instructions_chars": pick("post_history_instructions"),
            "character_book_recursive_scanning": cb_recursive,
        })
    });

    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "model": state.model.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        "max_context_tokens": max_ctx,
        "preset": {
            "mode": inject_mode,
            "name": active_preset_name,
            "prompt_count": preset_prompt_count,
            "mentions_update_variable": preset_has_update_tag,
        },
        "character": char_summary,
        "worldbook": {
            "character_book_entries": cb_count,
            "standalone_entries": standalone_count,
            "enabled_entries": enabled_count,
            "constant_entries": constant_count,
            "generate_tag_entries": gen_entries.len(),
            "render_templates": render_templates,
            "active_entries_round0": active_entry_count,
            "effective_recursion_depth": eff_rec_depth,
            "effective_buckets": bucket_chars(&buckets_eff),
            "legacy_rec3_buckets": bucket_chars(&buckets_rec3),
            "top_active_entries": entry_traces,
            "ejs_error_entries": ejs_error_entries,
        },
        "mvu": {
            "has_init_vars": has_init_vars,
            "var_keys": var_keys,
            "diff_from_init_keys": diff_from_init_keys,
            "worldbook_mentions_update_variable": wb_has_update_tag,
            "auto_injected_st_protocol": auto_injected_st_protocol,
        },
        "regex_scripts": regex_list,
        "session_messages": msg_summary,
        "frame_telemetry": telemetry,
    }))
    .into_response()
}
