// 同一份摘要的所有分段共用一次解析出的目的地，在整批成功后由调用方校验版本并写入。
use super::*;
use crate::services::compaction_prefs::{default_consolidate_prompt, CompactionPrefs};

pub(super) struct SummaryTarget {
    pub(super) conn: Connector,
    pub(super) model: String,
    pub(super) window: u32,
}

impl AgentEngine {
    pub(super) async fn compaction_target(
        &self,
        prefs: &CompactionPrefs,
    ) -> Result<SummaryTarget, String> {
        prefs.check_window()?;
        let (conn, model) = self.resolve_compaction_connector(prefs).await?;
        let window = if prefs.context_window == 0 {
            self.settings_snapshot().max_context_tokens
        } else {
            prefs.context_window
        };
        Ok(SummaryTarget {
            conn,
            model,
            window,
        })
    }
}

impl SummaryTarget {
    pub(super) fn padding(&self) -> u32 {
        (self.window / 64).min(256)
    }
    pub(super) fn first_output(&self) -> u32 {
        (self.window / 4).min(COMPACTION_MAX_TOKENS)
    }
    pub(super) fn measure(&self, engine: &AgentEngine, messages: &[LlmMessage]) -> u32 {
        let mut ts = engine
            .token_service
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        ts.count_message_tokens(messages, &self.model)
            .try_into()
            .unwrap_or(u32::MAX)
    }
}

pub(super) struct SummaryJob<'a> {
    pub(super) progress: Option<&'a super::progress::Job<'a>>,
    pub(super) engine: &'a AgentEngine,
    pub(super) prefs: &'a CompactionPrefs,
    pub(super) target: SummaryTarget,
    pub(super) user: &'a str,
    pub(super) character: &'a str,
    pub(super) abort: watch::Receiver<bool>,
    pub(super) usage: &'a mut TokenUsage,
}

impl SummaryJob<'_> {
    pub(super) async fn archive(&mut self, previous: &str) -> Result<String, String> {
        let prompt = match self.prefs.consolidate_prompt.trim() {
            "" => default_consolidate_prompt(),
            s => s,
        };
        let result = self.summarize(prompt, previous).await?;
        let model = self.engine.model();
        if self.engine.count_tokens(&result, &model) >= self.engine.count_tokens(previous, &model) {
            return Err("归档后摘要未变短，已保留原版本。请调整归档提示或手动精简".into());
        }
        Ok(result)
    }

    pub(super) async fn summarize(&mut self, prompt: &str, text: &str) -> Result<String, String> {
        let allowed = self
            .target
            .window
            .saturating_sub(self.target.first_output() + self.target.padding());
        let build = |s: &str| {
            self.engine
                .build_compaction_msgs(prompt, s, self.character, self.user)
        };
        if self.target.measure(self.engine, &build("")) >= allowed {
            return Err("压缩提示和预设已占满副模型窗口，请缩短提示或调整压缩窗口".into());
        }
        let mut pending = vec![text];
        let mut merged = String::new();
        let mut done = 0;
        while let Some(part) = pending.pop() {
            if *self.abort.borrow() {
                return Err("压缩已取消".into());
            }
            let messages = build(part);
            if self.target.measure(self.engine, &messages) > allowed {
                // 优先按消息间的空行切分。单条超长时在合法字符边界拆分，不丢弃正文。
                let (left, right) =
                    split_part(part).ok_or("副模型剩余输入空间不足，无法压缩，请缩短提示")?;
                if done + pending.len() + 2 > 128 {
                    return Err(
                        "压缩需要超过 128 次调用，已停止并保留原摘要，请缩短提示或增大副模型窗口"
                            .into(),
                    );
                }
                pending.push(right);
                pending.push(left);
                continue;
            }
            if let Some(job) = self.progress {
                job.set("summarizing", done, done + pending.len() + 1);
            }
            let (increment, usage) = self
                .engine
                .generate_compaction_summary(&messages, &self.target, self.abort.clone())
                .await?;
            add_usage(self.usage, &usage);
            if increment.is_empty() || *self.abort.borrow() {
                return Err("压缩已取消或分段摘要为空，原摘要已保留".into());
            }
            merged = merge_incremental_summary(&merged, &increment);
            done += 1;
        }
        Ok(merged)
    }
}

fn split_part(text: &str) -> Option<(&str, &str)> {
    let mid = text.len() / 2;
    let boundary = text
        .match_indices("\n\n")
        .map(|(i, _)| i + 2)
        .filter(|&i| i < text.len() && i.abs_diff(mid) <= mid / 2)
        .min_by_key(|&i| i.abs_diff(mid))
        .or_else(|| {
            text.char_indices()
                .skip(1)
                .map(|(i, _)| i)
                .min_by_key(|&i| i.abs_diff(mid))
        })?;
    Some(text.split_at(boundary))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compaction_chunks_preserve_unicode_and_prefer_message_breaks() {
        let s = "甲方：南站\n\n乙方：青竹";
        assert_eq!(split_part(s), Some(("甲方：南站\n\n", "乙方：青竹")));
        let (a, b) = split_part("界👋南").unwrap();
        assert_eq!(format!("{a}{b}"), "界👋南");
        assert!(split_part("👋").is_none());
    }
}
