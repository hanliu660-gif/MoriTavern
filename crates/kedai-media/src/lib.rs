#![cfg_attr(not(test), warn(clippy::unwrap_used))]

pub(crate) use kedai_core::{models, parsing};
pub(crate) mod utils {
    #[allow(unused_imports)]
    pub use kedai_core::utils::*;
    #[cfg(test)]
    pub use kedai_test_support as test_support;
}
pub(crate) mod services {
    pub use kedai_secrets::secret_store;
}

#[path = "../../../server-rs/src/services/image_service.rs"]
pub mod image_service;

#[path = "../../../server-rs/src/services/tts_service.rs"]
pub mod tts_service;

#[path = "../../../server-rs/src/services/branch_meta_service.rs"]
pub mod branch_meta_service;

#[path = "../../../server-rs/src/services/regex_service.rs"]
pub mod regex_service;
