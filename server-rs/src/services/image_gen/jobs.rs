use super::{message_digest, ImageGenService};
use crate::models::types::MessageRecord;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{watch, OwnedSemaphorePermit, Semaphore};

type Jobs = Arc<Mutex<HashMap<String, watch::Sender<bool>>>>;

/// 一个编号只登记一次，随确认、模型、图片队列移交。出错、拒绝、超时或取消 future 时自动释放。
pub(crate) struct ImageJob {
    pub(super) id: String,
    active: Jobs,
    rx: watch::Receiver<bool>,
    target: Option<[u8; 32]>,
}

impl Drop for ImageJob {
    fn drop(&mut self) {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

#[derive(Default)]
pub(super) struct JobRegistry(Jobs);

impl JobRegistry {
    fn start(
        &self,
        requested: Option<&str>,
        target: Option<&MessageRecord>,
    ) -> Result<ImageJob, String> {
        let id = requested
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if id.len() > 128 || id.contains(['/', '\\']) || id.chars().any(char::is_control) {
            return Err("生图任务编号无效，请重新发起。".into());
        }
        let mut jobs = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if jobs.contains_key(&id) {
            return Err("该生图任务尚未结束，请勿重复提交。".into());
        }
        let (tx, rx) = watch::channel(false);
        jobs.insert(id.clone(), tx);
        Ok(ImageJob {
            id,
            active: self.0.clone(),
            rx,
            target: target.map(message_digest),
        })
    }

    pub(super) fn cancel(&self, id: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .is_some_and(|tx| tx.send(true).is_ok())
    }
}

impl ImageGenService {
    pub(crate) fn start_job(
        &self,
        id: Option<&str>,
        msg: Option<&MessageRecord>,
    ) -> Result<ImageJob, String> {
        self.jobs.start(id, msg)
    }
}

impl ImageJob {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    pub(crate) fn receiver(&self) -> watch::Receiver<bool> {
        self.rx.clone()
    }
    pub(crate) fn check(&self) -> Result<(), String> {
        if *self.rx.borrow() {
            Err("生图任务已取消".into())
        } else {
            Ok(())
        }
    }
    pub(super) fn check_message(&self, msg: &MessageRecord) -> Result<(), String> {
        self.check()?;
        if self.target.is_some_and(|old| old != message_digest(msg)) {
            return Err("原消息或分支已变化，已停止本次生图。".into());
        }
        Ok(())
    }
    pub(super) async fn acquire(
        &self,
        sem: Arc<Semaphore>,
    ) -> Result<OwnedSemaphorePermit, String> {
        let mut cancel = self.receiver();
        self.check()?;
        let permit = tokio::select! {
            biased;
            _ = cancel.changed() => return Err("生图任务已取消".into()),
            permit = sem.acquire_owned() => permit.map_err(|_| "生图并发队列已关闭".to_string())?,
        };
        self.check()?;
        Ok(permit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_id_survives_duplicate_submission_and_expires_on_drop() -> Result<(), String> {
        let jobs = JobRegistry::default();
        let original = jobs.start(Some("reserved"), None)?;
        assert!(jobs.start(Some("reserved"), None).is_err());
        assert!(jobs.cancel("reserved"));
        assert!(original.check().is_err());
        assert!(jobs.start(Some("reserved"), None).is_err());
        drop(original);
        assert!(!jobs.cancel("reserved"));
        jobs.start(Some("reserved"), None)?.check()
    }

    #[tokio::test]
    async fn cancelling_a_queue_wait_does_not_need_a_free_permit() -> Result<(), String> {
        let jobs = JobRegistry::default();
        let job = jobs.start(Some("inpaint"), None)?;
        let sem = Arc::new(Semaphore::new(0));
        let queued = job.acquire(sem.clone());
        tokio::pin!(queued);
        tokio::select! {
            biased;
            _ = &mut queued => return Err("任务应在队列中等待".into()),
            _ = tokio::task::yield_now() => {}
        }
        assert!(jobs.cancel("inpaint"));
        let result = tokio::time::timeout(std::time::Duration::from_secs(1), queued)
            .await
            .map_err(|_| "取消排队未及时唤醒")?;
        assert!(result.is_err());
        sem.add_permits(1);
        assert!(job.acquire(sem.clone()).await.is_err());
        assert_eq!(sem.available_permits(), 1);
        Ok(())
    }

    #[test]
    fn rewrite_checks_the_original_text_and_branch_after_the_model_returns() -> Result<(), String> {
        let jobs = JobRegistry::default();
        let mut msg = MessageRecord {
            id: 42,
            session_id: "session".into(),
            role: "assistant".into(),
            content: "海边".into(),
            extra: serde_json::json!({"swipe_id":2}),
            created_at: "today".into(),
        };
        let job = jobs.start(Some("rewrite"), Some(&msg))?;
        msg.extra["unrelated"] = true.into();
        job.check_message(&msg)?;
        msg.extra["swipe_id"] = 3.into();
        assert!(job.check_message(&msg).is_err());
        msg.extra["swipe_id"] = 2.into();
        msg.content = "山林".into();
        assert!(job.check_message(&msg).is_err());
        Ok(())
    }
}
