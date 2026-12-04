#![cfg_attr(not(test), warn(clippy::unwrap_used))]

pub(crate) use kedai_core::parsing;

#[path = "../../../server-rs/src/slash/mod.rs"]
pub mod slash;
pub use slash::*;
