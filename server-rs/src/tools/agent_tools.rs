use crate::services::character_service::CharacterService;
use crate::services::session_service::SessionService;
use crate::services::settings_service::RuntimeSettings;
use crate::services::world_book_service::WorldBookService;
use std::sync::{Arc, Mutex};
pub struct ToolDeps {
    pub sessions: Arc<SessionService>,
    pub characters: Arc<CharacterService>,
    pub world_books: Arc<WorldBookService>,
    pub settings: Arc<Mutex<RuntimeSettings>>,
    pub image_gen: Arc<crate::services::image_gen::ImageGenService>,
    pub memory: Arc<crate::services::memory_service::MemoryService>,
    #[cfg(test)]
    pub db: Arc<crate::models::db::Db>,
}

impl ToolDeps {
    /// 运行期设置快照:lock 后立即 clone 返回,锁中毒时 into_inner 恢复取值。
    /// 快照语义:不留锁跨 await —— 工具处理器多为 async,散点 .lock() 易把
    /// 锁守卫带进 await 点;统一经本方法取独立副本(与 AppState/AgentEngine 同名同语义)。
    pub fn settings_snapshot(&self) -> RuntimeSettings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    #[cfg(test)]
    pub(crate) fn dummy_for_test() -> (crate::utils::test_support::TempDataDir, Self) {
        let dir = crate::utils::test_support::TempDataDir::new("tool-test");
        let db = Arc::new(crate::models::db::Db::open(&dir.join("t.db"), &dir).unwrap());
        let sessions = Arc::new(SessionService::new(db.clone()));
        let images = Arc::new(crate::services::image_service::ImageService::new(
            dir.path().to_path_buf(),
        ));
        let image_gen = Arc::new(crate::services::image_gen::ImageGenService::new(
            dir.path().to_path_buf(),
            images.clone(),
            sessions.clone(),
        ));
        let deps = ToolDeps {
            sessions,
            characters: Arc::new(CharacterService::new(db.clone(), dir.path().to_path_buf())),
            world_books: Arc::new(WorldBookService::new(db.clone())),
            db: db.clone(),
            settings: Arc::new(Mutex::new(RuntimeSettings::from_config(
                &crate::config::AppConfig::from_env(),
            ))),
            image_gen,
            memory: Arc::new(crate::services::memory_service::MemoryService::new(db)),
        };
        (dir, deps)
    }
}
