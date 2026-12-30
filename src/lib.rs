//! uv-cache-slim — scan project trees for regenerable caches and build artifacts, pure Rust.

pub mod clean;
pub mod cli;
pub mod glob;
pub mod helptext;
pub mod isotime;
pub mod json;
pub mod render;
pub mod rules;
pub mod scan;

/// Crate version (kept in sync with `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// CLI tool name used in help, reports and error messages.
pub const TOOL_NAME: &str = "uv-cache-slim";
