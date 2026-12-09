// 路由体检元数据提取 + 保缓存尾部轻量反指纹微扰（零破坏前缀缓存、严禁零宽字符）。
use crate::models::types::{LlmMessage, LlmStreamChunk};
use serde_json::Value;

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
}
