//! Agents, rooms, jobs, schedules, knowledge and files on one transactional store.
#![forbid(unsafe_code)]

pub mod account_removal;
pub mod agents;
pub mod catalog;
pub mod entry;
pub mod error;
pub mod exports;
pub mod fields;
pub mod first_run;
pub mod headlines;
pub mod links;
pub mod local_sessions;
pub mod model_status;
pub mod module;
pub mod org;
pub mod outside;
pub mod read_markers;
pub mod settings;
pub mod skills;
pub mod storage;
pub mod store;
pub mod web;
pub mod workspaces;

pub use entry::Entry;
pub use error::{Error, Result, allow, require, stale, valid};
pub use module::{Action, Command, Module, Next, Phase, Tool, ToolContext, ToolOutput, execute, input};
pub use store::{Config, Ctx, Event, Store, now, uid};
