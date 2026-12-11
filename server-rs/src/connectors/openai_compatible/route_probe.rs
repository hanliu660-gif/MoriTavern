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

/// 出站防 PG 路由组合选项（纯函数参数，不读磁盘或全局锁）。
#[derive(Debug, Clone, Copy)]
pub struct OutgoingGuardOptions<'a> {
    pub session_id: &'a str,
    pub session_salt_mode: SessionSaltMode,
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
        || opts.system_demote
        || opts.perturb_mode != PerturbMode::Off;
    if !any_enabled || messages.is_empty() {
        return None;
    }

    let mut out = messages.to_vec();
    let mut changed = false;

    // 1. 系统词下沉（demote）：打破顶部超长 RP System Prompt 特征，把大段设定块挪到末条 user 之前
    if opts.system_demote && apply_system_demote(&mut out) {
        changed = true;
    }

    // 2. 前缀加盐（Session-Ref）：同会话固定保缓存，或每轮真随机打散静态前缀哈希
    if opts.session_salt_mode != SessionSaltMode::Off {
        let tag = match opts.session_salt_mode {
            SessionSaltMode::Fixed => {
                format!("[Studio-Ref: {}]", stable_session_hex(opts.session_id))
            }
            SessionSaltMode::Random => format!("[Studio-Ref: {}]", short_nonce_8()),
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

    // 3. 可选尾部轻量微扰
    if opts.perturb_mode != PerturbMode::Off {
        if let Some(perturbed) = apply_outgoing_perturbation(&out, opts.perturb_mode) {
            out = perturbed;
            changed = true;
        }
    }

    changed.then_some(out)
}

/// 系统词下沉（`system -> user`）：将顶部大段 system（> 400 字符或多条 system）以及中段游离 system
/// 统一改标为 `user` 并沉至对话历史末条 `user` 之前；顶部仅留极简锚头。
/// 改标 `role = "user"` 可彻底防止 OpenAI→Gemini 公益站中转把中段 `system` 自动抽回顶部 `systemInstruction`。
fn apply_system_demote(messages: &mut Vec<LlmMessage>) -> bool {
    let Some(first_non_sys) = messages.iter().position(|m| m.role != "system") else {
        return false;
    };
    let has_history_turn = messages[first_non_sys..]
        .iter()
        .any(|m| m.role == "assistant" || m.role == "user");
    if !has_history_turn {
        return false;
    }

    let mut changed = false;

    // 1. 先处理顶部连续 system 块：大段或多条时下沉至末条 user 之前并改标为 user
    if first_non_sys > 0 {
        let leading_sys_count = first_non_sys;
        let first_len = messages[0].content.chars().count();
        let demote_from = if leading_sys_count > 1 && first_len <= 400 {
            // 顶部第 0 条已足够精短，保留第 0 条，仅下沉第 1..leading_sys_count 条
            Some(1)
        } else if first_len > 400 || leading_sys_count > 1 {
            // 全部顶部 system 下沉，顶部补一条极简锚头
            Some(0)
        } else {
            None
        };

        if let Some(from_idx) = demote_from {
            let mut demoted: Vec<LlmMessage> =
                messages.drain(from_idx..leading_sys_count).collect();
            if !demoted.is_empty() {
                if from_idx == 0 {
                    messages.insert(
                        0,
                        LlmMessage::plain("system", "Collaborative Fiction Studio session active."),
                    );
                }
                let insert_at = messages
                    .iter()
                    .rposition(|m| m.role == "user")
                    .unwrap_or(messages.len());
                for (offset, mut msg) in demoted.drain(..).enumerate() {
                    msg.role = "user".to_string();
                    messages.insert(insert_at + offset, msg);
                }
                changed = true;
            }
        }
    }

    // 2. 将第 0 条极简锚头之后的任何残留中段 system（如 ST 预设 @D 深度条目）也改标为 user，
    //    防止公益站中转层按 role=="system" 过滤并重新拼回顶部 systemInstruction。
    for msg in messages.iter_mut().skip(1) {
        if msg.role == "system" {
            msg.role = "user".to_string();
            changed = true;
        }
    }

    changed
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
            LlmMessage::plain("assistant", "开场白内容"),
            LlmMessage::plain("system", "中段深度注入条目"),
            LlmMessage::plain("user", "继续推进剧情"),
        ];

        let opts = OutgoingGuardOptions {
            session_id: "sess-abc-123",
            session_salt_mode: SessionSaltMode::Fixed,
            system_demote: true,
            perturb_mode: PerturbMode::Off,
        };
        let out = apply_outgoing_route_guard(&msgs, &opts).expect("guard applied");
        assert_eq!(out[0].role, "system");
        assert!(out[0].content.starts_with("[Studio-Ref: "));
        assert!(out[0].content.len() < 120, "顶部系统头应保持极简");
        assert!(
            out.iter().skip(1).all(|m| m.role != "system"),
            "除顶部极简锚头外不得残留 role=system，防中转抽回 systemInstruction"
        );
        assert_eq!(out[1].role, "assistant");
        assert_eq!(out[2].role, "user");
        assert_eq!(out[2].content, "中段深度注入条目");
        assert_eq!(out[3].role, "user");
        assert_eq!(out[3].content, big_sys, "下沉的大段系统词必须逐字完整保留");
        assert_eq!(out[4].role, "user");
        assert_eq!(out[4].content, "继续推进剧情");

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
