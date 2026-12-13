//! 按连接选定的方言组装请求；同时集中管理用户思考强度、假流式长超时与备用镜像地址列表。
use super::{
    build_anthropic_body, build_chat_body, build_gemini_body, build_responses_body, provider_host,
    ApiStyle, OpenAiCompatibleConnector,
};
use crate::models::types::{GenerationParams, LlmMessage};
use crate::services::connection_fallback_service;
use serde_json::{json, Value};
use std::time::Duration;

/// 常规模型请求头与流空闲超时（240s，兼容 100K 上下文与慢速公益站）。
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(240);
/// 假流式 / 高思考模型超时（600s）：假流式会等上游整轮思考完毕再吐出首字节，绝不能被本地过早掐断。
const LONG_REQUEST_TIMEOUT: Duration = Duration::from_secs(600);

/// 规范化用户/插件指定的思考强度：放行 `low` / `medium` / `high`（`xhigh` 映射为 `high`），
/// 拒绝 `none`/`0`/`min`/`minimal` 以防 400 Budget 0 报错。
pub fn normalize_reasoning_effort(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" | "xhigh" => Some("high"),
        _ => None,
    }
}

/// 识别假流式/抗截断服务端缓冲模型名（如 `假流式-pg-gemini-4-argon` / `抗截断-pg-gemini-4-argon` / `pseudo-*`）。
pub fn is_pseudo_streaming_model(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    model.contains("假流式")
        || model.contains("抗截断")
        || lower.contains("pseudo")
        || lower.contains("non-stream")
        || lower.contains("nostream")
}

impl OpenAiCompatibleConnector {
    /// 各方言沿用同一组能力位；仅支持图像且有实际图像时把内容组装成图文 parts。
    pub(super) fn build_request_body(
        &self,
        messages: &[LlmMessage],
        params: &GenerationParams,
    ) -> Value {
        match self.style {
            ApiStyle::ChatCompletions => {
                let mut body = build_chat_body(&self.model, messages, params, self.capabilities);
                if let Some(effort) = self.reasoning_effort(params) {
                    body["reasoning_effort"] = json!(effort);
                }
                body
            }
            ApiStyle::Responses => {
                let mut body =
                    build_responses_body(&self.model, messages, params, self.capabilities);
                if let Some(effort) = self.reasoning_effort(params) {
                    body["reasoning"] = json!({"effort": effort});
                }
                body
            }
            ApiStyle::Anthropic => {
                build_anthropic_body(&self.model, messages, params, self.capabilities)
            }
            ApiStyle::Gemini => build_gemini_body(
                messages,
                params,
                self.capabilities,
                self.reasoning_effort(params),
            ),
        }
    }

    /// 推理强度优先级：用户显式指定 (`low`/`medium`/`high`) > 编码聚焦执行轮路由策略 > 默认不下发。
    pub(super) fn reasoning_effort(&self, params: &GenerationParams) -> Option<&'static str> {
        if let Some(explicit) = normalize_reasoning_effort(params.reasoning_effort.as_deref()) {
            return Some(explicit);
        }
        if !params.is_focused_action_round() {
            return None;
        }
        match (
            self.style,
            provider_host(&self.base_url).as_str(),
            self.model.as_str(),
        ) {
            (
                ApiStyle::ChatCompletions,
                "api.deepseek.com",
                "deepseek-flash" | "deepseek-v4-pro",
            )
            | (ApiStyle::ChatCompletions, "api.commandcode.ai", "deepseek/deepseek-v4.1-flash") => {
                Some("low")
            }
            (ApiStyle::Responses, "api.commandcode.ai", "deepseek/deepseek-v4.1-flash") => {
                Some("none")
            }
            _ => None,
        }
    }

    /// 根据模型类型（假流式）与思考档位（high）返回 `(响应头超时, 流空闲超时)`。
    pub(super) fn effective_timeouts(&self, params: &GenerationParams) -> (Duration, Duration) {
        if is_pseudo_streaming_model(&self.model) || self.reasoning_effort(params) == Some("high") {
            (LONG_REQUEST_TIMEOUT, LONG_REQUEST_TIMEOUT)
        } else {
            (DEFAULT_REQUEST_TIMEOUT, DEFAULT_REQUEST_TIMEOUT)
        }
    }

    /// 按任意 base URL 拼出当前方言对应的完整生成端点（自动兼容无 `/v1` 或 `/v1beta` 的备用域名）。
    pub(super) fn generate_url_for_base(&self, raw_base: &str) -> String {
        let trimmed = raw_base.trim().trim_end_matches('/');
        if self.style == ApiStyle::Gemini {
            let normalized = if trimmed.ends_with("/v1beta")
                || trimmed.ends_with("/v1")
                || trimmed.contains("/v1beta/")
            {
                trimmed.to_string()
            } else {
                format!("{trimmed}/v1beta")
            };
            let model_name = self
                .model
                .trim()
                .strip_prefix("models/")
                .unwrap_or(self.model.trim());
            return format!("{normalized}/models/{model_name}:streamGenerateContent?alt=sse");
        }
        let normalized = if self.style != ApiStyle::Anthropic
            && !trimmed.ends_with("/v1")
            && !trimmed.contains("/v1/")
            && !trimmed.ends_with("/v1beta")
            && !trimmed.ends_with("/openai")
        {
            format!("{trimmed}/v1")
        } else {
            trimmed.to_string()
        };
        match self.style {
            ApiStyle::ChatCompletions => format!("{normalized}/chat/completions"),
            ApiStyle::Responses => format!("{normalized}/responses"),
            ApiStyle::Anthropic => {
                if normalized.ends_with("/v1") {
                    format!("{normalized}/messages")
                } else {
                    format!("{normalized}/v1/messages")
                }
            }
            ApiStyle::Gemini => unreachable!(),
        }
    }

    /// 候选生成端点列表：主地址排首位，其后附带已配置的备用镜像地址（防 DNS 污染/524/ECONNRESET）。
    pub(super) fn candidate_generate_urls(&self) -> Vec<String> {
        let mut urls = vec![self.generate_url()];
        for fb in connection_fallback_service::fallbacks_for_base_url(&self.base_url) {
            let candidate = self.generate_url_for_base(&fb);
            if !urls.contains(&candidate) {
                urls.push(candidate);
            }
        }
        urls
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_effort_and_detects_pseudo_streaming() {
        assert_eq!(normalize_reasoning_effort(Some("LOW")), Some("low"));
        assert_eq!(normalize_reasoning_effort(Some("medium")), Some("medium"));
        assert_eq!(normalize_reasoning_effort(Some("high")), Some("high"));
        assert_eq!(normalize_reasoning_effort(Some("xhigh")), Some("high"));
        assert_eq!(normalize_reasoning_effort(Some("none")), None);
        assert_eq!(normalize_reasoning_effort(Some("0")), None);
        assert_eq!(normalize_reasoning_effort(Some("auto")), None);
        assert!(is_pseudo_streaming_model("假流式-pg-gemini-4-argon"));
        assert!(is_pseudo_streaming_model("抗截断-pg-gemini-4-argon"));
        assert!(is_pseudo_streaming_model("pseudo-gemini-3-pro"));
        assert!(!is_pseudo_streaming_model("pg-gemini-4-argon"));
    }
}
