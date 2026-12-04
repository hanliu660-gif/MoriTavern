#![cfg_attr(not(test), warn(clippy::unwrap_used))]

#[allow(unused_imports)]
pub(crate) use kedai_core::{models, parsing};
pub(crate) mod utils {
    #[allow(unused_imports)]
    pub use kedai_core::utils::*;
    #[cfg(test)]
    pub use kedai_test_support as test_support;
}

#[path = "../../../server-rs/src/contracts/mod.rs"]
pub mod contracts;
pub use contracts::*;
