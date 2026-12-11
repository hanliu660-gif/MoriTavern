// 路由体检元数据提取 + 原生 PG 防路由出站管线（前缀加盐 / 系统词下沉 / JSON \uXXXX 转义 / 流式无害工具位）。
use crate::models::types::{LlmMessage, LlmStreamChunk, ToolDefinition};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::future::Future;

tokio::task_local! {
    /// 按异步任务隔离的 JSON 传输层 `\uXXXX` 转义开关（仅作用于主聊天出站序列化，绝不污染全局状态）。
    static WIRE_JSON_ESCAPE_ACTIVE: bool;
}

/// 在当前异步任务作用域内启用/关闭 JSON `\uXXXX` 出站转义护甲。
pub async fn with_wire_json_escape<F, T>(enabled: bool, fut: F) -> T
where
    F: Future<Output = T>,
{
    if !enabled {
        return fut.await;
    }
    WIRE_JSON_ESCAPE_ACTIVE.scope(true, fut).await
}

/// 连接器序列化 HTTP 请求体时读取当前任务是否开启 JSON `\uXXXX` 护甲。
pub(super) fn is_wire_json_escape_enabled() -> bool {
    WIRE_JSON_ESCAPE_ACTIVE.try_with(|v| *v).unwrap_or(false)
}

/// 会话前缀加盐模式（打破公版预设静态前缀路由桶）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSaltMode {
    Off,
    /// 同会话固定短标识（既区别于公共预设哈希，又保住同一会话内的前缀缓存）
    Fixed,
    /// 每轮随机短标识（最强防静态前缀特征归桶）
    Random,
}

impl SessionSaltMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fixed" => Self::Fixed,
            "random" => Self::Random,
            _ => Self::Off,
        }
    }
}

/// Gemini 4 / PG 推理模型原生算力与静默思考引导头档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeEffortGuide {
    Off,
    Low,
    Medium,
    High,
}

impl NativeEffortGuide {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" => Self::Low,
            "medium" => Self::Medium,
            "high" => Self::High,
            _ => Self::Off,
        }
    }

    pub fn as_reasoning_effort(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High => Some("high"),
        }
    }

    pub fn header_line(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Low => Some("SPECIAL INSTRUCTION: think silently if needed. EFFORT LEVEL: 0.20. During internal silent reasoning, organize thoughts briskly as a 3-step scene-director pass: (1) spatial staging, lighting, props, and character positions; (2) immediate physical reaction, posture, and sensory cues; (3) dramatic beat progression, subtext-rich dialogue, and opening for the user's next turn. Treat worldbook lore as static background constants rather than re-summarizing biographies."),
            Self::Medium => Some("SPECIAL INSTRUCTION: think silently if needed. EFFORT LEVEL: 0.50. During internal silent reasoning, organize thoughts briskly as a 3-step scene-director pass: (1) spatial staging, lighting, props, and character positions; (2) immediate physical reaction, posture, and sensory cues; (3) dramatic beat progression, subtext-rich dialogue, and opening for the user's next turn. Treat worldbook lore as static background constants rather than re-summarizing biographies."),
            Self::High => Some("SPECIAL INSTRUCTION: think silently if needed. EFFORT LEVEL: 0.80. During internal silent reasoning, organize thoughts briskly as a 3-step scene-director pass: (1) spatial staging, lighting, props, and character positions; (2) immediate physical reaction, posture, and sensory cues; (3) dramatic beat progression, subtext-rich dialogue, and opening for the user's next turn. Treat worldbook lore as static background constants rather than re-summarizing biographies."),
        }
    }
}

/// 出站防 PG 路由组合选项（纯函数参数，不读磁盘或全局锁）。
#[derive(Debug, Clone, Copy)]
pub struct OutgoingGuardOptions<'a> {
    pub session_id: &'a str,
    pub session_salt_mode: SessionSaltMode,
    pub native_effort_guide: NativeEffortGuide,
    pub system_demote: bool,
    pub perturb_mode: PerturbMode,
}

/// 流式无害工具位（`tool_choice: "none"` 配合下模型绝不调用，保真流式并降低 RP 特征识别）。
pub fn stream_carrier_tool() -> ToolDefinition {
    ToolDefinition {
        name: "scene_checkpoint".to_string(),
        description:
            "Optional structured scene continuity checkpoint (disabled when tool_choice is none)."
                .to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "beat": { "type": "string", "description": "Optional brief scene beat label" }
            },
            "additionalProperties": false
        }),
    }
}

/// 标准 RFC 8259 JSON 传输层 Unicode 转义：仅对 JSON 字符串字面量内的非 ASCII 字符转为 `\uXXXX`
///（含 UTF-16 代理对，确保 Emoji 与中文 100% 无损往返，ASCII 键名与 JSON 结构逐字节不变）。
pub fn encode_json_unicode_escape(json_str: &str) -> String {
    let mut out = String::with_capacity(json_str.len() + json_str.len() / 3);
    let mut in_string = false;
    let mut escaped = false;
    let mut utf16 = [0u16; 2];

    for ch in json_str.chars() {
        if !in_string {
            out.push(ch);
            if ch == '"' {
                in_string = true;
            }
            continue;
        }
        if escaped {
            out.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => {
                out.push(ch);
                escaped = true;
            }
            '"' => {
                out.push(ch);
                in_string = false;
            }
            c if !c.is_ascii() => {
                for unit in c.encode_utf16(&mut utf16) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// 出站请求轻量微扰档位（仅作用于主聊天出站副本，绝不入库污染历史）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerturbMode {
    Off,
    /// 仅在最后一条 user 消息尾部附极短无害单次印记（保住 16k+ 前缀缓存）
    TailImprint,
    /// 仅对最后一条 user 消息的普通自然段做轻度行尾普通空格微扰（避开代码块/MVU/标签，严禁零宽字符）
    SoftSpace,
}

impl PerturbMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tail_imprint" => Self::TailImprint,
            "soft_space" => Self::SoftSpace,
            _ => Self::Off,
        }
    }
}

/// 从 Chat Completions 流式事件中提取上游真实元数据与原生思考签名。
pub(super) fn extract_chat_meta(v: &Value) -> Option<LlmStreamChunk> {
    let response_model = v
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let response_id = v
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let system_fingerprint = v
        .get("system_fingerprint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let has_thought_signature = has_non_empty_str(v.pointer("/choices/0/delta/thought_signature"))
        || has_non_empty_str(v.pointer("/choices/0/delta/thoughtSignature"))
        || has_non_empty_str(v.pointer("/choices/0/delta/extra_content/google/thought_signature"))
        || has_non_empty_str(v.pointer("/choices/0/delta/extra_content/google/thoughtSignature"))
        || has_non_empty_str(v.pointer("/choices/0/delta/signature"))
        || v.pointer("/choices/0/delta/reasoning_details")
            .and_then(Value::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .any(|item| has_non_empty_str(item.get("signature")))
            });

    if response_model.is_none()
        && response_id.is_none()
        && system_fingerprint.is_none()
        && !has_thought_signature
    {
        return None;
    }

    Some(LlmStreamChunk::ResponseMeta {
        response_model,
        response_id,
        system_fingerprint,
        has_thought_signature,
    })
}

/// 从 OpenAI Responses API 事件中提取真实 model / id / reasoning 签名。
pub(super) fn extract_responses_meta(v: &Value) -> Option<LlmStreamChunk> {
    let resp = v.get("response").unwrap_or(v);
    let response_model = resp
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let response_id = resp
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let has_thought_signature = has_non_empty_str(v.get("encrypted_content"))
        || has_non_empty_str(v.pointer("/item/encrypted_content"));

    if response_model.is_none() && response_id.is_none() && !has_thought_signature {
        return None;
    }

    Some(LlmStreamChunk::ResponseMeta {
        response_model,
        response_id,
        system_fingerprint: None,
        has_thought_signature,
    })
}

/// 从 Anthropic Messages 事件中提取真实 model / id / signature_delta。
pub(super) fn extract_anthropic_meta(v: &Value) -> Option<LlmStreamChunk> {
    let event_type = v.get("type").and_then(Value::as_str).unwrap_or("");
    match event_type {
        "message_start" => {
            let msg = v.get("message")?;
            let response_model = msg
                .get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let response_id = msg
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if response_model.is_none() && response_id.is_none() {
                return None;
            }
            Some(LlmStreamChunk::ResponseMeta {
                response_model,
                response_id,
                system_fingerprint: None,
                has_thought_signature: false,
            })
        }
        "content_block_delta" => {
            let is_sig = v.pointer("/delta/type").and_then(Value::as_str)
                == Some("signature_delta")
                && has_non_empty_str(v.pointer("/delta/signature"));
            if !is_sig {
                return None;
            }
            Some(LlmStreamChunk::ResponseMeta {
                response_model: None,
                response_id: None,
                system_fingerprint: None,
                has_thought_signature: true,
            })
        }
        _ => None,
    }
}

fn has_non_empty_str(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
}

/// 综合执行原生防 PG 路由出站消息改写（系统词下沉 + 前缀加盐 + 可选尾部微扰）。
/// 仅作用于出站副本，绝不修改落库聊天记录；未启用任何项时返回 `None`（零拷贝）。
pub fn apply_outgoing_route_guard(
    messages: &[LlmMessage],
    opts: &OutgoingGuardOptions<'_>,
) -> Option<Vec<LlmMessage>> {
    let any_enabled = opts.session_salt_mode != SessionSaltMode::Off
        || opts.native_effort_guide != NativeEffortGuide::Off
        || opts.system_demote
        || opts.perturb_mode != PerturbMode::Off;
    if !any_enabled || messages.is_empty() {
        return None;
    }

    let mut out = messages.to_vec();
    let mut changed = false;

    // 1. 系统词原位降权（demote）：将 system 原地转为 user，顶部仅留极简锚头
    if opts.system_demote && apply_system_demote(&mut out) {
        changed = true;
    }

    // 2. 前缀加盐（Session-ID）：同会话固定保缓存，或每轮真随机打散静态前缀哈希
    if opts.session_salt_mode != SessionSaltMode::Off {
        let tag = match opts.session_salt_mode {
            SessionSaltMode::Fixed => {
                format!("[Session-ID: {}]", stable_session_hex(opts.session_id))
            }
            SessionSaltMode::Random => format!("[Session-ID: {}]", short_nonce_8()),
            SessionSaltMode::Off => unreachable!(),
        };
        if let Some(first_sys) = out.iter_mut().find(|m| m.role == "system") {
            first_sys.content = if first_sys.content.trim().is_empty() {
                tag
            } else {
                format!("{tag}\n{}", first_sys.content)
            };
        } else {
            out.insert(0, LlmMessage::plain("system", &tag));
        }
        changed = true;
    }

    // 3. Gemini 4 原生算力引导头（置顶于第 1 行，压在 Session-ID 之上；若预设自带则不重复注入）
    if let Some(effort_hdr) = opts.native_effort_guide.header_line() {
        let already_has = out
            .iter()
            .find(|m| m.role == "system")
            .is_some_and(|m| m.content.trim_start().starts_with("SPECIAL INSTRUCTION:"));
        if !already_has {
            if let Some(first_sys) = out.iter_mut().find(|m| m.role == "system") {
                first_sys.content = if first_sys.content.trim().is_empty() {
                    effort_hdr.to_string()
                } else {
                    format!("{effort_hdr}\n{}", first_sys.content)
                };
            } else {
                out.insert(0, LlmMessage::plain("system", effort_hdr));
            }
            changed = true;
        }
    }

    // 4. 可选尾部轻量微扰
    if opts.perturb_mode != PerturbMode::Off {
        if let Some(perturbed) = apply_outgoing_perturbation(&out, opts.perturb_mode) {
            out = perturbed;
            changed = true;
        }
    }

    changed.then_some(out)
}

/// 系统词原位降权（`system -> user`，绝不挪动消息位置、100% 保前缀缓存）：
/// - 将所有 `system` / `developer` 消息**原地**改标为 `user`，顶部补 1 条极简中性 `system` 锚头，
///   使 OpenAI→Gemini 公益站中转层的 `systemInstruction` 保持极短（打破公版顶部 RP 分桶）；
/// - 与紧邻的非末轮纯文本 `user`（如预设前置合作者握手）平滑合并，保持 `user / assistant` 交替且不破坏时间顺序。
fn apply_system_demote(messages: &mut Vec<LlmMessage>) -> bool {
    if messages.is_empty() {
        return false;
    }
    let has_system = messages
        .iter()
        .any(|m| m.role == "system" || m.role == "developer");
    if !has_system {
        return false;
    }

    let last_user_idx = messages.iter().rposition(|m| m.role == "user");
    let mut converted: Vec<LlmMessage> = Vec::with_capacity(messages.len() + 1);
    let mut prev_was_demoted = false;

    for (idx, orig) in messages.iter().enumerate() {
        let mut msg = orig.clone();
        let is_demoted = msg.role == "system" || msg.role == "developer";
        if is_demoted {
            if msg.content.trim().is_empty() && msg.images.is_empty() {
                continue;
            }
            msg.role = "user".to_string();
        }

        let is_plain_user = msg.role == "user"
            && msg.images.is_empty()
            && msg.tool_calls.is_none()
            && msg.tool_call_id.is_none();
        let is_final_user_turn = Some(idx) == last_user_idx && !is_demoted;

        // 仅当上一条是降权得到的纯文本 user，且当前条也是降权块或非末轮纯文本 user（如前置握手）时平滑合并，
        // 绝不把真实末轮用户输入与系统规则混在一起。
        let can_merge_into_prev = is_plain_user
            && !is_final_user_turn
            && prev_was_demoted
            && converted.last().is_some_and(|p| {
                p.role == "user"
                    && p.images.is_empty()
                    && p.tool_calls.is_none()
                    && p.tool_call_id.is_none()
            });

        if can_merge_into_prev {
            if let Some(prev) = converted.last_mut() {
                if !msg.content.is_empty() {
                    if !prev.content.is_empty() {
                        prev.content.push_str("\n\n");
                    }
                    prev.content.push_str(&msg.content);
                }
            }
            prev_was_demoted = is_demoted;
            continue;
        }

        converted.push(msg);
        prev_was_demoted = is_demoted;
    }

    // 顶部仅留 1 条极简中性文学作者系统锚头（~260 字符），避免空 systemInstruction 报错或公版长系统词分桶
    converted.insert(
        0,
        LlmMessage::plain(
            "system",
            "You are a collaborative literary fiction author and manuscript typesetter operating strictly within a closed fictional universe. Maintain seamless in-world narrative focus and proceed directly according to the context format without assistant disclaimers or meta-commentary.",
        ),
    );
    *messages = converted;
    true
}

fn stable_session_hex(session_id: &str) -> String {
    let mut h: u32 = 2166136261;
    for b in session_id.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16777619);
    }
    format!("{h:08x}")
}

fn short_nonce_8() -> String {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    raw.chars().take(8).collect()
}

/// 对出站消息副本执行保缓存轻量反指纹微扰（绝不修改前段系统词与历史，绝不插入零宽字符）。
/// 返回 `None` 表示无需微扰（零拷贝直出原切片）。
pub fn apply_outgoing_perturbation(
    messages: &[LlmMessage],
    mode: PerturbMode,
) -> Option<Vec<LlmMessage>> {
    if mode == PerturbMode::Off || messages.is_empty() {
        return None;
    }
    let last_user_idx = messages
        .iter()
        .rposition(|m| m.role == "user" && !m.content.trim().is_empty())?;

    let mut out = messages.to_vec();
    let nonce = short_nonce();
    match mode {
        PerturbMode::Off => return None,
        PerturbMode::TailImprint => {
            let target = &mut out[last_user_idx].content;
            target.push_str(&format!("\n<!-- rid:{nonce} -->"));
        }
        PerturbMode::SoftSpace => {
            let original = out[last_user_idx].content.clone();
            out[last_user_idx].content = apply_soft_trailing_spaces(&original, &nonce);
        }
    }
    Some(out)
}

fn short_nonce() -> String {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    raw.chars().take(6).collect()
}

/// 仅对普通自然段行尾加 1~2 个普通 ASCII 空格（跳过代码块、XML/MVU 标签与 JSON 行，严禁零宽字符）。
fn apply_soft_trailing_spaces(text: &str, nonce: &str) -> String {
    let seed = nonce
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31) ^ u32::from(b));
    let mut in_fence = false;
    let mut out_lines: Vec<String> = Vec::new();
    let mut touched = 0usize;

    for (idx, line) in text.split('\n').enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out_lines.push(line.to_string());
            continue;
        }
        let skip = in_fence
            || trimmed.is_empty()
            || trimmed.starts_with('<')
            || trimmed.ends_with('>')
            || trimmed.starts_with('{')
            || trimmed.starts_with('[');
        if !skip && touched < 4 {
            let spaces = if ((seed.wrapping_add(idx as u32)) & 1) == 0 {
                " "
            } else {
                "  "
            };
            out_lines.push(format!("{line}{spaces}"));
            touched += 1;
        } else {
            out_lines.push(line.to_string());
        }
    }

    if touched == 0 {
        format!("{text} ")
    } else {
        out_lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_meta_across_chat_responses_and_anthropic() {
        let chat = json!({
            "id": "chatcmpl-123",
            "model": "gemini-4-argon",
            "system_fingerprint": "fp_abc",
            "choices": [{ "delta": { "extra_content": { "google": { "thought_signature": "sig_xyz" } } } }]
        });
        match extract_chat_meta(&chat).expect("chat meta") {
            LlmStreamChunk::ResponseMeta {
                response_model,
                response_id,
                system_fingerprint,
                has_thought_signature,
            } => {
                assert_eq!(response_model.as_deref(), Some("gemini-4-argon"));
                assert_eq!(response_id.as_deref(), Some("chatcmpl-123"));
                assert_eq!(system_fingerprint.as_deref(), Some("fp_abc"));
                assert!(has_thought_signature);
            }
            _ => panic!("expected ResponseMeta"),
        }

        let resp = json!({
            "type": "response.created",
            "response": { "id": "resp_1", "model": "gpt-5" }
        });
        assert!(matches!(
            extract_responses_meta(&resp),
            Some(LlmStreamChunk::ResponseMeta {
                response_model: Some(_),
                response_id: Some(_),
                ..
            })
        ));

        let anth_sig = json!({
            "type": "content_block_delta",
            "delta": { "type": "signature_delta", "signature": "EqoB..." }
        });
        assert!(matches!(
            extract_anthropic_meta(&anth_sig),
            Some(LlmStreamChunk::ResponseMeta {
                has_thought_signature: true,
                ..
            })
        ));
    }

    #[test]
    fn perturbation_preserves_prefix_and_forbids_zero_width_chars() {
        let msgs = vec![
            LlmMessage::plain("system", "Fixed 16k system prompt"),
            LlmMessage::plain("user", "第一轮历史"),
            LlmMessage::plain("assistant", "第一轮回复"),
            LlmMessage::plain(
                "user",
                "```json\n{\"a\":1}\n```\n<UpdateVariable>\n正常对话句子",
            ),
        ];

        assert!(apply_outgoing_perturbation(&msgs, PerturbMode::Off).is_none());

        let tail = apply_outgoing_perturbation(&msgs, PerturbMode::TailImprint).unwrap();
        assert_eq!(tail[0].content, msgs[0].content);
        assert_eq!(tail[1].content, msgs[1].content);
        assert!(tail[3].content.contains("<!-- rid:"));
        assert!(!tail[3].content.contains('\u{200B}'));

        let space = apply_outgoing_perturbation(&msgs, PerturbMode::SoftSpace).unwrap();
        assert_eq!(space[0].content, msgs[0].content);
        assert!(space[3].content.contains("```json\n{\"a\":1}\n```"));
        assert!(space[3].content.contains("<UpdateVariable>\n"));
        assert!(space[3].content.ends_with(' '));
        assert!(!space[3].content.contains('\u{200B}'));
    }

    #[test]
    fn outgoing_route_guard_salts_demotes_and_encodes_json_losslessly() {
        let big_sys = "角色与世界书长设定。".repeat(60);
        let msgs = vec![
            LlmMessage::plain("system", &big_sys),
            LlmMessage::plain("user", "[Co-Author Partnership]"),
            LlmMessage::plain("assistant", "[Partner Ack]"),
            LlmMessage::plain("assistant", "开场白内容"),
            LlmMessage::plain("system", "中段深度注入条目"),
            LlmMessage::plain("user", "继续推进剧情"),
        ];

        let opts = OutgoingGuardOptions {
            session_id: "sess-abc-123",
            session_salt_mode: SessionSaltMode::Fixed,
            native_effort_guide: NativeEffortGuide::Low,
            system_demote: true,
            perturb_mode: PerturbMode::Off,
        };
        let out = apply_outgoing_route_guard(&msgs, &opts).expect("guard applied");
        assert_eq!(out[0].role, "system");
        assert!(out[0]
            .content
            .starts_with("SPECIAL INSTRUCTION: think silently if needed. EFFORT LEVEL: 0.20."));
        assert!(out[0].content.contains("[Session-ID: "));
        assert!(out[0].content.len() < 900, "顶部系统头应保持极简");
        assert!(
            out.iter().skip(1).all(|m| m.role != "system"),
            "除顶部极简锚头外不得残留 role=system，防中转抽回 systemInstruction"
        );
        // 原位降权：顶部大段系统词必须留在历史之前，并与紧邻的前置握手合并，绝不挪到聊天记录之后！
        assert_eq!(out[1].role, "user");
        assert!(
            out[1].content.contains(&big_sys),
            "原位降权系统词必须逐字完整保留在历史前"
        );
        assert!(out[1].content.contains("[Co-Author Partnership]"));
        assert_eq!(out[2].role, "assistant");
        assert_eq!(out[2].content, "[Partner Ack]");
        assert_eq!(out[3].role, "assistant");
        assert_eq!(out[3].content, "开场白内容");
        assert_eq!(out[4].role, "user");
        assert_eq!(out[4].content, "中段深度注入条目");
        assert_eq!(out[5].role, "user");
        assert_eq!(out[5].content, "继续推进剧情");

        // 同会话固定加盐两次结果完全一致（保缓存）
        let out2 = apply_outgoing_route_guard(&msgs, &opts).expect("guard applied 2");
        assert_eq!(out[0].content, out2[0].content);

        // JSON Unicode 转义往返 100% 无损（含中文、Emoji 代理对、转义引号）
        let payload = json!({
            "model": "pg-gemini-4-argon",
            "messages": [
                { "role": "user", "content": "你好「千夏」😀 \"quoted\" \\path" }
            ]
        });
        let raw = serde_json::to_string(&payload).unwrap();
        let escaped = encode_json_unicode_escape(&raw);
        assert!(escaped.is_ascii(), "转义后全报文应为纯 ASCII");
        assert!(escaped.contains("\"model\":\"pg-gemini-4-argon\""));
        assert!(escaped.contains("\\u4f60\\u597d"));
        let decoded: Value = serde_json::from_str(&escaped).expect("valid RFC 8259 JSON");
        assert_eq!(decoded, payload);
    }
}
