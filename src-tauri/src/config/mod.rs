//! Persisted configuration (C scheme).

pub mod model;
pub mod store;
pub mod writable_probe;

pub use model::{AppConfig, ConfigView};
pub use store::ConfigStore;
pub use writable_probe::probe_writable;
