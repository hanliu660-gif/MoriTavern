// 生成请求自动重试:退避计算 / 可中断等待 / 重试日志(自 openai_compatible.rs 迁入)
use crate::models::llm_error::LlmError;
use crate::models::types::LlmStreamChunk;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// 生成请求自动重试次数上限(总尝试次数 = 1 + 重试次数)
pub(super) const MAX_ATTEMPTS: usize = 3;

/// 重试退避:base 500ms 指数增长(2^(attempt-1)),上限 5s,加 ≤250ms jitter;
/// 提供 Retry-After(秒)时以其为准(上限 30s,防止误配过大)。
pub(super) fn retry_delay(attempt: usize, retry_after: Option<u64>) -> Duration {
    if let Some(secs) = retry_after {
        return Duration::from_secs(secs.min(30));
    }
    let base_ms = 500u64.saturating_mul(1u64 << (attempt.saturating_sub(1) as u32));
    let base_ms = base_ms.min(5000);
    // 无 rand 依赖:以系统时钟纳秒做轻量 jitter,避免多请求同时重试打满上游
    let jitter = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 % 250)
        .unwrap_or(0);
    Duration::from_millis(base_ms + jitter)
}

/// 重试等待:可响应中断(abort 时立即返回 Err,不空等退避)
pub(super) async fn wait_retry(
    delay: Duration,
    abort: &mut watch::Receiver<bool>,
) -> Result<(), LlmError> {
    tokio::select! {
        _ = tokio::time::sleep(delay) => Ok(()),
        changed = abort.changed() => {
            if changed.is_err() || *abort.borrow() {
                Err(LlmError::generation("生成已中断"))
            } else {
                Ok(())
            }
        }
    }
}

/// 发送请求并等待响应头：同时受 `timeout` 与用户中断 `abort` 约束。
///
/// 相比裸 `tokio::time::timeout(req.send())`，长上下文/思考/假流式模型把响应头上限放宽到
/// 180s 后，用户点击「停止」仍可在毫秒内立刻中止底层 HTTP 请求，不会干等超时。
pub(super) async fn send_with_abort(
    req: reqwest::RequestBuilder,
    timeout: Duration,
    abort: &mut watch::Receiver<bool>,
) -> Result<Result<reqwest::Response, reqwest::Error>, LlmError> {
    if *abort.borrow() {
        return Err(LlmError::generation("生成已中断"));
    }
    tokio::select! {
        res = tokio::time::timeout(timeout, req.send()) => match res {
            Ok(inner) => Ok(inner),
            Err(_) => Err(LlmError::timeout(format!(
                "等待模型响应头超时({}s)，已停止重发以避免重复扣费",
                timeout.as_secs()
            ))),
        },
        changed = abort.changed() => {
            if changed.is_err() || *abort.borrow() {
                Err(LlmError::generation("生成已中断"))
            } else {
                Err(LlmError::generation("生成已中断"))
            }
        }
    }
}

/// 记录重试日志(不向 SSE 流注入事件——LlmStreamChunk 无提示通道,避免协议侵入)
pub(super) fn log_retry(msg: &str, attempt: usize) {
    tracing::info!(message = msg.to_string(), attempt = attempt, "模型请求重试");
}

/// 重试提示(HB-4,2026-09-18):等待退避前向流通道发一条 Retry chunk,由引擎翻译为
/// SseEvent::Retry——此前重试只写 tracing,界面表现为「停几十秒然后报错」。
///
/// 与 log_retry 的分工:日志给排障,chunk 给用户。发送失败(接收端已关闭)静默忽略:
/// 重试提示是尽力而为的可观测性,不得影响重试与生成本身。
pub(super) fn notify_retry(
    tx: &mpsc::UnboundedSender<LlmStreamChunk>,
    attempt: usize,
    reason: &str,
) {
    let _ = tx.send(LlmStreamChunk::Retry {
        attempt,
        max: MAX_ATTEMPTS,
        reason: reason.to_string(),
    });
}
