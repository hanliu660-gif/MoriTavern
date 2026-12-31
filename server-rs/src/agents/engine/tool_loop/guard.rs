use crate::utils::loop_guard::DEFAULT_WINDOW;

use super::super::executor::budget_reached;

/// 工具循环的终止类别(C-2C 单一出处)。
///
/// `TokenBudget` / `RoundLimit` 是正常收尾:到达闸门时本轮工具已执行完,
/// 带着已有产出结束,任务终态不因此降级。后 4 类是空转守卫截断:同样保留产出,
/// 但任务侧必须把步骤降 `partial`(SKY-6 第 2 项)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoopStopKind {
    TokenBudget,
    RoundLimit,
    Semantic,
    RepeatedCall,
}

impl LoopStopKind {
    /// 是否属于「空转守卫」截断(决定任务终态是否降 partial)。
    pub(crate) fn is_guard(self) -> bool {
        matches!(self, Self::Semantic | Self::RepeatedCall)
    }

    /// 是否属于预算类闸门(决定 `ExecutorResult.budget_stopped` 与 extra 留痕)。
    pub(crate) fn is_budget(self) -> bool {
        matches!(self, Self::TokenBudget)
    }
}

/// 一次工具循环停止的完整记录。
pub(crate) struct LoopStop {
    pub(crate) kind: LoopStopKind,
    /// 短原因:任务侧写进 `AgentLoopOutput.guard_stopped` / error 的文案。
    pub(crate) message: String,
    /// 面向用户的 SSE 事件标题(与抽出前逐字一致)。
    pub(crate) event_title: &'static str,
    /// 面向用户的 SSE 事件明细(与抽出前逐字一致)。
    pub(crate) event_detail: String,
}

impl LoopStop {
    /// 事件载荷(标题 + 明细),循环体据此发 `step_evt`。
    pub(super) fn event(&self) -> (&'static str, &str) {
        (self.event_title, &self.event_detail)
    }
}

/// 守卫配置(循环开始前从设置解析一次,循环内不再读锁)。
pub(super) struct GuardConfig {
    pub(super) max_rounds: Option<usize>,
    /// token 预算;0 = 关闭。
    pub(super) token_budget: u32,
    /// token 预算越线是停止(true)还是只提醒(warn 档)。
    pub(super) stop_on_budget: bool,
    /// 语义熔断窗口(仅用于事件文案里的「最近 N 次」)。
    pub(super) semantic_window: usize,
}

/// 守卫的跨轮状态。
pub(super) struct GuardState {
    config: GuardConfig,
    /// token 预算提醒是否已发过(只提示一次)。
    budget_noticed: bool,
}

/// 轮末判定所需的当轮事实。
pub(super) struct RoundFacts {
    /// 本轮序号(从 1 开始,= 已执行完工具轮数)。
    pub(super) round: usize,
    /// 本 run 累计 prompt + completion。生产路径由 evaluate_token 单独接收;
    /// 本字段只服务决策表单测入口(避免把「取用量」和「判其余闸门」耦合回一次调用)。
    #[allow(dead_code)]
    pub(super) used_tokens: i64,
    /// 语义熔断命中:(工具名, 窗口内次数, 输出去重数)。
    pub(super) semantic_break: Option<(String, usize, usize)>,
    /// 重复调用熔断命中:(工具名, 窗口内同指纹次数)。
    pub(super) repeated: Option<(String, usize)>,
}

/// 非停止类提醒(发出后循环继续)。
pub(super) enum GuardNotice {
    TokenBudgetWarn {
        used_tokens: i64,
        budget: u32,
        round: usize,
    },
}

impl GuardNotice {
    /// SSE 事件标题 + 明细(与抽出前逐字一致)。
    pub(super) fn event(&self) -> (&'static str, String) {
        match self {
            Self::TokenBudgetWarn {
                used_tokens,
                budget,
                round,
            } => (
                "Token 预算超限",
                format!(
                    "已用 {used_tokens} token / 预算 {budget}(第 {round} 轮):仅提示(warn 档),循环继续"
                ),
            ),
        }
    }
}

/// 轮末判定结果:先按顺序发 `notices`,最后若 `stop` 非空则收尾。
pub(super) struct GuardEvaluation {
    pub(super) notices: Vec<GuardNotice>,
    pub(super) stop: Option<LoopStop>,
}

impl GuardState {
    pub(super) fn new(config: GuardConfig) -> Self {
        Self {
            config,
            budget_noticed: false,
        }
    }

    /// 第一阶段:token 预算(HB-1)。
    ///
    /// 与其余闸门分开是为了**保持抽取前的采样时点**:旧实现先发出 token warn 事件
    /// 少算这段耗时,预算边界上可能多跑一轮。循环体先发本阶段提醒,再调 `evaluate_rest`。
    ///
    /// `session_id` 只用于诊断日志(保持抽取前的字段与文案),不参与判定。
    pub(super) fn evaluate_token(
        &mut self,
        session_id: &str,
        used_tokens: i64,
        round: usize,
    ) -> GuardEvaluation {
        let mut notices = Vec::new();
        if self.config.token_budget > 0 && budget_reached(used_tokens, self.config.token_budget) {
            if !self.budget_noticed {
                self.budget_noticed = true;
                tracing::info!(
                    session_id = session_id.to_string(),
                    used_tokens,
                    budget = self.config.token_budget,
                    rounds = round + 1,
                    action = if self.config.stop_on_budget {
                        "stop"
                    } else {
                        "warn"
                    },
                    "单次生成 token 预算超限"
                );
                if !self.config.stop_on_budget {
                    notices.push(GuardNotice::TokenBudgetWarn {
                        used_tokens,
                        budget: self.config.token_budget,
                        round: round + 1,
                    });
                }
            }
            if self.config.stop_on_budget {
                let budget = self.config.token_budget;
                let display_round = round + 1;
                return GuardEvaluation {
                    notices,
                    stop: Some(LoopStop {
                        kind: LoopStopKind::TokenBudget,
                        message: format!(
                            "Token 预算超限:已用 {used_tokens} token / 预算 {budget}(第 {display_round} 轮)"
                        ),
                        event_title: "Token 预算超限,停止工具循环",
                        event_detail: format!(
                            "已用 {used_tokens} token / 预算 {budget}(第 {display_round} 轮):已停止工具循环,本轮产出与用量照常保留"
                        ),
                    }),
                };
            }
        }
        GuardEvaluation {
            notices,
            stop: None,
        }
    }

    ///
    /// 顺序与抽出前逐字一致;`session_id` 只用于诊断日志,不参与判定。
    pub(super) fn evaluate_rest(&mut self, session_id: &str, facts: RoundFacts) -> GuardEvaluation {
        let notices = Vec::new();

        // 3) 轮次上限(显式配置时才判;None = 不限)。
        if self
            .config
            .max_rounds
            .is_some_and(|limit| facts.round >= limit)
        {
            return GuardEvaluation {
                notices,
                stop: Some(LoopStop {
                    kind: LoopStopKind::RoundLimit,
                    message: format!("达到工具调用轮次上限:已执行 {} 轮", facts.round),
                    event_title: "达到工具调用轮次上限",
                    event_detail: format!(
                        "已执行 {} 轮工具调用,停止继续调用工具,输出当前结果",
                        facts.round
                    ),
                }),
            };
        }

        // 6) 语义熔断(HB-2):参数可以变,输出实质无变化。
        if let Some((tool, calls, distinct)) = facts.semantic_break {
            let detail = format!(
                "检测到重复空转:工具 \"{tool}\" 在最近 {} 次调用中出现 {calls} 次,输出实质无变化(去重后 {distinct} 种),已在第 {} 轮中止。请调整策略后重试。",
                self.config.semantic_window, facts.round
            );
            tracing::warn!(
                session_id = session_id.to_string(),
                tool = tool.as_str(),
                calls,
                distinct,
                "工具循环重复空转熔断(HB-2)"
            );
            return GuardEvaluation {
                notices,
                stop: Some(LoopStop {
                    kind: LoopStopKind::Semantic,
                    message: format!(
                        "重复空转熔断:工具 \"{tool}\" 在最近 {} 次调用中出现 {calls} 次,输出实质无变化",
                        self.config.semantic_window
                    ),
                    event_title: "重复空转熔断",
                    event_detail: detail,
                }),
            };
        }

        // 7) 重复调用熔断(P0-2):同参数在窗口内反复出现。
        if let Some((tool, times)) = facts.repeated {
            let detail = format!(
                "检测到重复调用:工具 \"{tool}\" 以相同调用指纹在最近 {DEFAULT_WINDOW} 次调用内出现 {times} 次,已在第 {} 轮中止以避免空转。请调整策略后重试。",
                facts.round
            );
            tracing::warn!(
                session_id = session_id.to_string(),
                tool = tool.as_str(),
                repeat_count = times,
                round = facts.round,
                "工具循环重复调用熔断"
            );
            return GuardEvaluation {
                notices,
                stop: Some(LoopStop {
                    kind: LoopStopKind::RepeatedCall,
                    message: format!("重复调用熔断:工具 \"{tool}\" 以相同调用指纹出现 {times} 次"),
                    event_title: "重复调用熔断",
                    event_detail: detail,
                }),
            };
        }

        GuardEvaluation {
            notices,
            stop: None,
        }
    }

    /// 决策表单测的便捷入口:先 token 再其余(不模拟提醒事件的发送耗时)。
    #[cfg(test)]
    fn evaluate(&mut self, session_id: &str, facts: RoundFacts) -> GuardEvaluation {
        let used_tokens = facts.used_tokens;
        let round = facts.round;
        let mut first = self.evaluate_token(session_id, used_tokens, round);
        if first.stop.is_some() {
            return first;
        }
        let mut rest = self.evaluate_rest(session_id, facts);
        first.notices.append(&mut rest.notices);
        first.stop = rest.stop;
        first
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_config() -> GuardConfig {
        GuardConfig {
            max_rounds: Some(32),
            token_budget: 0,
            stop_on_budget: false,
            semantic_window: 8,
        }
    }

    fn facts(round: usize) -> RoundFacts {
        facts_at(round, 0)
    }

    fn facts_at(round: usize, used_tokens: i64) -> RoundFacts {
        RoundFacts {
            round,
            used_tokens,
            semantic_break: None,
            repeated: None,
        }
    }

    /// 决策表第 1 行:token 预算 stop 优先于轮次上限,且 `is_budget()` 为真。
    #[test]
    fn token_budget_stop_wins_over_round() {
        let mut state = GuardState::new(GuardConfig {
            token_budget: 100,
            stop_on_budget: true,
            max_rounds: Some(1),
            ..base_config()
        });
        let out = state.evaluate("s", facts_at(1, 100));
        let stop = out.stop.expect("token 预算达到且 stop 档必须收尾");
        assert_eq!(stop.kind, LoopStopKind::TokenBudget);
        assert!(stop.kind.is_budget(), "token 预算属于预算类闸门");
        assert!(!stop.kind.is_guard(), "预算类不得被当成守卫截断");
        assert!(stop.message.contains("Token 预算超限"), "{}", stop.message);
        assert_eq!(stop.event_title, "Token 预算超限,停止工具循环");
        assert!(out.notices.is_empty(), "stop 档不再单独发 warn 提醒");
    }

    /// 决策表第 2 行:warn 档只提醒一次;同轮继续走到轮次上限时轮次上限收尾。
    #[test]
    fn token_budget_warn_notices_once_then_round_limit_stops() {
        let mut state = GuardState::new(GuardConfig {
            token_budget: 100,
            max_rounds: Some(1),
            ..base_config()
        });
        let first = state.evaluate("s", facts_at(1, 120));
        assert_eq!(first.notices.len(), 1, "首次越线应发一次 warn 提醒");
        let stop = first.stop.expect("已达轮次上限,应继续判定到轮次收尾");
        assert_eq!(stop.kind, LoopStopKind::RoundLimit);

        let second = state.evaluate("s", facts_at(1, 130));
        assert!(second.notices.is_empty(), "warn 提醒只发一次");
        assert_eq!(second.stop.map(|s| s.kind), Some(LoopStopKind::RoundLimit));
    }

    /// 决策表第 4 行:轮次上限是正常收尾,不属于预算/守卫。
    #[test]
    fn round_limit_stops_only_at_configured_round() {
        let mut state = GuardState::new(GuardConfig {
            max_rounds: Some(2),
            ..base_config()
        });
        assert!(
            state.evaluate("s", facts(1)).stop.is_none(),
            "未到上限不得收尾"
        );
        let stop = state.evaluate("s", facts(2)).stop.expect("达到上限应收尾");
        assert_eq!(stop.kind, LoopStopKind::RoundLimit);
        assert!(!stop.kind.is_budget() && !stop.kind.is_guard());
    }

    /// 决策表第 5 行:只读守卫先提醒、等到下一段再熔断;写类工具清空计数与提醒位。
    /// 决策表第 7/8 行:语义熔断先于重复调用熔断(两者同轮命中时语义胜出)。
    #[test]
    fn semantic_stops_before_repeated_call() {
        let mut state = GuardState::new(base_config());
        let mut first = facts(4);
        first.semantic_break = Some(("bash".into(), 8, 1));
        first.repeated = Some(("fs_read".into(), 3));
        let out = state.evaluate("s", first);
        let stop = out.stop.expect("语义熔断应胜出");
        assert_eq!(stop.kind, LoopStopKind::Semantic);
        assert!(stop.message.contains("bash"), "{}", stop.message);
        assert!(stop.message.contains("出现 8 次"), "{}", stop.message);
        assert!(stop.event_detail.contains("去重后 1 种"));

        let mut second = facts(5);
        second.repeated = Some(("fs_read".into(), 3));
        let out = state.evaluate("s", second);
        let stop = out.stop.expect("无语义命中时应落到重复调用熔断");
        assert_eq!(stop.kind, LoopStopKind::RepeatedCall);
        assert!(stop.message.contains("fs_read"), "{}", stop.message);
        assert!(stop.event_detail.contains(&DEFAULT_WINDOW.to_string()));
    }

    /// 判定「守卫类」只覆盖 4 个空转守卫;预算/轮次不得被任务侧降级成 partial。
    #[test]
    fn only_idle_guards_are_guard_kinds() {
        for kind in [LoopStopKind::Semantic, LoopStopKind::RepeatedCall] {
            assert!(kind.is_guard(), "{kind:?} 应属于守卫类");
            assert!(!kind.is_budget(), "{kind:?} 不属于预算类");
        }
        for kind in [LoopStopKind::TokenBudget, LoopStopKind::RoundLimit] {
            assert!(!kind.is_guard(), "{kind:?} 不得被当成守卫截断");
        }
        assert!(LoopStopKind::TokenBudget.is_budget());
    }

    /// 未达到任何闸门时既不提醒也不收尾(负样例,防判定过于激进)。
    #[test]
    fn healthy_round_produces_no_notice_or_stop() {
        let mut state = GuardState::new(GuardConfig {
            token_budget: 1000,
            max_rounds: Some(32),
            ..base_config()
        });
        let out = state.evaluate("s", facts_at(1, 200));
        assert!(out.notices.is_empty());
        assert!(out.stop.is_none());
    }
}
