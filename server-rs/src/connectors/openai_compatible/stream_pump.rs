// 三方言 SSE 解析门面与空闲看门狗流读取泵。
use super::anthropic_parser::AnthropicParser;
use super::gemini_parser::GeminiParser;
use super::responses_parser::ResponsesParser;
use super::sse_parser::SseParser;
use crate::models::llm_error::{LlmError, TransportFailure};
use crate::models::types::LlmStreamChunk;
use futures::StreamExt;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// 三方言解析器统一门面(读取循环与空闲看门狗只依赖 push/finish/is_done 三件事)。
/// 与 `read_sse_stream` 同为模块内私有(crate 内无其它调用者),可见性对齐避免告警。
pub(super) enum StreamParser {
    Chat(SseParser),
    Responses(ResponsesParser),
    Anthropic(AnthropicParser),
    Gemini(GeminiParser),
}

impl StreamParser {
    fn push(&mut self, bytes: &[u8], out: &mut Vec<LlmStreamChunk>) -> Result<usize, LlmError> {
        match self {
            StreamParser::Chat(p) => p.push(bytes, out),
            StreamParser::Responses(p) => p.push(bytes, out),
            StreamParser::Anthropic(p) => p.push(bytes, out),
            StreamParser::Gemini(p) => p.push(bytes, out),
        }
    }

    fn finish(&mut self, out: &mut Vec<LlmStreamChunk>) -> Result<(), LlmError> {
        match self {
            StreamParser::Chat(p) => p.finish(out),
            StreamParser::Responses(p) => p.finish(out),
            StreamParser::Anthropic(p) => p.finish(out),
            StreamParser::Gemini(p) => p.finish(out),
        }
    }

    fn is_done(&self) -> bool {
        match self {
            StreamParser::Chat(p) => p.is_done(),
            StreamParser::Responses(p) => p.is_done(),
            StreamParser::Anthropic(p) => p.is_done(),
            StreamParser::Gemini(p) => p.is_done(),
        }
    }
}

/// 读取 SSE 响应流直到 `[DONE]` / EOF / 出错,边解析边把块推给 `tx`。
///
/// 空闲看门狗口径(2026-09-18 修正,`docs/经验.md` E45):只有**解析出有效数据事件**
/// (合法 JSON 的 `data:`、或 `[DONE]`)才算上游有推进并按此重置计时。此前按「收到任何
/// 字节」重置——上游建流后只发 SSE 注释心跳(`: ping`)同样产生字节,看门狗永不触发,
/// 读取循环可无限挂起(task 状态永久停在 running)。注释行不是产出,不得为停滞续命。
///
/// `abort` 优先于读取(`biased`):用户停止时立即返回,不被上游的连续字节拖住。
/// 不用 `Sleep::reset`:经 Pin 包装 reset 在 select 循环中会立即完成(已实测踩坑),
/// 故改为每轮按「剩余额度」新建 sleep。
pub(super) async fn read_sse_stream<S, B, E>(
    stream: S,
    mut abort: watch::Receiver<bool>,
    tx: mpsc::UnboundedSender<LlmStreamChunk>,
    idle_timeout: Duration,
    mut parser: StreamParser,
) -> Result<(), LlmError>
where
    S: futures::Stream<Item = Result<B, E>>,
    B: AsRef<[u8]>,
    E: std::fmt::Display,
{
    // 就地 pin:不为调用方附加 Unpin 约束(组合流如 then/chain 常非 Unpin)
    tokio::pin!(stream);
    // 最近一次「有效数据事件」的时刻;空闲计时以它为基准
    let mut last_progress = std::time::Instant::now();
    loop {
        // 先在循环顶部判定期限,再进 select。
        //
        // 为什么不能只靠 select 里的 sleep 分支(2026-09-18 实现时踩到并修):
        // `biased` 让分支按书写顺序优先轮询,而心跳刷屏时 `stream.next()` 恒就绪——
        // 每轮循环都在 stream 分支返回、sleep 分支被新建后立刻丢弃,计时器永远走不到
        // 完成,看门狗失效(上游狂发注释即可让读取无限循环)。顶部判定不依赖分支被轮到,
        // 只要时间真的过去了就必然收敛。
        if last_progress.elapsed() >= idle_timeout {
            let waited_ms = last_progress.elapsed().as_millis() as u64;
            tracing::warn!(
                waited_ms = waited_ms,
                timeout_s = idle_timeout.as_secs(),
                "SSE 流空闲超时触发(阈值内未收到有效数据事件,注释心跳不计)"
            );
            return Err(LlmError::timeout(format!(
                "上游流停滞超时({}s 未产出任何数据),已中止本次生成",
                idle_timeout.as_secs()
            )));
        }
        let remaining = idle_timeout.saturating_sub(last_progress.elapsed());
        tokio::select! {
            biased;
            changed = abort.changed() => {
                if changed.is_err() || *abort.borrow() {
                    return Err(LlmError::generation("生成已中断"));
                }
            }
            next = stream.next() => match next {
                Some(Ok(bytes)) => {
                    let mut chunks = Vec::new();
                    // 解析失败自带分类(非法 UTF-8/JSON、坏工具参数 → 生成层失败;
                    // 流内上游错误对象按结构化字段分类)
                    let progressed = parser.push(bytes.as_ref(), &mut chunks)? > 0;
                    if progressed {
                        last_progress = std::time::Instant::now();
                    }
                    for chunk in chunks {
                        // 有意丢弃 SendError:接收端关闭即原因本身,文案已等价表达
                        tx.send(chunk)
                            .map_err(|_| LlmError::generation("生成接收端已关闭"))?;
                    }
                    if parser.is_done() {
                        break;
                    }
                    // 未产出数据时让出一次(2026-09-18 实测踩到):上游高频发注释心跳时
                    // 本分支恒就绪,循环将不再有 await 让点,独占 worker 线程并饿死同线程
                    // 的其它任务(单线程运行时下表现为中断信号都送不进来)。让出后由顶部
                    // 的时限判定收敛,不靠 sleep 分支被轮到。
                    if !progressed {
                        tokio::task::yield_now().await;
                    }
                }
                Some(Err(e)) => {
                    // 响应体读取中断(流中途断开)→ 可重试的上游故障
                    return Err(LlmError::from_transport(
                        TransportFailure::Body,
                        format!("读取响应失败: {e}"),
                    ));
                }
                None => break,
            },
            // 长时间无任何字节:此分支负责让等待可中断且不空转(到点即判停滞)
            _ = tokio::time::sleep(remaining) => {
                let waited_ms = last_progress.elapsed().as_millis() as u64;
                tracing::warn!(
                    waited_ms = waited_ms,
                    timeout_s = idle_timeout.as_secs(),
                    "SSE 流空闲超时触发(阈值内未收到有效数据事件,注释心跳不计)"
                );
                return Err(LlmError::timeout(format!(
                    "上游流停滞超时({}s 未产出任何数据),已中止本次生成",
                    idle_timeout.as_secs()
                )));
            }
        }
    }
    let mut chunks = Vec::new();
    parser.finish(&mut chunks)?;
    for chunk in chunks {
        // 有意丢弃 SendError:接收端关闭即原因本身,文案已等价表达
        tx.send(chunk)
            .map_err(|_| LlmError::generation("生成接收端已关闭"))?;
    }
    Ok(())
}

