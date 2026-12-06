//! Google Gemini 原生 SSE 流式解析（`streamGenerateContent?alt=sse`）。
//! - 兼容思考分片（`part.thought == true` → `Reasoning`）、正文分片（`Token`）、工具调用（`functionCall`）；
//! - 持续吸收每帧最新 `usageMetadata`（含 `cachedContentTokenCount` 与 `thoughtsTokenCount`），
//!   在流末合并产出唯一一个 `LlmStreamChunk::Usage`，避免引擎重复累加；
//! - 将 Gemini `finishReason`（`STOP`/`MAX_TOKENS`/`SAFETY` 等）映射到统一 Finish 词表。
use super::sse_parser::{classify_upstream_error_object, find_event_end, MAX_BAD_JSON_EVENTS};
use crate::models::llm_error::LlmError;
use crate::models::types::{LlmStreamChunk, ToolCallArgs};
use serde_json::Value;

#[derive(Default)]
pub(super) struct GeminiParser {
    buffer: Vec<u8>,
    done: bool,
    bad_json_count: usize,
    tool_seq: usize,
    prompt_tokens: i64,
    completion_tokens: i64,
    total_tokens: i64,
    cache_hit: i64,
    reasoning_tokens: i64,
    usage_seen: bool,
    usage_emitted: bool,
    last_finish_reason: Option<String>,
    saw_tool_call: bool,
}

impl GeminiParser {
    pub(super) fn push(
        &mut self,
        bytes: &[u8],
        out: &mut Vec<LlmStreamChunk>,
    ) -> Result<usize, LlmError> {
        self.buffer.extend_from_slice(bytes);
        let mut data_events = 0usize;
        while let Some((end, sep)) = find_event_end(&self.buffer) {
            let event = self.buffer.drain(..end).collect::<Vec<_>>();
            self.buffer.drain(..sep);
            if self.parse_event(&event, out)? {
                data_events += 1;
            }
        }
        Ok(data_events)
    }

    pub(super) fn finish(&mut self, out: &mut Vec<LlmStreamChunk>) -> Result<(), LlmError> {
        if !self.buffer.is_empty() {
            let event = std::mem::take(&mut self.buffer);
            self.parse_event(&event, out)?;
        }
        self.emit_usage(out);
        if let Some(reason) = self.last_finish_reason.take() {
            let mapped = if self.saw_tool_call && reason == "stop" {
                "tool_calls".to_string()
            } else {
                reason
            };
            out.push(LlmStreamChunk::Finish { reason: mapped });
        }
        self.done = true;
        Ok(())
    }

    pub(super) fn is_done(&self) -> bool {
        self.done
    }

    fn parse_event(
        &mut self,
        event: &[u8],
        out: &mut Vec<LlmStreamChunk>,
    ) -> Result<bool, LlmError> {
        let text = std::str::from_utf8(event)
            .map_err(|e| LlmError::generation(format!("Gemini SSE 响应不是有效 UTF-8: {e}")))?;
        let payload = text
            .lines()
            .filter_map(|line| {
                line.strip_suffix('\r')
                    .unwrap_or(line)
                    .strip_prefix("data:")
            })
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n");
        if payload.is_empty() {
            return Ok(false);
        }
        if payload.trim() == "[DONE]" {
            self.done = true;
            return Ok(true);
        }
        let v: Value = match serde_json::from_str(&payload) {
            Ok(val) => val,
            Err(_) => {
                self.bad_json_count += 1;
                if self.bad_json_count >= MAX_BAD_JSON_EVENTS {
                    let sample: String = payload.chars().take(200).collect();
                    return Err(LlmError::generation(format!(
                        "Gemini 上游返回过多非 JSON 事件({} 个): {sample}",
                        self.bad_json_count
                    )));
                }
                return Ok(false);
            }
        };
        self.bad_json_count = 0;

        if let Some(err) = v.get("error") {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("未知 Gemini 上游错误");
            return Err(LlmError::new(
                classify_upstream_error_object(err),
                format!("Gemini 接口返回错误: {msg}"),
            ));
        }

        if let Some(usage) = v.get("usageMetadata") {
            self.absorb_usage(usage);
        }

        if let Some(cand) = v
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        {
            if let Some(parts) = cand
                .pointer("/content/parts")
                .and_then(Value::as_array)
            {
                for part in parts {
                    let is_thought = part
                        .get("thought")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        if !t.is_empty() {
                            if is_thought {
                                out.push(LlmStreamChunk::Reasoning(t.to_string()));
                            } else {
                                out.push(LlmStreamChunk::Token(t.to_string()));
                            }
                        }
                    }
                    if let Some(fc) = part.get("functionCall") {
                        let name = fc
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !name.is_empty() {
                            let id = fc
                                .get("id")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                                .unwrap_or_else(|| {
                                    self.tool_seq += 1;
                                    format!("gemini_call_{}", self.tool_seq)
                                });
                            let args = fc
                                .get("args")
                                .map(|a| a.to_string())
                                .unwrap_or_else(|| "{}".to_string());
                            self.saw_tool_call = true;
                            out.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                                id,
                                name,
                                arguments: args,
                            }));
                        }
                    }
                }
            }
            if let Some(reason) = cand.get("finishReason").and_then(Value::as_str) {
                if !reason.is_empty() {
                    self.last_finish_reason = Some(map_finish_reason(reason).to_string());
                }
            }
        }
        Ok(true)
    }

    fn absorb_usage(&mut self, usage: &Value) {
        self.usage_seen = true;
        if let Some(v) = usage.get("promptTokenCount").and_then(Value::as_i64) {
            self.prompt_tokens = v;
        }
        if let Some(v) = usage.get("candidatesTokenCount").and_then(Value::as_i64) {
            self.completion_tokens = v;
        }
        if let Some(v) = usage.get("totalTokenCount").and_then(Value::as_i64) {
            self.total_tokens = v;
        }
        if let Some(v) = usage.get("cachedContentTokenCount").and_then(Value::as_i64) {
            self.cache_hit = v;
        }
        if let Some(v) = usage.get("thoughtsTokenCount").and_then(Value::as_i64) {
            self.reasoning_tokens = v;
        }
    }

    fn emit_usage(&mut self, out: &mut Vec<LlmStreamChunk>) {
        if !self.usage_seen || self.usage_emitted {
            return;
        }
        self.usage_emitted = true;
        let total = if self.total_tokens > 0 {
            self.total_tokens
        } else {
            self.prompt_tokens + self.completion_tokens + self.reasoning_tokens
        };
        let miss = (self.prompt_tokens - self.cache_hit).max(0);
        out.push(LlmStreamChunk::Usage {
            prompt_tokens: self.prompt_tokens,
            completion_tokens: self.completion_tokens,
            total_tokens: total,
            prompt_cache_hit_tokens: self.cache_hit,
            prompt_cache_miss_tokens: miss,
            reasoning_tokens: self.reasoning_tokens,
        });
    }
}

fn map_finish_reason(reason: &str) -> &str {
    match reason {
        "STOP" => "stop",
        "MAX_TOKENS" => "length",
        "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" => "content_filter",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_thought_text_usage_and_finish() {
        let mut p = GeminiParser::default();
        let mut out = Vec::new();
        let sse = concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"先想想\",\"thought\":true}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"晚风正好。\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":120,\"candidatesTokenCount\":18,\"cachedContentTokenCount\":80,\"thoughtsTokenCount\":12,\"totalTokenCount\":150}}\n\n"
        );
        let n = p.push(sse.as_bytes(), &mut out).unwrap();
        assert_eq!(n, 2);
        p.finish(&mut out).unwrap();
        assert!(matches!(&out[0], LlmStreamChunk::Reasoning(s) if s == "先想想"));
        assert!(matches!(&out[1], LlmStreamChunk::Token(s) if s == "晚风正好。"));
        assert!(matches!(
            &out[2],
            LlmStreamChunk::Usage {
                prompt_tokens: 120,
                completion_tokens: 18,
                prompt_cache_hit_tokens: 80,
                prompt_cache_miss_tokens: 40,
                reasoning_tokens: 12,
                ..
            }
        ));
        assert!(matches!(&out[3], LlmStreamChunk::Finish { reason } if reason == "stop"));
    }

    #[test]
    fn maps_function_call_to_tool_calls_finish() {
        let mut p = GeminiParser::default();
        let mut out = Vec::new();
        let sse = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"roll\",\"args\":{\"d\":6}}}]},\"finishReason\":\"STOP\"}]}\n\n";
        p.push(sse.as_bytes(), &mut out).unwrap();
        p.finish(&mut out).unwrap();
        assert!(matches!(&out[0], LlmStreamChunk::ToolCall(tc) if tc.name == "roll"));
        assert!(matches!(&out[1], LlmStreamChunk::Finish { reason } if reason == "tool_calls"));
    }
}
