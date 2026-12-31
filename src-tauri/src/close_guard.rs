use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

// 给前端一次显示正常确认框、询问工作台草稿的机会。连击不延长这个等待期。
const RETRY_AFTER: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CloseAction {
    AskWeb(u64),
    AskNative(u64),
    Ignore,
}

#[derive(Clone, Copy, Default)]
enum Stage {
    #[default]
    Idle,
    Web(Instant),
    Native,
    CancelledNative,
}

#[derive(Default)]
struct Pending {
    id: u64,
    stage: Stage,
}

/// 每轮关闭只有一个决定。锁只保护小段状态变更，不能跨越事件下发或原生对话框。
#[derive(Default)]
pub(super) struct ExitGuard(Mutex<Pending>);

impl ExitGuard {
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn request(&self, now: Instant) -> CloseAction {
        let mut pending = self.pending();
        match pending.stage {
            Stage::Idle => {
                pending.id = pending.id.wrapping_add(1);
                pending.stage = Stage::Web(now);
                CloseAction::AskWeb(pending.id)
            }
            Stage::Web(since) if now.saturating_duration_since(since) >= RETRY_AFTER => {
                pending.stage = Stage::Native;
                CloseAction::AskNative(pending.id)
            }
            _ => CloseAction::Ignore,
        }
    }

    pub(super) fn delivery_failed(&self, id: u64) -> CloseAction {
        let mut pending = self.pending();
        if pending.id == id && matches!(pending.stage, Stage::Web(_)) {
            pending.stage = Stage::Native;
            CloseAction::AskNative(id)
        } else {
            CloseAction::Ignore
        }
    }

    pub(super) fn cancel(&self) {
        let mut pending = self.pending();
        pending.stage = match pending.stage {
            // 系统框仍然显示时不再叠加新框，同时禁止其迟到的反馈退出。
            Stage::Native | Stage::CancelledNative => Stage::CancelledNative,
            _ => Stage::Idle,
        };
    }

    pub(super) fn answer(&self, id: u64, confirmed: bool) -> bool {
        let mut pending = self.pending();
        if pending.id != id || !matches!(pending.stage, Stage::Native | Stage::CancelledNative) {
            return false;
        }
        let exit = confirmed && matches!(pending.stage, Stage::Native);
        pending.stage = Stage::Idle;
        exit
    }
}
