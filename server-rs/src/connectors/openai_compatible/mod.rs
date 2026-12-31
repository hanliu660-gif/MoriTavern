// OpenAI 兼容连接器(与 Node 版 connectors/openai-compatible.ts 对齐)
// 重试助手在 retry.rs;SSE 解析在 sse_parser.rs;单测在 tests.rs。
// 三方言(chat-completions / responses / anthropic)共用本连接器的重试、看门狗与
// 错误分类边界;差异面只有:端点路径、请求体映射、鉴权头、流式事件解析。
mod anthropic;
mod anthropic_parser;
pub mod context_armor;
mod context_armor_terms;
mod gemini;
mod gemini_parser;
mod openai_body;
mod request_policy;
mod responses_parser;
mod retry;
pub mod route_probe;
mod sse_parser;
mod stream_pump;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_dialects;
mod tool_accum;

use crate::models::llm_error::{LlmError, TransportFailure};
use crate::models::types::{GenerationParams, LlmMessage, LlmStreamChunk};
use anthropic::build_anthropic_body;
use anthropic_parser::AnthropicParser;
use gemini::build_gemini_body;
use gemini_parser::GeminiParser;
#[cfg(test)]
#[allow(unused_imports)]
use openai_body::to_openai_messages;
use openai_body::{build_chat_body, build_responses_body, split_data_url, usable_images};
use reqwest::Client;
use responses_parser::ResponsesParser;
use retry::{log_retry, notify_retry, retry_delay, send_with_abort, wait_retry, MAX_ATTEMPTS};
use serde_json::{json, Value};
use sse_parser::SseParser;
use std::time::Duration;
use stream_pump::{read_sse_stream, StreamParser};
use tokio::sync::{mpsc, watch};

/// 接口方言取值(settings 层 `ConnectionProfile.api_style` 的线格式,serde 字符串):
/// - `chat-completions`:OpenAI Chat Completions(既有默认,`{base}/chat/completions`);
/// - `responses`:OpenAI Responses(`{base}/responses`);
/// - `anthropic`:Anthropic Messages(`{base}/v1/messages`,base 已以 /v1 结尾时用 `{base}/messages`);
/// - `gemini`:Google Gemini 原生(`{base}/v1beta/models/{model}:streamGenerateContent?alt=sse`)。
pub const API_STYLE_CHAT: &str = "chat-completions";
pub const API_STYLE_RESPONSES: &str = "responses";
pub const API_STYLE_ANTHROPIC: &str = "anthropic";
pub const API_STYLE_GEMINI: &str = "gemini";

/// 方言枚举(解析口径与 `normalize_connector_type` 同纪律:未知值回退默认档,不报错)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiStyle {
    ChatCompletions,
    Responses,
    Anthropic,
    Gemini,
}

impl ApiStyle {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim() {
            API_STYLE_RESPONSES => ApiStyle::Responses,
            API_STYLE_ANTHROPIC => ApiStyle::Anthropic,
            API_STYLE_GEMINI => ApiStyle::Gemini,
            _ => ApiStyle::ChatCompletions,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ApiStyle::ChatCompletions => API_STYLE_CHAT,
            ApiStyle::Responses => API_STYLE_RESPONSES,
            ApiStyle::Anthropic => API_STYLE_ANTHROPIC,
            ApiStyle::Gemini => API_STYLE_GEMINI,
        }
    }
}

/// settings 字段规范化(空/未知回退 chat-completions;与 TS 侧取值域一一对应)
pub fn normalize_api_style(s: &str) -> &'static str {
    ApiStyle::from_str_lossy(s).as_str()
}

/// 建连超时(死机/不通端口仍在 10s 内快速失败)
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// 构造带超时与 TCP Keep-Alive 的 HTTP 客户端（30s 保活防代理空闲掐线）
fn client_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .tcp_keepalive(Duration::from_secs(30))
        .tcp_keepalive_interval(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(90))
        // reqwest 默认不发 User-Agent;部分上游 CDN/WAF 会对空 UA 拦 412
        // (2026-10-03 实测某公益站如此,表现为模型列表/生成全部不可用)
        .user_agent(concat!("mori-server/", env!("CARGO_PKG_VERSION")))
}

fn make_client() -> Client {
    client_builder().build().unwrap_or_else(|_| Client::new())
}

/// reqwest 错误 → 传输失败形态(L1 不感知 reqwest 类型,折算在边界处完成)。
/// 判定顺序:超时 → 建连 → 响应体 → 请求构造;均不成立按其他传输失败处理。
fn transport_failure_of(e: &reqwest::Error) -> TransportFailure {
    if e.is_timeout() {
        TransportFailure::Timeout
    } else if e.is_connect() {
        TransportFailure::Connect
    } else if e.is_body() {
        TransportFailure::Body
    } else if e.is_request() {
        TransportFailure::Request
    } else {
        TransportFailure::Other
    }
}

/// 提取 provider host(用于日志和有明确证据的协议能力判定,不发起请求)。
fn provider_host(base_url: &str) -> String {
    reqwest::Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| "invalid-host".into())
}

#[derive(Clone)]
pub struct OpenAiCompatibleConnector {
    base_url: String,
    api_key: String,
    model: String,
    style: ApiStyle,
    /// 连接能力位(视觉能力包 D1):序列化层据此决定图像 parts 是否发送 / 大图是否拆分
    capabilities: crate::connectors::ConnectorCapabilities,
    client: Client,
    single_request: bool,
}

impl OpenAiCompatibleConnector {
    /// 默认 Chat Completions 方言(既有构造口径;新增方言走 `new_with_style`)
    pub fn new(base_url: &str, api_key: &str, model: &str) -> Self {
        Self::new_with_style(base_url, api_key, model, ApiStyle::ChatCompletions)
    }

    pub fn new_with_style(base_url: &str, api_key: &str, model: &str, style: ApiStyle) -> Self {
        OpenAiCompatibleConnector {
            base_url: base_url.to_string(),
            api_key: api_key.to_string(),
            model: model.to_string(),
            style,
            capabilities: crate::connectors::ConnectorCapabilities::default(),
            client: make_client(),
            single_request: false,
        }
    }

    /// 附加连接能力位(视觉能力包 D1;`build_connector` 装配路径使用)
    pub fn with_capabilities(
        mut self,
        capabilities: crate::connectors::ConnectorCapabilities,
    ) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// 当前能力位(序列化层与测试读取)
    pub fn capabilities(&self) -> crate::connectors::ConnectorCapabilities {
        self.capabilities
    }

    /// 当前模型名
    pub fn model(&self) -> &str {
        &self.model
    }

    /// 当前接口方言
    pub fn style(&self) -> ApiStyle {
        self.style
    }

    /// 切换模型(保留 base_url / api_key / 方言 / 能力位)
    pub fn with_model(&self, model: &str) -> Self {
        Self {
            model: model.to_string(),
            ..self.clone()
        }
    }

    // 仅在本次调用的副本上禁用传输重试、镜像切换和 POST 重定向。
    pub(super) fn into_single_request(mut self) -> Result<Self, LlmError> {
        if !self.single_request {
            self.client = client_builder()
                .retry(reqwest::retry::never())
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| LlmError::generation("无法准备单次生成请求"))?;
            self.single_request = true;
        }
        Ok(self)
    }

    /// 鉴权头。Chat / Responses 用 Bearer;Anthropic 官方用 `x-api-key` + `anthropic-version`,
    /// 兼容网关(百炼 claude-code-proxy 等)两种都收——故三者一齐携带,任一网关放行即可。
    fn auth_headers(&self) -> reqwest::header::HeaderMap {
        let mut h = reqwest::header::HeaderMap::new();
        if self.api_key.is_empty() {
            return h;
        }
        if self.style == ApiStyle::Anthropic {
            if let Ok(v) = reqwest::header::HeaderValue::from_str(&self.api_key) {
                h.insert("x-api-key", v);
            }
            h.insert(
                "anthropic-version",
                reqwest::header::HeaderValue::from_static("2023-06-01"),
            );
        }
        if self.style == ApiStyle::Gemini {
            if let Ok(v) = reqwest::header::HeaderValue::from_str(&self.api_key) {
                h.insert("x-goog-api-key", v);
            }
            return h;
        }
        if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("Bearer {}", self.api_key)) {
            h.insert(reqwest::header::AUTHORIZATION, v);
        }
        h
    }

    /// 各方言的生成端点路径(base 由 settings 层规范化,保证无路径时已补 /v1):
    /// - chat:`{base}/chat/completions`(既有口径);
    /// - responses:`{base}/responses`;
    /// - anthropic:`{base}/v1/messages`;base 已以 `/v1` 结尾时用 `{base}/messages`;
    /// - gemini:`{base}/models/{model}:streamGenerateContent?alt=sse`(自动补 `/v1beta`)。
    fn generate_url(&self) -> String {
        self.generate_url_for_base(&self.base_url)
    }

    /// 解析 `/models` 响应体：同时兼容 OpenAI `data[].id` 与 Gemini 原生 `models[].name`。
    fn extract_model_ids(v: &Value) -> Vec<String> {
        if let Some(arr) = v.get("data").and_then(Value::as_array) {
            let ids: Vec<String> = arr
                .iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .collect();
            if !ids.is_empty() {
                return ids;
            }
        }
        if let Some(arr) = v.get("models").and_then(Value::as_array) {
            let ids: Vec<String> = arr
                .iter()
                .filter_map(|m| {
                    m.get("name")
                        .and_then(Value::as_str)
                        .map(|s| s.strip_prefix("models/").unwrap_or(s).to_string())
                })
                .collect();
            if !ids.is_empty() {
                return ids;
            }
        }
        Vec::new()
    }

    /// 拉取模型列表;失败或格式不符时回退当前模型(不致命)。
    /// 对缺 /v1 或 /v1beta 的配置做兜底请求,避免「{base}/models → 404」。
    pub async fn list_models_async(&self) -> Vec<String> {
        let base = self.base_url.trim_end_matches('/');
        let mut attempts = if self.style == ApiStyle::Gemini {
            if base.ends_with("/v1beta") || base.ends_with("/v1") {
                vec![format!("{base}/models")]
            } else {
                vec![format!("{base}/v1beta/models"), format!("{base}/models")]
            }
        } else {
            let mut list = vec![format!("{base}/models")];
            if base.ends_with("/v1") {
                list.push(format!("{}/models", base.trim_end_matches("/v1")));
            } else {
                list.push(format!("{base}/v1/models"));
            }
            list
        };
        attempts.dedup();
        for url in attempts {
            let resp = match self
                .client
                .get(&url)
                .headers(self.auth_headers())
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r,
                _ => continue,
            };
            match resp.json::<Value>().await {
                Ok(v) => {
                    let models = Self::extract_model_ids(&v);
                    if !models.is_empty() {
                        return models;
                    }
                }
                Err(_) => continue,
            }
        }
        vec![self.model.clone()]
    }

    /// 真实探测 `/models`,区分端点不可达、认证失败与模型列表回退。
    pub async fn test_connection(&self) -> Value {
        let base = self.base_url.trim_end_matches('/');
        let url = if self.style == ApiStyle::Gemini
            && !base.ends_with("/v1beta")
            && !base.ends_with("/v1")
        {
            format!("{base}/v1beta/models")
        } else {
            format!("{base}/models")
        };
        let response = self
            .client
            .get(&url)
            .headers(self.auth_headers())
            .send()
            .await;
        let Ok(response) = response else {
            return json!({
                "ok": false, "message": "API 端点不可达", "endpoint_reachable": false,
                "authenticated": false, "fallback_used": false, "http_status": null, "models": []
            });
        };
        let status = response.status();
        if matches!(status.as_u16(), 401 | 403) {
            return json!({
                "ok": false, "message": "API 端点可达,但认证失败", "endpoint_reachable": true,
                "authenticated": false, "fallback_used": false, "http_status": status.as_u16(), "models": []
            });
        }
        if !status.is_success() {
            return json!({
                "ok": false, "message": format!("API 端点可达,返回 HTTP {status}"), "endpoint_reachable": true,
                "authenticated": true, "fallback_used": false, "http_status": status.as_u16(), "models": []
            });
        }
        let body = response.json::<Value>().await.ok();
        let models: Vec<String> = body
            .as_ref()
            .map(Self::extract_model_ids)
            .unwrap_or_default();
        let fallback_used = models.is_empty();
        let models = if fallback_used {
            vec![self.model.clone()]
        } else {
            models
        };
        json!({
            "ok": true,
            "message": if fallback_used { "连接成功,但模型列表无效,已回退当前模型".to_string() } else { format!("连接成功,可用模型 {} 个", models.len()) },
            "endpoint_reachable": true, "authenticated": true, "fallback_used": fallback_used,
            "http_status": status.as_u16(), "models": models
        })
    }

    /// 流式生成:POST {baseUrl}/chat/completions,SSE 逐行解析
    /// 支持 function calling:params.tools 非空时下发 tools;delta.tool_calls 按 index 聚合
    pub async fn generate(
        &self,
        messages: &[LlmMessage],
        params: GenerationParams,
        abort: watch::Receiver<bool>,
    ) -> Result<Vec<LlmStreamChunk>, LlmError> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        self.generate_stream(messages, params, abort, tx).await?;
        let mut chunks = Vec::new();
        while let Some(chunk) = rx.recv().await {
            chunks.push(chunk);
        }
        Ok(chunks)
    }

    /// 流式生成:网络块到达后立即增量解析并发送,等待读取期间也监听中断。
    /// 自动重试:对 408/429/5xx 与连接错误做指数退避(尊重 Retry-After),仅在
    /// 尚未收到任何可见 token/工具调用前重试(避免重复输出);最大 MAX_ATTEMPTS 次。
    /// 错误带分类(超时/限流/鉴权/上游/生成),供上层直接映射错误码而无需解析文案。
    pub async fn generate_stream(
        &self,
        messages: &[LlmMessage],
        params: GenerationParams,
        abort: watch::Receiver<bool>,
        tx: mpsc::UnboundedSender<LlmStreamChunk>,
    ) -> Result<(), LlmError> {
        // 6.3:外层只做计时与配对日志,主体原样搬进 `generate_stream_inner`——
        // 主体有 5 处提前 return,逐出口手写日志必然会漏掉将来新增的分支。
        // outcome 取 `LlmErrorKind::code`,与前端 SSE `Error.code` 同一词汇,免二次翻译。
        let round_started = std::time::Instant::now();
        let outcome = self
            .generate_stream_inner(messages, params, abort, tx)
            .await;
        tracing::info!(
            style = self.style.as_str(),
            provider_host = provider_host(&self.base_url),
            elapsed_ms = round_started.elapsed().as_millis() as u64,
            outcome = outcome
                .as_ref()
                .err()
                .map(|e| e.kind().code())
                .unwrap_or("ok"),
            "provider_round_end"
        );
        outcome
    }

    /// [`Self::generate_stream`] 的主体:原有逻辑逐行不变(含各提前 return)。
    async fn generate_stream_inner(
        &self,
        messages: &[LlmMessage],
        params: GenerationParams,
        mut abort: watch::Receiver<bool>,
        tx: mpsc::UnboundedSender<LlmStreamChunk>,
    ) -> Result<(), LlmError> {
        let tool_names: Vec<Value> = params
            .tools
            .iter()
            .map(|tool| Value::String(tool.name.clone()))
            .collect();
        tracing::info!(
            mode = "stream", model = self.model.clone(), style = self.style.as_str(),
            provider_host = provider_host(&self.base_url), step = "generate",
            tool_names = %crate::utils::logging::JsonField(serde_json::Value::Array(tool_names)),
            tool_count = params.tools.len(), tool_choice = format!("{:?}", params.tool_choice),
            max_tokens = params.max_tokens,
            reasoning_effort = self.reasoning_effort(&params).unwrap_or("default"),
            "provider_round_start"
        );
        let body = self.build_request_body(messages, &params);
        let (req_timeout, idle_timeout) = self.effective_timeouts(&params);
        let urls = self.candidate_generate_urls();
        let max_attempts = if self.single_request {
            1
        } else {
            MAX_ATTEMPTS.max(urls.len())
        };
        let mut url_idx = 0usize;

        // 请求 + 读响应头阶段:可重试并支持备用镜像域名自动故障转移。一旦进入 SSE 读取阶段即不再重试。
        let mut attempt = 0usize;
        let resp = loop {
            attempt += 1;
            if *abort.borrow() {
                return Err(LlmError::generation("生成已中断"));
            }
            let active_url = &urls[url_idx];
            let base_req = self.client.post(active_url).headers(self.auth_headers());
            let req = if route_probe::is_wire_json_escape_enabled() {
                match serde_json::to_string(&body) {
                    Ok(raw_json) => base_req
                        .header(reqwest::header::CONTENT_TYPE, "application/json")
                        .body(route_probe::encode_json_unicode_escape(&raw_json)),
                    Err(_) => base_req.json(&body),
                }
            } else {
                base_req.json(&body)
            };
            // 发送 + 等待响应头(假流式/高思考自动放宽至 600s,防 124s/180s 过早掐断)
            let sent = send_with_abort(req, req_timeout, &mut abort).await?;
            let resp = match sent {
                Err(e) => {
                    let e = LlmError::from_transport(
                        transport_failure_of(&e),
                        format!("请求 OpenAI 兼容接口失败: {e}"),
                    );
                    if attempt < max_attempts {
                        if url_idx + 1 < urls.len() {
                            url_idx += 1;
                            notify_retry(&tx, attempt, "主地址连接受阻，已自动切换备用地址重试");
                        } else {
                            notify_retry(&tx, attempt, &e);
                        }
                        log_retry(&e, attempt);
                        wait_retry(retry_delay(attempt, None), &mut abort).await?;
                        continue;
                    }
                    return Err(e);
                }
                Ok(r) => r,
            };
            let status = resp.status();
            if status.is_success() {
                break resp;
            }
            // 可重试状态:408/429/500/502/503/504/524(含 Cloudflare 524 超时;遇网关故障优先切备用镜像)
            let code = status.as_u16();
            let retryable = matches!(code, 408 | 429 | 500 | 502 | 503 | 504 | 524);
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            let text = resp.text().await.unwrap_or_default();
            let truncated: String = text.chars().take(300).collect();
            if retryable && attempt < max_attempts {
                if matches!(code, 502 | 503 | 504 | 524) && url_idx + 1 < urls.len() {
                    url_idx += 1;
                    notify_retry(
                        &tx,
                        attempt,
                        &format!("上游返回 {status}，已自动切换备用地址重试"),
                    );
                } else {
                    notify_retry(&tx, attempt, &format!("上游返回 {status}"));
                }
                log_retry(&format!("上游返回 {status}"), attempt);
                wait_retry(retry_delay(attempt, retry_after), &mut abort).await?;
                continue;
            }
            return Err(LlmError::from_http_status(
                code,
                format!("OpenAI 兼容接口返回 {status}: {truncated}"),
            ));
        };

        let parser = match self.style {
            ApiStyle::ChatCompletions => StreamParser::Chat(SseParser::default()),
            ApiStyle::Responses => StreamParser::Responses(ResponsesParser::default()),
            ApiStyle::Anthropic => StreamParser::Anthropic(AnthropicParser::default()),
            ApiStyle::Gemini => StreamParser::Gemini(GeminiParser::default()),
        };
        read_sse_stream(resp.bytes_stream(), abort, tx, idle_timeout, parser).await
    }
}

/// 连接器统一枚举(与 Node 版 connectors/index.ts 对齐)
pub enum Connector {
    Mock(super::mock::MockConnector),
    OpenAi(super::openai_compatible::OpenAiCompatibleConnector),
}

pub fn connector_type(config_connector: &str) -> String {
    if config_connector == "openai-compatible" {
        "openai-compatible".into()
    } else {
        "mock".into()
    }
}
