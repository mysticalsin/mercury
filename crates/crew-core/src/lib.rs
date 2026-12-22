//! Agents, rooms, jobs, schedules, knowledge and files on one transactional store.
#![forbid(unsafe_code)]

pub mod entry;
pub mod error;
pub mod module;
pub mod store;

pub use entry::Entry;
pub use error::{Error, Result, allow, require, stale, valid};
pub use module::{Action, Command, Module, Next, Phase, Tool, ToolContext, ToolOutput, execute, input};
pub use store::{Config, Ctx, Event, Store, now, uid};
