//! Send history: pinned entries persist to disk, unpinned entries are memory
//! only.

pub mod store;

pub use store::{HistoryStore, HistoryView};
