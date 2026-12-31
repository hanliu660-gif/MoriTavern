// 角色卡资源页自由生成端点:/api/chat/generate-raw(自 api/chat.rs 拆出以控体积)
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{err_status, sse_response, upstream};
use crate::models::types::{
    GenerationParams, InjectPromptItem, InjectPromptPosition, LlmMessage, LlmStreamChunk,
};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::Event;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::Arc;

/// 自由生成请求体:角色卡资源页(吸血鬼卡等)内的作者脚本经宿主桥接调用
/// (TavernHelper.generate / generateRaw 等价物)。
/// - 向后兼容 `{ messages }` 与 `{ prompt, system_prompt }` JSON 调用；
/// - 支持 `ordered_prompts`（内置槽位名 / 字面量字符串 / `{ role, content }`）、
///   `injects`（全角色 system/user/assistant + position + depth + order）、
///   `max_chat_history` 与 `should_stream`（SSE 流式输出）；
/// - 严禁接受任意 `custom_api` URL/key（保持 SSRF 安全边界，仅走宿主已配置连接器）。
#[derive(Deserialize, Default)]
pub struct GenerateRawBody {
    #[serde(default)]
    pub messages: Vec<GenerateRawMessage>,
    /// 兼容 `{ prompt, system_prompt }` 简单调用方
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub user_input: Option<String>,
    /// TavernHelper `ordered_prompts`: 支持字符串（槽位名或字面量）与 `{ role, content }` 对象
    #[serde(default)]
    pub ordered_prompts: Option<Vec<Value>>,
    /// 动态注入列表（支持 system/user/assistant + position + depth + order）
    #[serde(default)]
    pub injects: Option<Vec<InjectPromptItem>>,
    /// 限制历史消息最多保留最近 N 条
    #[serde(default)]
    pub max_chat_history: Option<usize>,
    /// 为 true 时返回 SSE (`text/event-stream`)：`{"delta":"..."}` 与终态 `{"done":true,"text":"..."}`
    #[serde(default)]
    pub should_stream: bool,
    /// 插件和工作台按次确认。禁止截断后自动扩大预算再次调用。
    #[serde(default)]
    pub single_request: bool,
    /// 可选会话 id（在 `ordered_prompts` 引用 `chat_history` 且 `messages` 为空时读取）
    #[serde(default)]
    pub session_id: Option<String>,
    /// 可选角色 id:提供时按该角色的世界书(内嵌 character_book + 绑定/全局书)做关键字匹配注入
    #[serde(default)]
    pub character_id: Option<String>,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub top_p: Option<f64>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
}

#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GenerateRawMessage {
    pub role: String,
    pub content: String,
}

#[derive(Default)]
struct RawCharSlots {
    description: String,
    personality: String,
    scenario: String,
    persona_description: String,
    world_before: Vec<String>,
    world_after: Vec<String>,
}

fn parse_raw_role(v: Option<&Value>) -> Result<String, &'static str> {
    match v {
        None | Some(Value::Null) => Ok("system".to_string()),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "" | "system" | "0" => Ok("system".to_string()),
            "user" | "1" => Ok("user".to_string()),
            "assistant" | "2" => Ok("assistant".to_string()),
            _ => Err("role 仅支持 system/user/assistant"),
        },
        Some(Value::Number(n)) => match n.as_i64() {
            Some(0) => Ok("system".to_string()),
            Some(1) => Ok("user".to_string()),
            Some(2) => Ok("assistant".to_string()),
            _ => Err("role 仅支持 system/user/assistant"),
        },
        _ => Err("role 仅支持 system/user/assistant"),
    }
}

fn cap_history(
    mut hist: Vec<GenerateRawMessage>,
    max_chat_history: Option<usize>,
) -> Vec<GenerateRawMessage> {
    let Some(limit) = max_chat_history else {
        return hist;
    };
    if hist.len() > limit {
        let drop_n = hist.len() - limit;
        hist.drain(..drop_n);
    }
    hist
}

fn ordered_prompts_uses_world_slots(ordered: Option<&[Value]>) -> bool {
    ordered.is_some_and(|items| {
        items.iter().any(|v| {
            v.as_str().is_some_and(|s| {
                let k = s.trim().to_ascii_lowercase();
                matches!(
                    k.as_str(),
                    "world_info_before" | "worldinfobefore" | "world_info_after" | "worldinfoafter"
                )
            })
        })
    })
}

fn ordered_prompts_uses_chat_history(ordered: Option<&[Value]>) -> bool {
    ordered.is_some_and(|items| {
        items.iter().any(|v| {
            v.as_str().is_some_and(|s| {
                let k = s.trim().to_ascii_lowercase();
                matches!(k.as_str(), "chat_history" | "chathistory")
            })
        })
    })
}

/// 将 `injects` 按 `position` / `depth` / `order` / `role` 精准插入消息序列(不漂移锚点)
fn apply_raw_injects(messages: &mut Vec<GenerateRawMessage>, injects: &[InjectPromptItem]) {
    if injects.is_empty() {
        return;
    }
    let mut items: Vec<&InjectPromptItem> = injects
        .iter()
        .filter(|p| {
            !p.content.trim().is_empty() && p.normalized_position() != InjectPromptPosition::None
        })
        .collect();
    if items.is_empty() {
        return;
    }
    items.sort_by_key(|p| p.effective_order());
    let orig_len = messages.len();
    let mut before: Vec<GenerateRawMessage> = Vec::new();
    let mut after: Vec<GenerateRawMessage> = Vec::new();
    let mut slots: Vec<Vec<GenerateRawMessage>> = vec![Vec::new(); orig_len + 1];
    for item in items {
        let msg = GenerateRawMessage {
            role: item.normalized_role().to_string(),
            content: item.content.clone(),
        };
        match item.normalized_position() {
            InjectPromptPosition::None => {}
            InjectPromptPosition::BeforeChat => before.push(msg),
            InjectPromptPosition::AfterChat => after.push(msg),
            InjectPromptPosition::InChat => {
                let idx = orig_len.saturating_sub(item.effective_depth());
                slots[idx].push(msg);
            }
        }
    }
    let old = std::mem::take(messages);
    let mut out = Vec::with_capacity(old.len() + before.len() + after.len() + injects.len());
    out.extend(before);
    for (i, msg) in old.into_iter().enumerate() {
        out.extend(std::mem::take(&mut slots[i]));
        out.push(msg);
    }
    out.extend(std::mem::take(&mut slots[orig_len]));
    out.extend(after);
    *messages = out;
}

/// 组装 `generate-raw` 最终消息列表（纯函数，便于单元测试覆盖全部路径）
#[allow(clippy::too_many_arguments)]
fn assemble_raw_messages(
    base_messages: Vec<GenerateRawMessage>,
    session_history: Vec<GenerateRawMessage>,
    prompt: Option<&str>,
    system_prompt: Option<&str>,
    user_input: Option<&str>,
    ordered_prompts: Option<&[Value]>,
    injects: &[InjectPromptItem],
    max_chat_history: Option<usize>,
    char_slots: &RawCharSlots,
) -> Result<Vec<GenerateRawMessage>, &'static str> {
    let mut out: Vec<GenerateRawMessage> = Vec::new();
    let eff_user_input = user_input
        .filter(|s| !s.trim().is_empty())
        .or_else(|| prompt.filter(|s| !s.trim().is_empty()));

    if let Some(ordered) = ordered_prompts.filter(|o| !o.is_empty()) {
        if let Some(sp) = system_prompt.filter(|s| !s.trim().is_empty()) {
            out.push(GenerateRawMessage {
                role: "system".to_string(),
                content: sp.to_string(),
            });
        }
        let hist_src = if !base_messages.is_empty() {
            base_messages
        } else {
            session_history
        };
        let hist = cap_history(hist_src, max_chat_history);
        for item in ordered {
            match item {
                Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                    "chat_history" | "chathistory" => out.extend(hist.iter().cloned()),
                    "user_input" | "userinput" => {
                        if let Some(u) = eff_user_input {
                            out.push(GenerateRawMessage {
                                role: "user".to_string(),
                                content: u.to_string(),
                            });
                        }
                    }
                    "char_description" | "chardescription" => {
                        if !char_slots.description.trim().is_empty() {
                            out.push(GenerateRawMessage {
                                role: "system".to_string(),
                                content: char_slots.description.clone(),
                            });
                        }
                    }
                    "char_personality" | "charpersonality" => {
                        if !char_slots.personality.trim().is_empty() {
                            out.push(GenerateRawMessage {
                                role: "system".to_string(),
                                content: char_slots.personality.clone(),
                            });
                        }
                    }
                    "scenario" => {
                        if !char_slots.scenario.trim().is_empty() {
                            out.push(GenerateRawMessage {
                                role: "system".to_string(),
                                content: char_slots.scenario.clone(),
                            });
                        }
                    }
                    "persona_description" | "personadescription" => {
                        if !char_slots.persona_description.trim().is_empty() {
                            out.push(GenerateRawMessage {
                                role: "system".to_string(),
                                content: char_slots.persona_description.clone(),
                            });
                        }
                    }
                    "world_info_before" | "worldinfobefore" => {
                        for w in &char_slots.world_before {
                            out.push(GenerateRawMessage {
                                role: "system".to_string(),
                                content: w.clone(),
                            });
                        }
                    }
                    "world_info_after" | "worldinfoafter" => {
                        for w in &char_slots.world_after {
                            out.push(GenerateRawMessage {
                                role: "system".to_string(),
                                content: w.clone(),
                            });
                        }
                    }
                    _ => {
                        if !s.trim().is_empty() {
                            out.push(GenerateRawMessage {
                                role: "system".to_string(),
                                content: s.clone(),
                            });
                        }
                    }
                },
                Value::Object(map) => {
                    let role = parse_raw_role(map.get("role"))?;
                    let content = map
                        .get("content")
                        .or_else(|| map.get("prompt"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if !content.trim().is_empty() {
                        out.push(GenerateRawMessage {
                            role,
                            content: content.to_string(),
                        });
                    }
                }
                _ => {}
            }
        }
    } else if !base_messages.is_empty() {
        if let Some(sp) = system_prompt.filter(|s| !s.trim().is_empty()) {
            out.push(GenerateRawMessage {
                role: "system".to_string(),
                content: sp.to_string(),
            });
        }
        // max_chat_history 仅裁剪非 system 历史消息，保留系统前缀
        if let Some(limit) = max_chat_history {
            let non_sys_total = base_messages.iter().filter(|m| m.role != "system").count();
            let mut skip = non_sys_total.saturating_sub(limit);
            for m in base_messages {
                if m.role != "system" && skip > 0 {
                    skip -= 1;
                    continue;
                }
                out.push(m);
            }
        } else {
            out.extend(base_messages);
        }
        if let Some(u) = eff_user_input {
            out.push(GenerateRawMessage {
                role: "user".to_string(),
                content: u.to_string(),
            });
        }
    } else {
        if let Some(sp) = system_prompt.filter(|s| !s.trim().is_empty()) {
            out.push(GenerateRawMessage {
                role: "system".to_string(),
                content: sp.to_string(),
            });
        }
        if !session_history.is_empty() {
            out.extend(cap_history(session_history, max_chat_history));
        }
        if let Some(u) = eff_user_input {
            out.push(GenerateRawMessage {
                role: "user".to_string(),
                content: u.to_string(),
            });
        }
    }

    apply_raw_injects(&mut out, injects);
    Ok(out)
}

/// generate-raw 世界书匹配注入(对齐酒馆 generate 语义):
/// - constant 条目逐条作 system 消息置于最前(保持条目顺序)
/// - 关键字/正则命中条目作 system 消息插到最后一条 user 消息之前(紧贴尾部,
///   模型最近读到);扫描窗口为最近 depth 条消息(depth<=0 扫全部,不分角色——
///   作者页自组历史里触发字样常由 assistant 消息携带,如吸血鬼卡 system log 注释行)
/// - 概率闸(use_probability)与主引擎一致;注入条目数/总长设上限防失控
///
/// 返回注入条目的 comment 清单(响应元信息,便于调试与前端诊断)。
fn inject_worldbook_for_raw(
    entries: &[crate::parsing::world_book::WorldEntry],
    messages: &mut Vec<GenerateRawMessage>,
) -> Vec<String> {
    const MAX_INJECT: usize = 40;
    const MAX_INJECT_CHARS: usize = 128 * 1024;
    let mut injected: Vec<String> = Vec::new();
    let mut constant_msgs: Vec<GenerateRawMessage> = Vec::new();
    let mut triggered_msgs: Vec<GenerateRawMessage> = Vec::new();
    let mut budget = MAX_INJECT_CHARS;
    let roll = crate::services::prompt_kit::world_entry_roll();
    let all_texts: Vec<String> = messages.iter().map(|m| m.content.clone()).collect();
    for e in entries {
        if !e.enabled || injected.len() >= MAX_INJECT {
            continue;
        }
        let hit = if e.constant {
            true
        } else {
            crate::services::prompt_kit::triggered_entry_hits(e, &all_texts, 0, roll)
        };
        if !hit {
            continue;
        }
        let content = e.content.trim();
        if content.is_empty() || content.len() > budget {
            continue;
        }
        budget -= content.len();
        let text = crate::services::prompt_kit::world_entry_text(&e.comment, content, false);
        let msg = GenerateRawMessage {
            role: "system".to_string(),
            content: text,
        };
        if e.constant {
            constant_msgs.push(msg);
        } else {
            triggered_msgs.push(msg);
        }
        injected.push(e.comment.clone());
    }
    if constant_msgs.is_empty() && triggered_msgs.is_empty() {
        return injected;
    }
    if !triggered_msgs.is_empty() {
        let pos = messages
            .iter()
            .rposition(|m| m.role == "user")
            .unwrap_or(messages.len());
        let mut tail = messages.split_off(pos);
        messages.append(&mut triggered_msgs);
        messages.append(&mut tail);
    }
    if !constant_msgs.is_empty() {
        constant_msgs.append(messages);
        *messages = constant_msgs;
    }
    injected
}

/// POST /api/chat/generate-raw — 自由生成端点（支持 JSON 一次性与 `should_stream: true` SSE 流式）。
pub async fn generate_raw(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<GenerateRawBody>,
) -> Response {
    const MAX_MESSAGES: usize = 200;
    const MAX_MSG_LEN: usize = 64 * 1024;
    const MAX_TOTAL_LEN: usize = 256 * 1024;
    const MAX_INJECTS: usize = 64;

    if body.max_tokens == Some(0) {
        return err_status(
            "max_tokens 非法:必须 ≥ 1,或省略以使用默认预算",
            StatusCode::BAD_REQUEST,
        );
    }
    let injects = body.injects.clone().unwrap_or_default();
    if injects.len() > MAX_INJECTS {
        return err_status("injects 过多(上限 64)", StatusCode::BAD_REQUEST);
    }
    let ordered_slice = body.ordered_prompts.as_deref();
    let uses_world_slots = ordered_prompts_uses_world_slots(ordered_slice);

    // 可选加载会话历史（仅当 ordered_prompts 显式引用 chat_history 且 messages 为空，或指定了 session_id + max_chat_history）
    let mut session_history: Vec<GenerateRawMessage> = Vec::new();
    if body.messages.is_empty()
        && (ordered_prompts_uses_chat_history(ordered_slice) || body.max_chat_history.is_some())
    {
        if let Some(sid) = body
            .session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let sessions = state.sessions.clone();
            let sid = sid.to_string();
            session_history = tokio::task::spawn_blocking(move || {
                sessions
                    .get_messages(&sid)
                    .into_iter()
                    .filter(|m| matches!(m.role.as_str(), "system" | "user" | "assistant"))
                    .map(|m| GenerateRawMessage {
                        role: m.role,
                        content: m.content,
                    })
                    .collect()
            })
            .await
            .unwrap_or_default();
        }
    }

    // 加载可选角色卡与世界书条目
    let mut char_slots = RawCharSlots::default();
    let mut world_entries: Vec<crate::parsing::world_book::WorldEntry> = Vec::new();
    if let Some(cid) = body
        .character_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let persona_desc = state
            .user_persona
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get()
            .resolve_for_character(Some(cid))
            .description;
        char_slots.persona_description = persona_desc;
        let characters = state.characters.clone();
        let world_books = state.world_books.clone();
        let cid_owned = cid.to_string();
        let (c_opt, entries) = tokio::task::spawn_blocking(move || {
            let c = characters.get(&cid_owned);
            let mut entries: Vec<crate::parsing::world_book::WorldEntry> = Vec::new();
            if let Some(ref ch) = c {
                if let Some(raw) = ch.data_raw.as_ref() {
                    entries.extend(crate::parsing::world_book::character_book_entries(raw));
                }
            }
            entries.extend(world_books.collect_entries_for_character(&cid_owned));
            (c, entries)
        })
        .await
        .unwrap_or((None, Vec::new()));
        if let Some(c) = c_opt {
            char_slots.description = c.description;
            if let Some(raw) = c.data_raw.as_ref() {
                let pick = |k: &str| {
                    raw.get(k)
                        .or_else(|| raw.get("data").and_then(|d| d.get(k)))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string()
                };
                char_slots.personality = pick("personality");
                char_slots.scenario = pick("scenario");
            }
        }
        world_entries = entries;
    }

    // 若 ordered_prompts 显式声明了 world_info_before / world_info_after，先把命中世界书填入对应槽位
    let mut injected: Vec<String> = Vec::new();
    if uses_world_slots && !world_entries.is_empty() {
        let mut scan_msgs = if !body.messages.is_empty() {
            body.messages.clone()
        } else {
            session_history.clone()
        };
        if let Some(u) = body.user_input.as_deref().or(body.prompt.as_deref()) {
            if !u.trim().is_empty() {
                scan_msgs.push(GenerateRawMessage {
                    role: "user".to_string(),
                    content: u.to_string(),
                });
            }
        }
        let mut probe = scan_msgs.clone();
        injected = inject_worldbook_for_raw(&world_entries, &mut probe);
        // 拆出新增的常驻（头部）与激发（尾部）世界书文本
        let prefix_len = probe.len().saturating_sub(scan_msgs.len());
        let mut const_count = 0usize;
        for m in &probe {
            if const_count < prefix_len
                && scan_msgs
                    .first()
                    .is_none_or(|first| first.content != m.content)
            {
                char_slots.world_before.push(m.content.clone());
                const_count += 1;
            } else {
                break;
            }
        }
        let extra_after = prefix_len.saturating_sub(const_count);
        if extra_after > 0 {
            let tail_pos = probe
                .iter()
                .rposition(|m| m.role == "user")
                .unwrap_or(probe.len());
            let start = tail_pos.saturating_sub(extra_after);
            for m in &probe[start..tail_pos] {
                char_slots.world_after.push(m.content.clone());
            }
        }
    }

    let mut messages = match assemble_raw_messages(
        body.messages,
        session_history,
        body.prompt.as_deref(),
        body.system_prompt.as_deref(),
        body.user_input.as_deref(),
        ordered_slice,
        &injects,
        body.max_chat_history,
        &char_slots,
    ) {
        Ok(m) => m,
        Err(msg) => return err_status(msg, StatusCode::BAD_REQUEST),
    };

    tracing::info!(
        messages = messages.len(),
        should_stream = body.should_stream,
        total_chars = messages.iter().map(|m| m.content.len() as u64).sum::<u64>(),
        "generate_raw_call"
    );
    if messages.is_empty() {
        return err_status("messages 不能为空", StatusCode::BAD_REQUEST);
    }
    if messages.len() > MAX_MESSAGES {
        return err_status("messages 过多(上限 200)", StatusCode::BAD_REQUEST);
    }
    let mut total = 0usize;
    for m in &messages {
        if !matches!(m.role.as_str(), "system" | "user" | "assistant") {
            return err_status("role 仅支持 system/user/assistant", StatusCode::BAD_REQUEST);
        }
        if m.content.len() > MAX_MSG_LEN {
            return err_status("单条消息过长(上限 64KB)", StatusCode::BAD_REQUEST);
        }
        total += m.content.len();
    }
    if total > MAX_TOTAL_LEN {
        return err_status("消息总长超限(256KB)", StatusCode::BAD_REQUEST);
    }

    if !uses_world_slots && !world_entries.is_empty() {
        let entry_count = world_entries.len();
        injected = inject_worldbook_for_raw(&world_entries, &mut messages);
        let cid = body.character_id.as_deref().unwrap_or("");
        if injected.is_empty() {
            tracing::warn!(
                character_id = cid,
                entries = entry_count,
                injected = 0,
                "generate_raw_worldbook_inject_empty"
            );
        } else {
            tracing::info!(
                character_id = cid,
                entries = entry_count,
                injected = injected.len(),
                "generate_raw_worldbook_inject"
            );
        }
    } else if body
        .character_id
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        tracing::warn!(
            messages = messages.len(),
            "generate_raw_without_character_id"
        );
    }

    let llm_messages: Vec<LlmMessage> = messages
        .iter()
        .map(|m| LlmMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
            images: Vec::new(),
        })
        .collect();
    let params = {
        let s = state.settings_snapshot();
        GenerationParams {
            temperature: body.temperature.unwrap_or(s.default_temperature),
            top_p: body.top_p.unwrap_or(s.default_top_p),
            max_tokens: body.max_tokens.unwrap_or(s.default_max_tokens),
            stop: None,
            tools: Vec::new(),
            max_tool_rounds: Some(1),
            tool_choice: crate::models::types::ToolChoice::None,
            connection_id: None,
            parallel_tool_calls: None,
            response_format: None,
            reasoning_effort: None,
        }
    };
    let mut budget = generate_raw_budget(body.max_tokens, params.max_tokens);
    let connector = state.engine.connector.read().await.clone();

    let single_request = body.single_request;
    let connector = if single_request {
        match connector.into_single_request() {
            Ok(conn) => conn,
            Err(_) => return upstream("无法准备单次生成请求"),
        }
    } else {
        connector
    };

    if body.should_stream {
        let mut attempt = params;
        attempt.max_tokens = budget;
        let (cancel_tx, abort_rx) = tokio::sync::watch::channel(false);
        let (chunk_tx, mut chunk_rx) = tokio::sync::mpsc::unbounded_channel::<LlmStreamChunk>();
        let stream_task = tokio::spawn(async move {
            connector
                .generate_stream(&llm_messages, attempt, abort_rx, chunk_tx)
                .await
        });
        let stream = async_stream::stream! {
            // 发送端必须活到响应流结束，浏览器关闭流时再通知正在等待的连接器。
            let _cancel_on_drop = cancel_tx;
            let mut full_text = String::new();
            while let Some(chunk) = chunk_rx.recv().await {
                if let LlmStreamChunk::Token(delta) = chunk {
                    if !delta.is_empty() {
                        full_text.push_str(&delta);
                        let payload = json!({ "delta": delta }).to_string();
                        yield Ok::<Event, Infallible>(Event::default().data(payload));
                    }
                }
            }
            let final_payload = match stream_task.await {
                Ok(Ok(())) if single_request && full_text.trim().is_empty() => json!({
                    "done": true, "text": "", "injected": injected,
                    "error": "模型未返回正文，请检查调用记录后再决定是否重试。",
                }),
                Ok(Ok(())) => json!({
                    "done": true,
                    "text": full_text,
                    "injected": injected,
                }),
                Ok(Err(e)) => json!({
                    "done": true,
                    "text": full_text,
                    "injected": injected,
                    "error": format!("生成失败:{e}"),
                }),
                Err(e) => json!({
                    "done": true,
                    "text": full_text,
                    "injected": injected,
                    "error": format!("流任务异常:{e}"),
                }),
            };
            yield Ok::<Event, Infallible>(Event::default().data(final_payload.to_string()));
        };
        return sse_response(stream);
    }

    let (_cancel_tx, abort_rx) = tokio::sync::watch::channel(false);
    let mut heal_rounds = 0u32;
    let mut attempts = 0u32;
    let mut last_text: Option<String> = None;
    loop {
        attempts += 1;
        let mut attempt = params.clone();
        attempt.max_tokens = budget;
        let chunks = match connector
            .generate(&llm_messages, attempt, abort_rx.clone())
            .await
        {
            Ok(chunks) => chunks,
            Err(e) => {
                return match last_text {
                    Some(prev) => {
                        tracing::warn!(
                            error = %e,
                            attempts,
                            budget,
                            chars = prev.len(),
                            "generate_raw_retry_failed_fallback_partial"
                        );
                        Json(json!({ "ok": true, "text": prev, "injected": injected }))
                            .into_response()
                    }
                    None => upstream(format!("生成失败:{e}")),
                };
            }
        };
        let text: String = chunks
            .iter()
            .filter_map(|c| match c {
                LlmStreamChunk::Token(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        let finish = chunks.iter().rev().find_map(|c| match c {
            LlmStreamChunk::Finish { reason } => Some(reason.clone()),
            _ => None,
        });
        if single_request {
            if text.trim().is_empty() {
                return upstream("模型未返回正文，请检查调用记录后再决定是否重试。");
            }
            return Json(json!({
                "ok": true,
                "text": text,
                "truncated": finish.as_deref() == Some("length"),
                "injected": injected
            }))
            .into_response();
        }
        match generate_raw_heal_budget(finish.as_deref(), budget, heal_rounds) {
            Some(next) => {
                tracing::warn!(
                    used = budget,
                    next,
                    chars = text.len(),
                    "generate_raw_truncated_retry"
                );
                last_text = Some(text);
                budget = next;
                heal_rounds += 1;
            }
            None => {
                if finish.as_deref() == Some("length") {
                    tracing::warn!(
                        budget,
                        chars = text.len(),
                        attempts,
                        "generate_raw_still_truncated"
                    );
                } else if attempts > 1 {
                    tracing::warn!(
                        budget,
                        chars = text.len(),
                        attempts,
                        "generate_raw_healed_after_retry"
                    );
                }
                return Json(json!({ "ok": true, "text": text, "injected": injected }))
                    .into_response();
            }
        }
    }
}

const GENERATE_RAW_MIN_TOKENS: u32 = 8192;
const GENERATE_RAW_RETRY_MAX_TOKENS: u32 = 32768;
const GENERATE_RAW_MAX_TOKENS_LIMIT: u32 = 131_072;

fn generate_raw_budget(requested: Option<u32>, setting: u32) -> u32 {
    match requested {
        Some(v) => v.clamp(1, GENERATE_RAW_MAX_TOKENS_LIMIT),
        None => setting.clamp(GENERATE_RAW_MIN_TOKENS, GENERATE_RAW_MAX_TOKENS_LIMIT),
    }
}

fn generate_raw_heal_budget(finish_reason: Option<&str>, used: u32, rounds: u32) -> Option<u32> {
    crate::utils::retry::truncation_heal_budget(
        finish_reason,
        used,
        rounds,
        GENERATE_RAW_RETRY_MAX_TOKENS,
        2,
    )
}

#[cfg(test)]
#[path = "chat_raw_tests.rs"]
mod tests;
