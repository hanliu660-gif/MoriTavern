use crate::tools::permissions::{PendingAuthorizationDecision, ToolPermissionManager};
use tokio::sync::oneshot;

pub(crate) struct PendingAuthorization {
    session_id: String,
    tool: String,
    sender: oneshot::Sender<PendingAuthorizationDecision>,
}

impl ToolPermissionManager {
    pub fn begin_wait(
        &self,
        run_id: &str,
        call_id: &str,
        session_id: &str,
        tool: &str,
    ) -> oneshot::Receiver<PendingAuthorizationDecision> {
        let (sender, receiver) = oneshot::channel();
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.retain(|_, entry| !entry.sender.is_closed());
        pending
            .entry((run_id.into(), call_id.into()))
            .or_insert_with(|| PendingAuthorization {
                session_id: session_id.into(),
                tool: tool.into(),
                sender,
            });
        receiver
    }

    pub fn cancel_session(&self, session_id: &str) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, entry| entry.session_id != session_id);
    }

    pub fn resolve_wait(
        &self,
        run_id: &str,
        call_id: &str,
        session_id: &str,
        tool: &str,
        decision: PendingAuthorizationDecision,
    ) -> Result<(), String> {
        let key = (run_id.to_string(), call_id.to_string());
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let Some(item) = pending.get(&key) else {
            return Err("待授权调用不存在或已结束".into());
        };
        if item.session_id != session_id || item.tool != tool {
            return Err("待授权调用与会话或工具不匹配".into());
        }
        // 上方 get 已确认键存在且持锁期间无并发移除,remove 必然为 Some
        let item = pending.remove(&key).expect("键已确认存在,移除必然成功");
        // 有意丢弃 SendError:接收端已 drop 即原因本身(用户离开/会话结束),
        // 文案已等价表达,且此处决策值无需回传给调用方
        item.sender
            .send(decision)
            .map_err(|_| "待授权调用已断开".to_string())
    }

    /// 取消一次等待（超时/断线/任务 stop 后的清理；幂等）。
    pub fn cancel_wait(&self, run_id: &str, call_id: &str) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(run_id.to_string(), call_id.to_string()));
    }
}
