// 路由/掉包只读体检器（V1～V4 硬指纹 + 流式形态综合评估）：
//   V1 (v1_verified): 响应模型一致且具备原生硬指纹/思考签名（或完整思考链+正常流式）
//   V2 (v2_echo):     常规回显一致，无硬指纹但流式与耗时正常
//   V3 (v3_suspect):  疑似路由/假流式（单包一口气吐长文、高阶思考模型零思考闪吐、内容审查/早断流）
//   V4 (v4_mismatch): 上游返回模型名与请求模型明显跨系不匹配（确认换模/降级）
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RouteHealthReport {
    /// "v1_verified" | "v2_echo" | "v3_suspect" | "v4_mismatch"
    pub level: String,
    pub requested_model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_fingerprint: Option<String>,
    pub has_thought_signature: bool,
    pub ttft_ms: u64,
    pub total_ms: u64,
    pub token_chunks: usize,
    pub content_chars: usize,
    pub reasoning_chars: usize,
    pub reasoning_tokens: i64,
    pub completion_tokens: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_per_sec: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chars_per_sec: Option<f64>,
    pub non_stream_dump: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// 简短中文诊断摘要，便于前端弹层直接展示
    pub reasons: Vec<String>,
}

pub(crate) struct RouteHealthTracker {
    requested_model: String,
    started_at: Instant,
    first_output_ms: Option<u64>,
    response_model: Option<String>,
    response_id: Option<String>,
    system_fingerprint: Option<String>,
    has_thought_signature: bool,
    token_chunks: usize,
    content_chars: usize,
    reasoning_chars: usize,
    reasoning_tokens: i64,
    completion_tokens: i64,
    finish_reason: Option<String>,
}

impl RouteHealthTracker {
    pub(crate) fn new(requested_model: impl Into<String>) -> Self {
        Self {
            requested_model: requested_model.into(),
            started_at: Instant::now(),
            first_output_ms: None,
            response_model: None,
            response_id: None,
            system_fingerprint: None,
            has_thought_signature: false,
            token_chunks: 0,
            content_chars: 0,
            reasoning_chars: 0,
            reasoning_tokens: 0,
            completion_tokens: 0,
            finish_reason: None,
        }
    }

    pub(crate) fn on_meta(
        &mut self,
        response_model: Option<String>,
        response_id: Option<String>,
        system_fingerprint: Option<String>,
        has_thought_signature: bool,
    ) {
        if self.response_model.is_none() {
            self.response_model = response_model;
        }
        if self.response_id.is_none() {
            self.response_id = response_id;
        }
        if self.system_fingerprint.is_none() {
            self.system_fingerprint = system_fingerprint;
        }
        if has_thought_signature {
            self.has_thought_signature = true;
        }
    }

    pub(crate) fn on_token(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.first_output_ms.is_none() {
            self.first_output_ms = Some(self.started_at.elapsed().as_millis() as u64);
        }
        self.token_chunks += 1;
        self.content_chars += text.chars().count();
    }

    pub(crate) fn on_reasoning(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.first_output_ms.is_none() {
            self.first_output_ms = Some(self.started_at.elapsed().as_millis() as u64);
        }
        self.reasoning_chars += text.chars().count();
    }

    pub(crate) fn on_usage(&mut self, completion_tokens: i64, reasoning_tokens: i64) {
        if completion_tokens > 0 {
            self.completion_tokens = self.completion_tokens.max(completion_tokens);
        }
        if reasoning_tokens > 0 {
            self.reasoning_tokens = self.reasoning_tokens.max(reasoning_tokens);
        }
    }

    pub(crate) fn on_finish(&mut self, reason: &str) {
        if !reason.is_empty() {
            self.finish_reason = Some(reason.to_string());
        }
    }

    pub(crate) fn finalize(self) -> RouteHealthReport {
        let total_ms = self.started_at.elapsed().as_millis() as u64;
        let ttft_ms = self.first_output_ms.unwrap_or(total_ms);
        evaluate_route_health(RouteHealthObservation {
            requested_model: self.requested_model,
            response_model: self.response_model,
            response_id: self.response_id,
            system_fingerprint: self.system_fingerprint,
            has_thought_signature: self.has_thought_signature,
            ttft_ms,
            total_ms,
            token_chunks: self.token_chunks,
            content_chars: self.content_chars,
            reasoning_chars: self.reasoning_chars,
            reasoning_tokens: self.reasoning_tokens,
            completion_tokens: self.completion_tokens,
            finish_reason: self.finish_reason,
        })
    }
}

#[derive(Debug, Clone)]
pub struct RouteHealthObservation {
    pub requested_model: String,
    pub response_model: Option<String>,
    pub response_id: Option<String>,
    pub system_fingerprint: Option<String>,
    pub has_thought_signature: bool,
    pub ttft_ms: u64,
    pub total_ms: u64,
    pub token_chunks: usize,
    pub content_chars: usize,
    pub reasoning_chars: usize,
    pub reasoning_tokens: i64,
    pub completion_tokens: i64,
    pub finish_reason: Option<String>,
}

/// 宽松归一模型名，剥离常见公益站前缀/日期后缀（如 `抗截断-pg-gemini-4-argon` → `gemini-4-argon`），
/// 仅在真正跨模型/跨档位不匹配时才判 V4，避免给正常公益站渠道误报。
fn normalize_model_core(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let stripped = lower.rsplit('/').next().unwrap_or(&lower);
    // 若包含已知模型族锚点，截去前面的中文/渠道前缀（如 抗截断-pg- / [满血]- 等）
    for anchor in [
        "gemini-",
        "claude-",
        "gpt-",
        "o1-",
        "o3-",
        "o4-",
        "deepseek-",
        "qwen",
        "grok-",
        "llama-",
    ] {
        if let Some(pos) = stripped.find(anchor) {
            return stripped[pos..].to_string();
        }
    }
    stripped.to_string()
}

fn models_compatible(requested: &str, response: &str) -> bool {
    let req = normalize_model_core(requested);
    let resp = normalize_model_core(response);
    if req.is_empty() || resp.is_empty() {
        return true;
    }
    if req == resp || resp.starts_with(&req) || req.starts_with(&resp) {
        return true;
    }
    // 兼容末尾版本号/日期差异（如 claude-sonnet-4-5 vs claude-sonnet-4-5-20250929）
    let req_base = req.trim_end_matches("-latest").trim_end_matches("-preview");
    let resp_base = resp
        .trim_end_matches("-latest")
        .trim_end_matches("-preview");
    !req_base.is_empty()
        && !resp_base.is_empty()
        && (resp_base.starts_with(req_base) || req_base.starts_with(resp_base))
}

fn looks_like_reasoning_tier_model(requested: &str) -> bool {
    let lower = normalize_model_core(requested);
    [
        "thinking",
        "reasoner",
        "gemini-4-argon",
        "gemini-4-hydrogen",
        "gemini-4-carbon",
        "gemini-4-neon",
        "gemini-2.5-pro",
        "gemini-3-pro",
        "gemini-3.1-pro",
        "claude-opus-4",
        "deepseek-r1",
        "deepseek-v4",
        "o1-",
        "o3-",
        "o4-",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

pub fn evaluate_route_health(obs: RouteHealthObservation) -> RouteHealthReport {
    // 公益站「抗截断-」「假流式-」通道会在服务端缓冲完整正文后单包下发，属预期行为，不误报单包假流式
    let is_buffered_channel = {
        let lower = obs.requested_model.to_ascii_lowercase();
        lower.contains("抗截断") || lower.contains("假流式") || lower.contains("pseudo")
    };
    let non_stream_dump = !is_buffered_channel && obs.token_chunks <= 2 && obs.content_chars >= 200;
    let tokens_per_sec = if obs.completion_tokens > 0 && obs.total_ms >= 250 {
        let secs = (obs.total_ms as f64) / 1000.0;
        Some(((obs.completion_tokens as f64) / secs * 10.0).round() / 10.0)
    } else {
        None
    };
    let chars_per_sec = if obs.content_chars > 0 && obs.total_ms >= 250 {
        let secs = (obs.total_ms as f64) / 1000.0;
        Some(((obs.content_chars as f64) / secs * 10.0).round() / 10.0)
    } else {
        None
    };

    let mut reasons: Vec<String> = Vec::new();

    // 1. V4：响应模型与请求模型明显不匹配
    let model_mismatch = obs
        .response_model
        .as_deref()
        .is_some_and(|resp| !models_compatible(&obs.requested_model, resp));
    if model_mismatch {
        if let Some(resp) = obs.response_model.as_deref() {
            reasons.push(format!(
                "响应模型（{resp}）与请求模型（{}）不匹配",
                obs.requested_model
            ));
        }
    }

    // 2. V3：强流式/思考特征异常
    let mut suspect = false;
    if non_stream_dump {
        suspect = true;
        reasons.push(format!(
            "单包假流式吐出（仅 {} 个分片却包含 {} 字）",
            obs.token_chunks, obs.content_chars
        ));
    }
    if obs.finish_reason.as_deref() == Some("content_filter") {
        suspect = true;
        reasons.push("上游返回 content_filter 截断".to_string());
    }
    let has_thinking =
        obs.reasoning_chars > 0 || obs.reasoning_tokens > 0 || obs.has_thought_signature;
    if looks_like_reasoning_tier_model(&obs.requested_model)
        && !has_thinking
        && obs.content_chars >= 180
        && obs.total_ms > 0
    {
        if obs.total_ms < 2500 {
            suspect = true;
            reasons.push("高阶思考模型出现零思考且 2.5 秒内闪吐长文，疑似被路由降级".to_string());
        } else if chars_per_sec.is_some_and(|cps| cps >= 100.0)
            && (obs.ttft_ms < 8000 || (is_buffered_channel && obs.total_ms < 15000))
        {
            let cps = chars_per_sec.unwrap_or(0.0);
            let ttft_s = (obs.ttft_ms as f64) / 1000.0;
            suspect = true;
            reasons.push(format!(
                "高阶模型零思考且异常高速输出（{cps:.0} 字/s，首字 {ttft_s:.1}s），高度疑似后台暗中降级"
            ));
        }
    }

    let level = if model_mismatch {
        "v4_mismatch"
    } else if suspect {
        "v3_suspect"
    } else if obs.has_thought_signature
        || obs.system_fingerprint.is_some()
        || (has_thinking && obs.token_chunks > 2)
    {
        if reasons.is_empty() {
            reasons.push("响应模型与硬指纹/流式特征一致".to_string());
        }
        "v1_verified"
    } else {
        if reasons.is_empty() {
            reasons.push("常规回显一致，流式与耗时未见明显异常".to_string());
        }
        "v2_echo"
    };

    RouteHealthReport {
        level: level.to_string(),
        requested_model: obs.requested_model,
        response_model: obs.response_model,
        response_id: obs.response_id,
        system_fingerprint: obs.system_fingerprint,
        has_thought_signature: obs.has_thought_signature,
        ttft_ms: obs.ttft_ms,
        total_ms: obs.total_ms,
        token_chunks: obs.token_chunks,
        content_chars: obs.content_chars,
        reasoning_chars: obs.reasoning_chars,
        reasoning_tokens: obs.reasoning_tokens,
        completion_tokens: obs.completion_tokens,
        tokens_per_sec,
        chars_per_sec,
        non_stream_dump,
        finish_reason: obs.finish_reason,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_obs() -> RouteHealthObservation {
        RouteHealthObservation {
            requested_model: "抗截断-pg-gemini-4-argon".into(),
            response_model: Some("gemini-4-argon".into()),
            response_id: Some("chatcmpl-01".into()),
            system_fingerprint: None,
            has_thought_signature: true,
            ttft_ms: 950,
            total_ms: 5200,
            token_chunks: 42,
            content_chars: 320,
            reasoning_chars: 180,
            reasoning_tokens: 120,
            completion_tokens: 260,
            finish_reason: Some("stop".into()),
        }
    }

    #[test]
    fn classifies_v1_v2_v3_and_v4_accurately() {
        // V1: 带公益站前缀的请求名与裸模型名宽松匹配 + 硬签名
        let v1 = evaluate_route_health(base_obs());
        assert_eq!(v1.level, "v1_verified");
        assert!(!v1.non_stream_dump);

        // V2: 无硬签名/无思考但常规模型流式正常
        let mut o2 = base_obs();
        o2.requested_model = "gpt-4o".into();
        o2.response_model = Some("gpt-4o-2024-11-20".into());
        o2.has_thought_signature = false;
        o2.reasoning_chars = 0;
        o2.reasoning_tokens = 0;
        let v2 = evaluate_route_health(o2);
        assert_eq!(v2.level, "v2_echo");

        // V3a: 单包假流式（非抗截断/假流式声明通道）
        let mut o3 = base_obs();
        o3.requested_model = "pg-gemini-4-argon".into();
        o3.token_chunks = 1;
        o3.content_chars = 350;
        let v3 = evaluate_route_health(o3);
        assert_eq!(v3.level, "v3_suspect");
        assert!(v3.non_stream_dump);

        // 抗截断通道显式服务端缓冲单包下发，不误报单包假流式
        let mut o3_buf = base_obs();
        o3_buf.token_chunks = 1;
        o3_buf.content_chars = 1084;
        let v3_buf = evaluate_route_health(o3_buf);
        assert!(!v3_buf.non_stream_dump);

        // V3b: 高阶思考模型零思考闪吐
        let mut o3b = base_obs();
        o3b.has_thought_signature = false;
        o3b.reasoning_chars = 0;
        o3b.reasoning_tokens = 0;
        o3b.total_ms = 1200;
        o3b.content_chars = 260;
        let v3b = evaluate_route_health(o3b);
        assert_eq!(v3b.level, "v3_suspect");

        // V3c: 高阶模型零思考 + 异常高速吐字（如 5.45s 吐 778 字 ≈ 143 字/s）
        let mut o3c = base_obs();
        o3c.requested_model = "pg-gemini-4-argon".into();
        o3c.response_model = Some("pg-gemini-4-argon".into());
        o3c.has_thought_signature = false;
        o3c.reasoning_chars = 0;
        o3c.reasoning_tokens = 0;
        o3c.ttft_ms = 5373;
        o3c.total_ms = 5455;
        o3c.token_chunks = 18;
        o3c.content_chars = 778;
        let v3c = evaluate_route_health(o3c);
        assert_eq!(v3c.level, "v3_suspect");
        assert!(v3c.reasons.iter().any(|r| r.contains("暗中降级")));

        // V3d: 抗截断缓冲通道零思考 + 9 秒吐 1917 字（213 字/s，首字即总耗时 8.97s），仍应标为 V3 暗降
        let mut o3d = base_obs();
        o3d.requested_model = "抗截断-pg-gemini-4-argon".into();
        o3d.response_model = Some("抗截断-pg-gemini-4-argon".into());
        o3d.has_thought_signature = false;
        o3d.reasoning_chars = 0;
        o3d.reasoning_tokens = 0;
        o3d.ttft_ms = 8967;
        o3d.total_ms = 8968;
        o3d.token_chunks = 1;
        o3d.content_chars = 1917;
        let v3d = evaluate_route_health(o3d);
        assert_eq!(v3d.level, "v3_suspect");
        assert!(!v3d.non_stream_dump);
        assert!(v3d.reasons.iter().any(|r| r.contains("暗中降级")));

        // V2b: 4H 正常首字 13.9s、63 字/s 无官方签名（PG 桥接站正常表现，不应误报 V3）
        let mut o2b = base_obs();
        o2b.requested_model = "pg-gemini-4-hydrogen".into();
        o2b.response_model = Some("pg-gemini-4-hydrogen".into());
        o2b.has_thought_signature = false;
        o2b.reasoning_chars = 0;
        o2b.reasoning_tokens = 0;
        o2b.ttft_ms = 13900;
        o2b.total_ms = 14100;
        o2b.token_chunks = 60;
        o2b.content_chars = 889;
        let v2b = evaluate_route_health(o2b);
        assert_eq!(v2b.level, "v2_echo");

        // V4: 明确跨档位/跨模型偷换
        let mut o4 = base_obs();
        o4.response_model = Some("gemini-2.0-flash".into());
        let v4 = evaluate_route_health(o4);
        assert_eq!(v4.level, "v4_mismatch");
    }
}
