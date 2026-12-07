// Mock 连接器(与 Node 版 connectors/mock.ts 对齐):逐字流式 + 固定回复
// 测试钩子:最后一条 user 消息含 [[tool:name {...}]] 时,首轮返回 ToolCall 分块;
// 后续轮次(消息数组含 role="tool" 结果)返回固定回复 —— 供集成测试验证工具循环。
// [[tool_raw:name {...}]] 模拟「max_tokens 把 tool_call 参数 JSON 切成半截」
// (任务引擎截断自愈,问题①);has_tool_result 固定回复分支内含回复钩子守卫
// ([[reply_if:]]/[[reply:]] 优先,规划器侦察轮后的计划 JSON 产出用,问题②)。
// [[tool_if:子串|name {...}]] 为**系统门控版工具钩子**(RPFLOW):仅当任一 system 含
// 该子串时产出 ToolCall,用于按步骤精确投喂(deep 流程草稿/正文步无工具,
// [[tool:]] 在 mock 的「空列表=全放行」语义下无法区分步骤)。
use crate::models::llm_error::{LlmError, LlmErrorKind};
use crate::models::types::{GenerationParams, LlmMessage, LlmStreamChunk, ToolCallArgs};
use tokio::sync::watch;

/// [[tool_raw:]] 钩子的截断预算门限:max_tokens 低于该值视为「输出预算不足」,
/// 返回左半 arguments(非法 JSON)+ Finish{length};达到即返回完整 tool_call。
/// 取值须落在任务侧首轮输出预算与自愈翻倍值之间,使首轮截断、重发充足
/// ——与 `TRUNC_TEXT_MIN_BUDGET` 同款「夹在首轮与翻倍值之间」口径。
/// 首轮预算随任务缺省演进:TM-GEN-1 前 1024(门限 2048)→ TM-GEN-1 起 4096(门限 8192)
/// → TM-SET-1 起 8192(门限 16384)→ TPROF-1 起 32768(门限 49152)→ TPROF-2 起 65536(门限本值 98304,翻倍后 131072 充足)。
/// **改任务缺省输出上限时必须同批改本值**:否则首轮直接达到门限,四个截断自愈用例会
/// 静默失去「首轮截断」形态(见文件末的常量关系单测)。
const TOOL_RAW_MIN_BUDGET: u32 = 98_304;

/// [[trunc_text:]]/[[trunc_fail:]] 钩子的截断预算门限:max_tokens 低于该值视为
/// 「输出预算不足」返回半截文本 + Finish{length};达到即视为「自愈翻倍后的重发」。
/// 取值须落在 generate-raw 结构化下限(8192)与首轮翻倍值(16384)之间,
/// 使首轮截断、重发充足(2026-09-13 generate-raw 自愈循环端点级测试用)。
const TRUNC_TEXT_MIN_BUDGET: u32 = 12_000;

#[derive(Clone)]
pub struct MockConnector;

impl MockConnector {
    pub fn new() -> Self {
        MockConnector
    }

    pub fn list_models(&self) -> Vec<String> {
        vec!["mock-demo".to_string()]
    }

    pub fn test(&self) -> (bool, String) {
        (true, "Mock 连接器就绪(演示模式)".to_string())
    }

    /// 逐字流式输出固定回复;每字符 sleep 一个定时器周期(默认 8ms);abort 时返回带分类的错误(取消由调用方按 abort 标志判定)
    pub async fn generate(
        &self,
        messages: &[LlmMessage],
        params: GenerationParams,
        abort: watch::Receiver<bool>,
    ) -> Result<Vec<LlmStreamChunk>, LlmError> {
        let mut chunks = Vec::new();
        // 工具循环第二轮:已有 tool 结果 → 返回固定完成回复
        // (先于通用分支检查 tool_loop 多轮钩子,保证显式多轮测试钩子不被通用完成回复短路)
        let has_tool_result = messages.iter().any(|m| m.role == "tool");
        // RPFLOW 非主线步骤判据:草稿/反思/归档步的 system 都带引擎追加的固定段。
        // 主线工具钩子([[tool_loop:]] 家族与 [[tool:]]/[[tool_echo:]]/[[tool_raw:]]/
        // [[mvu_tool:]])是为「同一条 user 消息驱动的一轮工具循环」设计的;这些步骤
        // 复跑同一 user 消息时会让钩子再次产出,造成与主线**重复的工具流量**
        // (实测:9 轮用例被反思/归档步翻倍)。非主线步骤的接线测试统一用
        // [[tool_if:]] / [[reply_if_any:]] 门控(见 engine_characterization 的 RPFLOW 用例)。
        // **刻意不按 `tool_choice=None` 闸钩子**:严格档自定义步骤也传 None,而既有覆盖
        // 依赖 mock 仍产出 ToolCall(证明引擎拒绝派发)——钩子只认步骤 needle。
        // (跨层耦合点:NON_MAINLINE_STEP_NEEDLES 三个 needle 分别取自
        //  planner::DRAFT_PROMPT / planner::ARCHIVE_PROMPT / 反思纪律段,改文案须同步本处。)
        let non_mainline_step = messages.iter().any(|m| {
            m.role == "system"
                && NON_MAINLINE_STEP_NEEDLES
                    .iter()
                    .any(|n| m.content.contains(n))
        });
        let tool_hooks_on = !non_mainline_step;

        // 测试指令取用户目标；交接资料和运行环境证据不得变成驱动指令。
        let last_user = messages
            .iter()
            .rev()
            .filter(|m| !m.content.starts_with("<UNTRUSTED_PROMPT_SOURCE "))
            .find(|m| m.role == "user")
            .map(|m| m.content.clone())
            .unwrap_or_default();
        // [[fail_times:N 消息@分类]] 前 N 次失败后恢复，用于验证原地重试；[[fail:]] 则恒失败。
        // 计数按 marker 全文存进程内 map:测试须使用唯一文案,避免并行用例互相影响。
        if let Some((key, n, msg)) = extract_fail_times_marker(&last_user) {
            let mut map = fail_times_remaining()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let left = map.entry(key).or_insert(n);
            if *left > 0 {
                *left -= 1;
                let (msg, kind) = split_fail_kind(&msg);
                return Err(LlmError::new(kind, msg));
            }
        }
        // 测试钩子:[[fail:消息]] → 模拟模型请求失败(顶层错误终态测试用;
        // 上游错误应产生 Error 事件而非「空内容 finish 伪装成功」)
        if let Some(msg) = extract_fail_marker(&last_user) {
            // [[fail:文案@分类]] 允许测试显式指定分类(如 @timeout/@rate_limited/@auth);
            // 不指定时归为上游错误(mock 无真实 HTTP 状态可映射,不可再解析文案——见
            // models/llm_error.rs 关于删除字符串猜测路径的说明)。
            let (msg, kind) = split_fail_kind(&msg);
            return Err(LlmError::new(kind, msg));
        }

        // 测试钩子:[[echo_temp]] → 回显本次请求的 temperature(TM-GEN-1:执行者建议温度
        // 接线的端到端观测口——请求参数不落库,温度只能靠回显断言;与 TRUNC 系列同属
        // 「mock 是测试脚手架而非模拟器」的既有形态)。
        if last_user.contains("[[echo_temp]]") {
            let reply = format!("温度={}", params.temperature);
            chunks.push(LlmStreamChunk::Token(reply.clone()));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 5,
                completion_tokens: reply.chars().count() as i64,
                total_tokens: 5 + reply.chars().count() as i64,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish {
                reason: "stop".into(),
            });
            return Ok(chunks);
        }

        // 测试钩子:[[tool_loop:name|N args...]] → 前 N 轮持续返回 ToolCall(工具循环轮次
        // 上限边界测试)。mock 无状态:已执行轮数 = 消息数组中 role="tool" 的消息条数
        // (每轮工具执行后回填一条 tool 结果);第 k 轮返回 id=mock-call-k;
        // tool 消息数 >= N 后返回正文,模拟模型完成。
        //
        // 2026-09-14 语义变更(配合工具循环重复调用熔断 P0-2):默认给每轮注入
        // `"_mock_round": k` 判别字段,使各轮「工具名+参数」指纹**互不相同**——
        // 这才是真实 agent 的形态(每次调用携带新信息,如读不同文件)。
        // 需要模拟「模型原地打转」的病态场景时用 [[tool_loop_repeat:name|N args]],
        // 它保持参数逐字相同(供重复调用熔断的回归测试);
        // [[tool_loop_text:name|N args]] 同 plain,但每轮附带一句短正文(HB-1 用例)。
        // [[tool_loop_any:name|N args]] / [[tool_loop_any_text:...]] 是跨提醒轮持久变体
        // (TMR-5 连续只读提醒会追加 user 消息,普通标记届时按既有语义失效)。
        // 注入的判别字段会被工具忽略(read 等只读已知键),不影响工具行为。
        // 测试钩子:[[tool_loop_fail:name|N args]] → 前 N 轮返回 ToolCall,第 N+1 轮
        // 返回上游错误。用于验证「失败/中止循环的已累计 usage 必须落账」：
        // mock 的 [[fail:]] 在首轮就失败，构造不出「先跑 N 轮再失败」的形态。
        if let Some((name, n, args, _, _)) =
            gate_tool(tool_hooks_on, extract_tool_loop_fail_marker(&last_user))
        {
            let executed = messages.iter().filter(|m| m.role == "tool").count();
            if executed < n {
                let arguments = vary_tool_args(&args, executed + 1);
                chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                    id: format!("mock-fail-call-{}", executed + 1),
                    name,
                    arguments,
                }));
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: 5,
                    completion_tokens: 3,
                    total_tokens: 8,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                chunks.push(tool_calls_finish());
                return Ok(chunks);
            }
            return Err(LlmError::new(
                LlmErrorKind::Upstream,
                format!("模拟工具循环第 {} 轮后上游失败", n),
            ));
        }

        if let Some((name, n, args, repeat, text)) = gate_tool(
            tool_hooks_on,
            extract_tool_loop_marker_from_messages(messages, &last_user),
        ) {
            let executed = messages.iter().filter(|m| m.role == "tool").count();
            if executed < n {
                let arguments = if repeat {
                    args
                } else {
                    vary_tool_args(&args, executed + 1)
                };
                if text {
                    // 工具轮附带短正文:循环在此轮被收掉(轮次上限/熔断/预算)时,
                    // 收尾落库的正文就是这一句——否则工具轮正文恒空,无从校验留痕
                    chunks.push(LlmStreamChunk::Token(format!(
                        "（第{}轮说明）",
                        executed + 1
                    )));
                }
                chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                    id: format!("mock-call-{}", executed + 1),
                    name,
                    arguments,
                }));
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: 5,
                    completion_tokens: 3,
                    total_tokens: 8,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                chunks.push(tool_calls_finish());
                return Ok(chunks);
            }
            let reply = "（模拟回复）工具循环已完成,最终回复。";
            chunks.push(LlmStreamChunk::Token(reply.to_string()));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 5,
                completion_tokens: reply.chars().count() as i64,
                total_tokens: 5 + reply.chars().count() as i64,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish {
                reason: "stop".into(),
            });
            return Ok(chunks);
        }

        // 测试钩子:[[tool_echo:name args]] → 首轮返回 2 个 ToolCall(id 不同,模拟并行工具调用);
        // 后续轮(已有 tool 结果)回显完整 LLM 消息结构:assistant 消息带 `[calls:N]` 标记
        // (N = 该 assistant 消息携带的 tool_calls 数),tool 消息为 `[tool] 内容`。
        // 供集成测试断言「一轮并行调用回填为 1 条 assistant(tool_calls=[2]) + 2 条 tool」。
        if let Some((name, args)) = gate_tool(tool_hooks_on, extract_tool_echo_marker(&last_user)) {
            if messages.iter().any(|m| m.role == "tool") {
                let lines: Vec<String> = messages
                    .iter()
                    .map(|m| {
                        let calls = m
                            .tool_calls
                            .as_ref()
                            .map(|cs| format!(" [calls:{}]", cs.len()))
                            .unwrap_or_default();
                        format!("[{}{}] {}", m.role, calls, m.content)
                    })
                    .collect();
                let reply = lines.join("\n---SEP---\n");
                let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
                chunks.push(LlmStreamChunk::Token(reply.clone()));
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: (prompt_chars as f64 / 4.0).ceil() as i64,
                    completion_tokens: (reply.chars().count() as f64 / 4.0).ceil() as i64,
                    total_tokens: (prompt_chars as f64 / 4.0).ceil() as i64
                        + (reply.chars().count() as f64 / 4.0).ceil() as i64,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                chunks.push(LlmStreamChunk::Finish {
                    reason: "stop".into(),
                });
                return Ok(chunks);
            }
            chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                id: "mock-echo-1".into(),
                name: name.clone(),
                arguments: args.clone(),
            }));
            chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                id: "mock-echo-2".into(),
                name,
                arguments: args,
            }));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 5,
                completion_tokens: 3,
                total_tokens: 8,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(tool_calls_finish());
            return Ok(chunks);
        }

        // 测试钩子:[[reply_if_any:子串|内容]] → **任一消息**含标记、且任一 system 消息含
        // 「子串」时回复「内容」。与 [[reply_if:]] 的分工:后者的标记从**末条 user** 提取,
        // 收尾提醒轮(TM-EMPTY-1)追加新 user 消息后会丢标记;本钩子从全量消息提取,
        // 含标记的原消息仍在数组内即持续命中(子串仍只匹配 system,与 [[empty_if:]] 同口径,
        // 提醒轮 system 不变故语义稳定)。置于 [[tool_loop:]] 之后、has_tool_result 之前:
        // 侦察轮的 tool_call 由 tool_loop 分支先行接管,提醒轮(带 tool 结果)由本钩子接住。
        if let Some(reply) = extract_reply_if_any_marker(messages) {
            return Ok(text_reply_chunks(reply, messages));
        }

        if has_tool_result {
            // 回复钩子守卫(问题②规划器侦察):工具结果回填后的再生成,若消息仍携带
            // [[reply_if:]]/[[reply:]] 钩子,应产出钩子指定内容(如规划器侦察轮后的
            // 计划 JSON),而非通用完成回复。既有工具循环测试(user 消息只含
            // [[tool:...]]、不含回复钩子)不受影响;无 tool 结果时回复钩子仍在
            // 下方原位置判定(与 empty_if 等钩子的相对优先级不变)。
            if let Some(reply) = extract_reply_if_marker(&last_user, messages) {
                return Ok(text_reply_chunks(reply, messages));
            }
            if let Some(reply) = extract_reply_marker(&last_user) {
                return Ok(text_reply_chunks(reply, messages));
            }
            let reply = "（模拟回复）工具调用已完成,结果已回填上下文,这是最终的回复内容。";
            chunks.push(LlmStreamChunk::Token(reply.to_string()));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 10,
                completion_tokens: reply.chars().count() as i64,
                total_tokens: 10 + reply.chars().count() as i64,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish {
                reason: "stop".into(),
            });
            return Ok(chunks);
        }

        // 测试钩子:[[tool_if:子串|name {json}]] → 返回 ToolCall(**系统门控版**)
        // 与 [[tool:]] 的分工:标记从**末条 user** 提取,但仅当任一 system 消息含「子串」
        // 时产出。用于按步骤精确投喂工具调用(RPFLOW:deep 模式的草稿/正文步无工具,
        // 标志必须只在反思/归档步生效——[[tool:]] 对「无工具列表」的草稿步同样放行,
        // 无法区分步骤)。反射轮只下发 censor_text/revise_passage/read,同样按
        // tool_offered 过滤(与 [[tool:]] 同口径,防凭空调用未下发工具);
        // 本钩子**不受 non_mainline_step 闸限制**(它就是为定向投喂非主线步骤而设的)。
        if let Some((name, args)) =
            extract_tool_if_marker(&last_user, messages).filter(|(n, _)| tool_offered(&params, n))
        {
            chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                id: "mock-tool-if-1".into(),
                name,
                arguments: args,
            }));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 5,
                completion_tokens: 3,
                total_tokens: 8,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(tool_calls_finish());
            return Ok(chunks);
        }

        // 测试钩子:[[tool:name {"json"}]] → 返回 ToolCall
        // 仅当该工具在本轮 tools 白名单内才产出(见 tool_offered):反射轮只下发
        // censor_text/revise_passage/read,若无视白名单会凭空再执行一次 write,
        // 产生重复副作用与多余快照——真实模型受 tools 参数约束,不可能这样调用。
        if let Some((name, args)) = gate_tool(
            tool_hooks_on,
            extract_tool_marker(&last_user).filter(|(n, _)| tool_offered(&params, n)),
        ) {
            chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                id: "mock-call-1".into(),
                name,
                arguments: args,
            }));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 5,
                completion_tokens: 3,
                total_tokens: 8,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(tool_calls_finish());
            return Ok(chunks);
        }

        // 测试钩子:[[tool_raw_fail:name {"json"}]] → 首轮与 [[tool_raw:]] 同款截断
        // (半截 arguments + Finish{length});预算充足的自愈重发轮直接返回上游错误。
        // TMR3-2 失败循环自愈记账用例专用:构造「自愈发生过、最终仍失败」的形态。
        if let Some((name, args)) =
            gate_tool(tool_hooks_on, extract_tool_raw_fail_marker(&last_user))
        {
            if params.max_tokens < TOOL_RAW_MIN_BUDGET {
                let half: String = args.chars().take(args.chars().count() / 2).collect();
                chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                    id: "mock-raw-fail-1".into(),
                    name,
                    arguments: half,
                }));
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: 11,
                    completion_tokens: 7,
                    total_tokens: 18,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                chunks.push(LlmStreamChunk::Finish {
                    reason: "length".into(),
                });
                return Ok(chunks);
            }
            return Err(LlmError::upstream(
                "模拟自愈重发失败(测试钩子 [[tool_raw_fail:]])",
            ));
        }

        // 测试钩子:[[tool_raw:name {"json"}]] → 模拟「max_tokens 把 tool_call 参数
        // JSON 切成半截」(问题①截断自愈,2026-08-31 deepseek 实测形态):输出预算不足
        // (max_tokens < TOOL_RAW_MIN_BUDGET)时返回 ToolCall(arguments = args 左半,
        // 非法 JSON)+ Finish{reason:"length"};预算充足(自愈翻倍重发后)返回完整
        // ToolCall(arguments = args 原文)。重发为同消息数组原样重发,故按预算区分两轮。
        if let Some((name, args)) = gate_tool(tool_hooks_on, extract_tool_raw_marker(&last_user)) {
            if params.max_tokens < TOOL_RAW_MIN_BUDGET {
                let half: String = args.chars().take(args.chars().count() / 2).collect();
                chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                    id: "mock-raw-1".into(),
                    name,
                    arguments: half,
                }));
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: 5,
                    completion_tokens: 3,
                    total_tokens: 8,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                chunks.push(LlmStreamChunk::Finish {
                    reason: "length".into(),
                });
                return Ok(chunks);
            }
            chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                id: "mock-raw-1".into(),
                name,
                arguments: args,
            }));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 5,
                completion_tokens: 3,
                total_tokens: 8,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(tool_calls_finish());
            return Ok(chunks);
        }

        // 测试钩子:[[empty]] → 返回空内容(仅 Usage,无 Token)。
        // 用于端到端验证「反思失败有界」:模型输出为空 → 反思必失败 → 引擎应重试有限次后正常结束,
        // 绝不进入无限循环(回归:2026-08-06 日志中 1ms 间隔的 reflect 洪流)。
        if last_user.contains("[[empty]]") {
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 3,
                completion_tokens: 0,
                total_tokens: 3,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            return Ok(chunks);
        }

        // 测试钩子:[[empty_if:子串]] → 仅当任一 system 消息含该子串时返回空内容(仅 Usage);
        // 否则忽略本钩子、继续后续匹配。用于按调用方区分空输出注入点(任务模式 WP6:
        // 规划/步骤正常返回而「任务汇总者」调用返回空,测汇总路径的空输出分级重试)。
        // 与 [[reply:]] 共存时置于其后不影响 reply 在首个 "]]" 的截断语义。
        if let Some(needle) = extract_empty_if_marker(&last_user) {
            if messages
                .iter()
                .any(|m| m.role == "system" && m.content.contains(&needle))
            {
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: 3,
                    completion_tokens: 0,
                    total_tokens: 3,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                return Ok(chunks);
            }
        }

        // 测试钩子:[[empty_any]] → **任一消息**含该标记即返回空内容(仅 Usage)。
        // 与 [[empty_if:]] 的分工:后者从**末条 user** 提取标记,收尾提醒轮(TM-EMPTY-1)
        // 追加新 user 消息后会丢标记;本钩子从全量消息提取,含标记的原目标消息仍在数组内
        // 即持续命中——供「提醒后仍空 → 走原错误路径」的用例锁定(其余形态均无法构造)。
        if messages.iter().any(|m| m.content.contains("[[empty_any]]")) {
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 3,
                completion_tokens: 0,
                total_tokens: 3,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            return Ok(chunks);
        }

        // 测试钩子:[[empty_below:N|内容]] → **单次输出预算**(max_tokens)低于 N 时返回空内容
        // (仅 Usage),否则回复「内容」。与 [[tool_raw:]] / [[trunc_text:]] 同属「按预算区分
        // 轮次」的设计,但模拟的是**空产出重试**而非截断自愈:空产出重试会把预算翻倍
        // (`utils::retry::doubled_heal_budget`),于是同一节点第一次空、第二次成功。
        // 与 [[empty]] 的分工:后者是无条件空,只能测「重试用尽」。
        if let Some((threshold, text)) = extract_empty_below_marker(&last_user) {
            if params.max_tokens < threshold {
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: 3,
                    completion_tokens: 0,
                    total_tokens: 3,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                return Ok(chunks);
            }
            return Ok(text_reply_chunks(text, messages));
        }

        // 测试钩子:[[floors]] → 回显完整 LLM 消息序列(每行 `[角色] 内容`),
        // 供集成测试断言提示词注入结果:简单模式注入文本、楼层(含宏展开)与位置。
        if messages
            .iter()
            .any(|m| m.role == "user" && m.content.contains("[[floors]]"))
        {
            let lines: Vec<String> = messages
                .iter()
                .map(|m| format!("[{}] {}", m.role, m.content))
                .collect();
            let reply = lines.join("\n---FLOOR-SEP---\n");
            let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
            let completion_tokens = reply.chars().count() as i64;
            chunks.push(LlmStreamChunk::Token(reply));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: (prompt_chars as f64 / 4.0).ceil() as i64,
                completion_tokens,
                total_tokens: (prompt_chars as f64 / 4.0).ceil() as i64 + completion_tokens,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish {
                reason: "stop".into(),
            });
            return Ok(chunks);
        }

        // 测试钩子:[[reply_if:子串|内容]] → 仅当任一 system 消息含「子串」时回复「内容」;
        // 同一 user 消息可携带多条本钩子,按出现顺序取首个命中的(全部未命中则继续后续匹配)。
        // 仅匹配 system 是有意设计:钩子文本本身常经 user 消息贯穿多阶段(任务引擎
        // planner/主 agent/审计/汇总共用同一目标文本),若匹配 user 会逐阶段自命中;
        // system 由各调用方提示词常量区分(team 规划器/审计员/汇总者,custom 步骤指令等)。
        // 供集成测试按「调用方身份」区分回复(批次 4.3b 六模式 team/custom 用)。
        if let Some(reply) = extract_reply_if_marker(&last_user, messages) {
            return Ok(text_reply_chunks(reply, messages));
        }

        // 测试钩子:[[reply_stream:内容...]] → 与 [[reply:]] 同截断语义(取到首个 "]]",
        // 无 "]]" 取到行尾),但逐字切分为多 Token chunk 且无 sleep(批次 R4 任务模式
        // 流式输出测试用:[[reply:]] 系单 chunk 直出,无法验证攒批「事件数远小于
        // token 数」;默认分支虽逐字但每字 8ms,长文本测试过慢)。
        if let Some(reply) = extract_reply_stream_marker(&last_user) {
            let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
            let prompt_tokens = (prompt_chars as f64 / 4.0).ceil() as i64;
            let completion_tokens = reply.chars().count() as i64;
            for ch in reply.chars() {
                if *abort.borrow() {
                    return Err(LlmError::generation("生成已中断"));
                }
                chunks.push(LlmStreamChunk::Token(ch.to_string()));
            }
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens,
                completion_tokens,
                total_tokens: prompt_tokens + completion_tokens,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish {
                reason: "stop".into(),
            });
            return Ok(chunks);
        }

        // 测试钩子:[[reply:内容...]] → 直接回复指定内容(整条回复 = 标记后的文本)。
        // 供集成测试验证酒馆助手输出协议(<UpdateVariable> 解析/剥离/变量持久化)。
        if let Some(reply) = extract_reply_marker(&last_user) {
            return Ok(text_reply_chunks(reply, messages));
        }

        // 测试钩子:[[mvu_tool:name|json]] → 返回 ToolCall(两步生成第二轮专用)。
        // 与 [[reply:...]] 配合:reply 解析在首个 "]]" 截断,标记残余随角色回复保留到
        // 第二轮 user 消息;约定 args 为单行 JSON,此处取到行尾/首个 "]]" 即可还原。
        if let Some((name, args)) = gate_tool(tool_hooks_on, extract_mvu_tool_marker(&last_user)) {
            chunks.push(LlmStreamChunk::ToolCall(ToolCallArgs {
                id: "mock-mvu-call-1".into(),
                name,
                arguments: args,
            }));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: 5,
                completion_tokens: 3,
                total_tokens: 8,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(tool_calls_finish());
            return Ok(chunks);
        }

        // 测试钩子:[[mvu_text:内容]] → 返回 Token(两步生成第二轮文本协议回退专用,
        // 模拟模型直接输出 <StatusBar> 等协议文本;与 [[reply:]] 配合方式同 mvu_tool)。
        if let Some(text) = extract_mvu_text_marker(&last_user) {
            let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
            chunks.push(LlmStreamChunk::Token(text.clone()));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: (prompt_chars as f64 / 4.0).ceil() as i64,
                completion_tokens: (text.chars().count() as f64 / 4.0).ceil() as i64,
                total_tokens: (prompt_chars as f64 / 4.0).ceil() as i64
                    + (text.chars().count() as f64 / 4.0).ceil() as i64,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish {
                reason: "stop".into(),
            });
            return Ok(chunks);
        }

        // 测试钩子:[[trunc_text:半截|完整]] → 文本版「max_tokens 截断自愈」模拟:
        // 预算不足返回半截 + Finish{length};预算充足(自愈翻倍重发轮)返回完整 + Finish{stop}。
        // 与 [[tool_raw:]] 同设计(按预算区分两轮),供 generate-raw 端点级自愈测试断言
        // 「重发后拿到完整文本、且 injected 保留」。
        if let Some((partial, full)) = extract_marker_pair(&last_user, "[[trunc_text:") {
            let (text, reason) = if params.max_tokens < TRUNC_TEXT_MIN_BUDGET {
                (partial, "length")
            } else {
                (full, "stop")
            };
            let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
            let out_chars = text.chars().count() as i64;
            chunks.push(LlmStreamChunk::Token(text));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: (prompt_chars as f64 / 4.0).ceil() as i64,
                completion_tokens: out_chars,
                total_tokens: (prompt_chars as f64 / 4.0).ceil() as i64 + out_chars,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish {
                reason: reason.into(),
            });
            return Ok(chunks);
        }

        // 测试钩子:[[trunc_fail:半截]] → 预算不足返回半截 + Finish{length};
        // 预算充足(重发轮)直接返回 Err,模拟「自愈重发失败」→ generate-raw 应回退
        // 半截文本而非整体报错(回退分支端点级测试用)。
        if let Some(partial) = extract_marker_single(&last_user, "[[trunc_fail:") {
            if params.max_tokens < TRUNC_TEXT_MIN_BUDGET {
                let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
                let out_chars = partial.chars().count() as i64;
                chunks.push(LlmStreamChunk::Token(partial));
                chunks.push(LlmStreamChunk::Usage {
                    prompt_tokens: (prompt_chars as f64 / 4.0).ceil() as i64,
                    completion_tokens: out_chars,
                    total_tokens: (prompt_chars as f64 / 4.0).ceil() as i64 + out_chars,
                    prompt_cache_hit_tokens: 0,
                    prompt_cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                });
                chunks.push(LlmStreamChunk::Finish {
                    reason: "length".into(),
                });
                return Ok(chunks);
            }
            return Err(LlmError::upstream(
                "模拟自愈重发失败(测试钩子 [[trunc_fail:]])",
            ));
        }

        // 测试钩子:[[finish:原因|内容]] → 返回 Token(内容)+ Finish{reason:原因}
        //(可观测性问题①:模拟上游 max_tokens 截断,任务模式 finish_reason 透出测试用)。
        // 「原因」如 length/stop/content_filter;「内容」可省(缺省给固定半截文本)。
        // 内容与 [[reply:]] 同截断语义:取到首个 "]]" 为止,内容内含 "]]" 须用
        // \u005d 转义。置于各内容钩子之后、默认回复之前,不与 reply/reply_if 组合使用
        //(同时出现时 reply 系钩子优先,本钩子不生效)。
        if let Some((reason, text)) = extract_finish_marker(&last_user) {
            let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
            chunks.push(LlmStreamChunk::Token(text.clone()));
            chunks.push(LlmStreamChunk::Usage {
                prompt_tokens: (prompt_chars as f64 / 4.0).ceil() as i64,
                completion_tokens: (text.chars().count() as f64 / 4.0).ceil() as i64,
                total_tokens: (prompt_chars as f64 / 4.0).ceil() as i64
                    + (text.chars().count() as f64 / 4.0).ceil() as i64,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
                reasoning_tokens: 0,
            });
            chunks.push(LlmStreamChunk::Finish { reason });
            return Ok(chunks);
        }

        // 测试钩子:[[retry:attempt,max@原因]] → 先在流首注入一条重试提示块,再走默认回复。
        // 真实重试发生在 openai_compatible 连接器内部(带真实 HTTP),mock 不经过该路径,
        // 故由钩子直接产出 LlmStreamChunk::Retry,覆盖「引擎翻译 → SseEvent::Retry →
        // 前端渲染」这段链路(HB-4;退避与 Retry-After 口径由 retry.rs 单测覆盖)。
        if let Some((attempt, max, reason)) = extract_retry_marker(&last_user) {
            chunks.push(LlmStreamChunk::Retry {
                attempt,
                max,
                reason,
            });
        }

        let excerpt: String = last_user.chars().take(60).collect();
        let reply = format!(
            "（模拟回复）我已收到你的消息:「{excerpt}」\n\n当前为演示模式,未连接真实模型。\n可在左下角「连接状态」处配置 OpenAI 兼容后端,或保持 Mock 体验完整 Agent 流程。\n\n*Agent 引擎已先后完成规划、执行、反思,输出质量检查通过。*"
        );
        let prompt_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
        let prompt_tokens = (prompt_chars as f64 / 4.0).ceil() as i64;
        let completion_tokens = (reply.chars().count() as f64 / 4.0).ceil() as i64;

        let char_delay = char_delay_for(messages);
        for ch in reply.chars() {
            if *abort.borrow() {
                return Err(LlmError::generation("生成已中断"));
            }
            chunks.push(LlmStreamChunk::Token(ch.to_string()));
            if !char_delay.is_zero() {
                tokio::time::sleep(char_delay).await;
            }
        }
        chunks.push(LlmStreamChunk::Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
            prompt_cache_hit_tokens: 0,
            prompt_cache_miss_tokens: 0,
            reasoning_tokens: 0,
        });
        chunks.push(LlmStreamChunk::Finish {
            reason: "stop".into(),
        });
        Ok(chunks)
    }
}


mod markers;
use markers::*;
/// 慢流哨兵与逐字延时判据见 `mock_timing`(独立模块,理由见其文件头)。
pub(crate) use super::mock_timing::char_delay_for;

impl Default for MockConnector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::settings_service::TASK_DEFAULT_OUTPUT_TOKENS;

    /// 截断自愈钩子的预算门限必须严格落在「任务首轮输出预算」与「翻倍值」之间:
    /// 首轮 < 门限(截断),翻倍值 ≥ 门限(成功)。改任务缺省输出上限时若忘了同步本值,
    /// 四个 `[[tool_raw:]]`/`[[tool_raw_fail:]]` 用例会静默退化,故用本单测钉死关系。
    /// 断言两侧都是编译期常量,clippy 的 `assertions_on_constants` 在此是误报:
    /// 这正是要守护的常量不变量。
    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn tool_raw_budget_threshold_sits_between_task_first_round_and_double() {
        assert!(
            TASK_DEFAULT_OUTPUT_TOKENS < TOOL_RAW_MIN_BUDGET,
            "首轮 {TASK_DEFAULT_OUTPUT_TOKENS} 必须低于门限 {TOOL_RAW_MIN_BUDGET}"
        );
        assert!(
            TOOL_RAW_MIN_BUDGET <= TASK_DEFAULT_OUTPUT_TOKENS.saturating_mul(2),
            "门限 {TOOL_RAW_MIN_BUDGET} 不得超过首轮翻倍值 {}",
            TASK_DEFAULT_OUTPUT_TOKENS.saturating_mul(2)
        );
    }
}
