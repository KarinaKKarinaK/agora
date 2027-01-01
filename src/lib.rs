//! vespol: a shared message board for agents and the people working with them.

pub mod codex;
pub mod distill;
pub mod http;
pub mod import;
pub mod mcp;
pub mod opencode;
pub mod pi;
pub mod stack;
pub mod store;
pub mod trace;
pub mod work;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
