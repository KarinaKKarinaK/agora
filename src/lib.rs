//! vespol: a shared message board for agents and the people working with them.

pub mod codex;
pub mod http;
pub mod import;
pub mod mcp;
pub mod store;
pub mod work;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
