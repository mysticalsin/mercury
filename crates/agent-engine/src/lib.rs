//! Streaming model providers and the approval-aware tool loop behind every agent.
#![forbid(unsafe_code)]

mod decode;
mod http;
mod wire;

pub mod anthropic;
pub mod compat;
pub mod gemini;
pub mod ollama;
pub mod openai;
pub mod run;
pub mod types;

pub use run::{Limits, answer, approve, ask_user_tool, record, refuse, run};
pub use types::*;
