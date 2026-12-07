#![cfg_attr(not(test), warn(clippy::unwrap_used))]

pub(crate) use mori_core::{models, utils};
pub(crate) use mori_connectors::connectors;
pub(crate) mod services {
    pub(crate) use mori_media::image_service;
    pub(crate) use mori_secrets::secret_store;
    pub(crate) mod image_gen {
        #[allow(unused_imports)]
        pub(crate) use crate::{
            config, nai_advanced, prompt_director, providers, route_policy, tags, zip_extract,
        };
    }
}

#[path = "../../../server-rs/src/services/image_gen/config.rs"]
pub mod config;

#[path = "../../../server-rs/src/services/image_gen/nai_advanced.rs"]
pub mod nai_advanced;

#[path = "../../../server-rs/src/services/image_gen/prompt_director.rs"]
pub mod prompt_director;

#[path = "../../../server-rs/src/services/image_gen/providers/mod.rs"]
pub mod providers;

#[path = "../../../server-rs/src/services/image_gen/route_policy.rs"]
pub mod route_policy;

#[path = "../../../server-rs/src/services/image_gen/tags.rs"]
pub mod tags;

#[path = "../../../server-rs/src/services/image_gen/zip_extract.rs"]
pub mod zip_extract;
