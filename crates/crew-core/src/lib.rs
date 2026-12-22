//! Agents, rooms, jobs, schedules, knowledge and files on one transactional store.
#![forbid(unsafe_code)]

pub mod agents;
pub mod attention;
pub mod brain;
pub mod entry;
pub mod error;
pub mod extract;
pub mod history;
#[cfg(test)]
mod hook_tests;
pub mod jobs;
pub mod library;
pub mod model_run;
pub mod module;
pub mod notch;
pub mod plans;
pub mod queueing;
pub mod runner;
pub mod schedule_review;
pub mod schedules;
pub mod settings;
pub mod skills;
pub mod store;
pub mod worker;

pub use entry::Entry;
pub use error::{Error, Result, allow, require, stale, valid};
pub use model_run::Models;
pub use module::{Action, Command, Hook, Module, Next, Phase, Tool, ToolContext, ToolOutput, execute, input};
pub use store::{Config, Ctx, Event, Store, now, uid};
pub use worker::Worker;
