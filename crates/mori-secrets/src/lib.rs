#![cfg_attr(not(test), warn(clippy::unwrap_used))]

#[cfg(target_os = "android")]
#[path = "../../../server-rs/src/services/jni_bridge.rs"]
pub mod jni_bridge;

#[cfg(target_os = "android")]
#[path = "../../../server-rs/src/services/keystore_android.rs"]
pub mod keystore_android;

#[path = "../../../server-rs/src/services/secret_store.rs"]
pub mod secret_store;

#[cfg(target_os = "android")]
pub(crate) mod services {
    pub use crate::keystore_android;
}
