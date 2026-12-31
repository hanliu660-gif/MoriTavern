// 每个引擎各自维护进行中的手动任务。请求失败、取消或结束时由守卫移除。
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Tasks(Mutex<HashMap<String, Value>>);

pub(crate) struct Job<'a> {
    tasks: &'a Tasks,
    sid: &'a str,
}

impl Tasks {
    pub(crate) fn get(&self, sid: &str) -> Value {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(sid)
            .cloned()
            .unwrap_or_else(|| json!({"phase":"idle","done":0,"total":0}))
    }

    pub(crate) fn begin<'a>(&'a self, sid: &'a str) -> Result<Job<'a>, String> {
        let mut tasks = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if tasks.contains_key(sid) {
            return Err("本会话正在压缩，请稍候".into());
        }
        tasks.insert(sid.into(), json!({"phase":"indexing","done":0,"total":0}));
        Ok(Job { tasks: self, sid })
    }
}

impl Job<'_> {
    pub(crate) fn set(&self, phase: &'static str, done: usize, total: usize) {
        let mut tasks = self.tasks.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(status) = tasks.get_mut(self.sid) {
            *status = json!({"phase":phase, "done":done, "total":total});
        }
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        self.tasks
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(self.sid);
    }
}
