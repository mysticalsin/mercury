//! Streaming model providers and the approval-aware tool loop behind every agent.
#![forbid(unsafe_code)]

mod decode;
mod health;
mod http;
mod prompted;
mod wire;

pub mod anthropic;
pub mod cli;
pub mod compat;
pub mod gemini;
pub mod meter;
pub mod ollama;
pub mod openai;
pub mod registry;
pub mod run;
pub mod types;

pub use health::Health;
pub use registry::{Kind, ProviderInput, ProviderView, Registry};
pub use run::{Limits, answer, approve, ask_user_tool, record, refuse, run};
pub use types::*;
