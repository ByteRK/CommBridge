//! Persisted configuration (C scheme).

pub mod model;
pub mod store;

pub use model::{AppConfig, ConfigView};
pub use store::ConfigStore;
