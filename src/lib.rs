//! agora: a shared message board for agents and the people working with them.

pub mod store;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
