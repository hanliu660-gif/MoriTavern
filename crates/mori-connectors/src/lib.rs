#![cfg_attr(not(test), warn(clippy::unwrap_used))]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

pub(crate) use mori_core::{models, utils};

static INTEGRATION_TEST_MODE: AtomicBool = AtomicBool::new(false);

/// 由宿主（mori-server）在集成测试夹具中同步开启零延迟 mock 模式。
#[doc(hidden)]
pub fn enable_test_mode() {
    INTEGRATION_TEST_MODE.store(true, Ordering::Relaxed);
}

pub(crate) fn is_test_mode() -> bool {
    cfg!(test) || INTEGRATION_TEST_MODE.load(Ordering::Relaxed)
}

static BASE_URL_FALLBACK_CACHE: OnceLock<RwLock<HashMap<String, Vec<String>>>> = OnceLock::new();

fn fallback_cache() -> &'static RwLock<HashMap<String, Vec<String>>> {
    BASE_URL_FALLBACK_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn normalize_base_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Some(trimmed.to_string())
    } else if !trimmed.contains("://") && trimmed.contains('.') {
        Some(format!("https://{trimmed}"))
    } else {
        None
    }
}

/// 由宿主（connection_fallback_service）更新主 Base URL -> 备用镜像地址快查表。
pub fn set_fallback_index(by_primary: HashMap<String, Vec<String>>) {
    if let Ok(mut guard) = fallback_cache().write() {
        *guard = by_primary;
    }
}

/// 查询某主 Base URL 对应的备用镜像地址列表（不含自身，已规范化）。
pub fn fallbacks_for_base_url(primary_base_url: &str) -> Vec<String> {
    let Some(norm) = normalize_base_url(primary_base_url) else {
        return Vec::new();
    };
    fallback_cache()
        .read()
        .ok()
        .and_then(|g| g.get(&norm).cloned())
        .unwrap_or_default()
}

pub(crate) mod services {
    pub(crate) mod connection_fallback_service {
        pub(crate) use crate::fallbacks_for_base_url;
    }
    #[cfg(test)]
    pub(crate) mod settings_service {
        pub(crate) use mori_core::models::types::TASK_DEFAULT_OUTPUT_TOKENS;
    }
}

#[path = "../../../server-rs/src/connectors/mod.rs"]
pub mod connectors;
