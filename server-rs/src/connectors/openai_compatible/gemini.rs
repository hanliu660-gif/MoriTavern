//! Google Gemini 原生 `generateContent` / `streamGenerateContent` 请求体构建。
//! - 顶层 `systemInstruction` 合并连续 system 消息（支持中途 system 按能力位就地转 user 保序，
//!   且动态尾部注记不污染前缀缓存）；
//! - `assistant` 角色映射为 Gemini 的 `model`，严格合并连续同角色消息；
//! - 支持多模态 `inlineData`（base64）、`functionDeclarations` 工具定义与 `functionResponse` 回传；
//! - 内置创作友好的 `safetySettings`（`BLOCK_NONE`）避免正常角色扮演被误拦。
use crate::models::types::{GenerationParams, LlmMessage, ResponseFormat, ToolChoice};
use serde_json::{json, Value};
use std::collections::HashMap;

use super::anthropic::is_dynamic_tail_system;
use super::{split_data_url, usable_images};

fn image_part(img: &crate::models::types::ImageRef) -> Option<Value> {
    let (mime_type, data) = split_data_url(&img.data_url)?;
    Some(json!({
        "inlineData": {
            "mimeType": mime_type,
            "data": data,
        }
    }))
}

fn push_or_merge_turn(contents: &mut Vec<Value>, role: &str, mut parts: Vec<Value>) {
    if parts.is_empty() {
        return;
    }
    if let Some(last) = contents.last_mut() {
        if last.get("role").and_then(Value::as_str) == Some(role) {
            if let Some(Value::Array(prev)) = last.get_mut("parts") {
                prev.append(&mut parts);
                return;
            }
        }
    }
    contents.push(json!({ "role": role, "parts": parts }));
}

/// 默认放宽常规安全阈值（`BLOCK_NONE`），与 SillyTavern / TauriTavern Gemini 接入惯例一致。
fn default_safety_settings() -> Value {
    json!([
        { "category": "HARM_CATEGORY_HARASSMENT", "threshold": "BLOCK_NONE" },
        { "category": "HARM_CATEGORY_HATE_SPEECH", "threshold": "BLOCK_NONE" },
        { "category": "HARM_CATEGORY_SEXUALLY_EXPLICIT", "threshold": "BLOCK_NONE" },
        { "category": "HARM_CATEGORY_DANGEROUS_CONTENT", "threshold": "BLOCK_NONE" },
        { "category": "HARM_CATEGORY_CIVIC_INTEGRITY", "threshold": "BLOCK_NONE" }
    ])
}

/// 将 `LlmMessage` 列表与 `GenerationParams` 组装为 Gemini 原生请求体。
pub(super) fn build_gemini_body(
    messages: &[LlmMessage],
    params: &GenerationParams,
    caps: crate::connectors::ConnectorCapabilities,
    reasoning_effort: Option<&str>,
) -> Value {
    let mut system_parts: Vec<String> = Vec::new();
    let mut contents: Vec<Value> = Vec::new();
    let mut call_name_by_id: HashMap<String, String> = HashMap::new();
    let mut seen_non_system = false;

    for m in messages {
        match m.role.as_str() {
            "system" => {
                if m.content.is_empty() {
                    continue;
                }
                if seen_non_system
                    && (caps.supports_mid_conversation_system || is_dynamic_tail_system(&m.content))
                {
                    push_or_merge_turn(&mut contents, "user", vec![json!({ "text": m.content })]);
                } else {
                    system_parts.push(m.content.clone());
                }
            }
            "assistant" => {
                seen_non_system = true;
                let mut parts: Vec<Value> = Vec::new();
                if !m.content.is_empty() {
                    parts.push(json!({ "text": m.content }));
                }
                if let Some(calls) = &m.tool_calls {
                    for tc in calls {
                        call_name_by_id.insert(tc.id.clone(), tc.name.clone());
                        let args: Value = serde_json::from_str(&tc.arguments)
                            .unwrap_or_else(|_| json!({}));
                        parts.push(json!({
                            "functionCall": {
                                "name": tc.name,
                                "args": args,
                            }
                        }));
                    }
                }
                push_or_merge_turn(&mut contents, "model", parts);
            }
            "tool" => {
                seen_non_system = true;
                let tool_name = m
                    .tool_call_id
                    .as_deref()
                    .and_then(|id| call_name_by_id.get(id))
                    .cloned()
                    .unwrap_or_else(|| "tool".to_string());
                let parsed_response: Value = serde_json::from_str::<Value>(&m.content)
                    .map(|v| {
                        if v.is_object() {
                            v
                        } else {
                            json!({ "result": v })
                        }
                    })
                    .unwrap_or_else(|_| json!({ "result": m.content }));
                let mut parts = vec![json!({
                    "functionResponse": {
                        "name": tool_name,
                        "response": parsed_response,
                    }
                })];
                for img in usable_images(m, caps) {
                    if let Some(label) = &img.label {
                        parts.push(json!({ "text": label }));
                    }
                    if let Some(part) = image_part(img) {
                        parts.push(part);
                    }
                }
                push_or_merge_turn(&mut contents, "user", parts);
            }
            _ => {
                seen_non_system = true;
                let mut parts: Vec<Value> = Vec::new();
                if !m.content.is_empty() {
                    parts.push(json!({ "text": m.content }));
                }
                for img in usable_images(m, caps) {
                    if let Some(label) = &img.label {
                        parts.push(json!({ "text": label }));
                    }
                    if let Some(part) = image_part(img) {
                        parts.push(part);
                    }
                }
                push_or_merge_turn(&mut contents, "user", parts);
            }
        }
    }

    // Gemini 要求 contents 非空且通常以 user 起手；开场白优先的 RP 补一条最小引导消息避免 400
    if contents.is_empty() {
        contents.push(json!({ "role": "user", "parts": [{ "text": "继续。" }] }));
    } else if contents[0].get("role").and_then(Value::as_str) == Some("model") {
        contents.insert(
            0,
            json!({ "role": "user", "parts": [{ "text": "请开始。" }] }),
        );
    }

    let mut gen_cfg = json!({
        "temperature": params.temperature.clamp(0.0, 2.0),
        "topP": params.top_p.clamp(0.0, 1.0),
        "maxOutputTokens": params.max_tokens.max(1),
    });
    if let Some(stop) = &params.stop {
        if !stop.is_empty() {
            gen_cfg["stopSequences"] = json!(stop);
        }
    }
    let has_active_tools = !params.tools.is_empty() && params.tool_choice != ToolChoice::None;
    if params.response_format == Some(ResponseFormat::Json)
        && caps.supports_structured_output
        && !has_active_tools
    {
        gen_cfg["responseMimeType"] = json!("application/json");
    }
    if let Some(effort) = reasoning_effort {
        let budget = match effort {
            "low" => 1024,
            "medium" => 4096,
            "high" => 16384,
            _ => 0,
        };
        if budget > 0 {
            gen_cfg["thinkingConfig"] = json!({
                "thinkingBudget": budget,
                "includeThoughts": true,
            });
        }
    }

    let mut body = json!({
        "contents": contents,
        "generationConfig": gen_cfg,
        "safetySettings": default_safety_settings(),
    });
    if !system_parts.is_empty() {
        body["systemInstruction"] = json!({
            "parts": [{ "text": system_parts.join("\n\n") }]
        });
    }
    if !params.tools.is_empty() && params.tool_choice != ToolChoice::None {
        let decls: Vec<Value> = params
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        body["tools"] = json!([{ "functionDeclarations": decls }]);
        let mode = match &params.tool_choice {
            ToolChoice::Required => Some(json!({ "mode": "ANY" })),
            ToolChoice::Function(name) => Some(json!({
                "mode": "ANY",
                "allowedFunctionNames": [name],
            })),
            _ => None,
        };
        if let Some(fc_cfg) = mode {
            body["toolConfig"] = json!({ "functionCallingConfig": fc_cfg });
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::ConnectorCapabilities;
    use crate::models::types::{ImageRef, ToolCallArgs};

    fn msg(role: &str, content: &str) -> LlmMessage {
        LlmMessage {
            role: role.to_string(),
            content: content.to_string(),
            tool_calls: None,
            tool_call_id: None,
            reasoning_content: None,
            images: Vec::new(),
        }
    }

    fn test_params() -> GenerationParams {
        GenerationParams {
            temperature: 0.8,
            top_p: 0.9,
            max_tokens: 128,
            stop: None,
            tools: Vec::new(),
            max_tool_rounds: None,
            tool_choice: ToolChoice::Auto,
            connection_id: None,
            parallel_tool_calls: None,
            step_budget: None,
            semantic_guard: None,
            response_format: None,
            focused_action: false,
            reasoning_effort: None,
        }
    }

    #[test]
    fn builds_system_instruction_and_merges_turns() {
        let messages = vec![
            msg("system", "你是守夜人。"),
            msg("user", "你好"),
            msg("user", "今晚起雾了"),
            msg("assistant", "先烤烤火吧。"),
        ];
        let body = build_gemini_body(
            &messages,
            &test_params(),
            ConnectorCapabilities::default(),
            Some("medium"),
        );
        assert_eq!(
            body["systemInstruction"]["parts"][0]["text"],
            "你是守夜人。"
        );
        let contents = body["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 2);
        assert_eq!(contents[0]["role"], "user");
        assert_eq!(contents[0]["parts"].as_array().unwrap().len(), 2);
        assert_eq!(contents[1]["role"], "model");
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            4096
        );
    }

    #[test]
    fn encodes_vision_inline_data_and_tool_roundtrip() {
        let mut user = msg("user", "看看这张图");
        user.images.push(ImageRef {
            id: "img_1".to_string(),
            name: "sample.png".to_string(),
            mime: "image/png".to_string(),
            data_url: "data:image/png;base64,iVBORw0=".to_string(),
            label: None,
        });
        let mut asst = msg("assistant", "");
        asst.tool_calls = Some(vec![ToolCallArgs {
            id: "call_1".into(),
            name: "roll_dice".into(),
            arguments: r#"{"sides":20}"#.into(),
        }]);
        let mut tool = msg("tool", r#"{"roll":18}"#);
        tool.tool_call_id = Some("call_1".into());

        let caps = ConnectorCapabilities {
            supports_vision: true,
            ..Default::default()
        };
        let body = build_gemini_body(&[user, asst, tool], &test_params(), caps, None);
        let contents = body["contents"].as_array().unwrap();
        assert_eq!(
            contents[0]["parts"][1]["inlineData"]["mimeType"],
            "image/png"
        );
        assert_eq!(
            contents[1]["parts"][0]["functionCall"]["name"],
            "roll_dice"
        );
        assert_eq!(
            contents[2]["parts"][0]["functionResponse"]["name"],
            "roll_dice"
        );
    }
}
