//! Core of tinybinder: scanning, rendering and searching local Markdown.
//!
//! Everything here is synchronous and has no UI dependency. [`Hub`] is the entry point.

pub mod config;
mod edit;
mod error;
mod export;
mod history;
mod hub;
mod json;
mod library;
mod model;
mod office;
mod pdf;
mod render;
mod search;
mod table;
pub mod watch;
mod yaml;

pub use edit::Source;
pub use error::CoreError;
pub use history::{History, Version};
pub use hub::Hub;
pub use json::{JsonDoc, JsonNode};
pub use library::Library;
pub use model::*;
pub use pdf::{PagePick, PageSize};
pub use render::{LinkResolver, Rendered, Renderer, Target};
pub use search::SearchIndex;
pub use table::{ColumnStats, Mark, Row, TablePage, TableQuery};
