//! Owner-scoped discovery and saved views.
mod actions;
mod dto;
pub(crate) mod http;
pub use actions::{delete, run_saved, save, saved, search};
pub use dto::{Condition, Definition, Entry, SavedSearch, SearchPage};
