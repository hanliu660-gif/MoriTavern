#![cfg_attr(not(test), warn(clippy::unwrap_used))]

#[allow(unused_imports)]
pub(crate) use kedai_core::{models, parsing, utils};
pub(crate) use kedai_slash as slash;

#[path = "../../../server-rs/src/scripts/mod.rs"]
pub mod scripts;
pub use scripts::*;
