//! Agents, rooms, jobs, schedules, knowledge and files on one transactional store.
#![forbid(unsafe_code)]

pub mod account_removal;
mod agent_run;
mod agent_tools;
pub mod agents;
pub mod attention;
pub mod brain;
pub mod catalog;
pub mod documents;
pub mod entry;
pub mod error;
pub mod exports;
pub mod extract;
pub mod fields;
pub mod first_run;
pub mod headlines;
pub mod history;
#[cfg(test)]
mod hook_tests;
pub mod jobs;
pub mod library;
pub mod links;
pub mod local_sessions;
pub mod local_tools;
pub mod mail;
pub mod model_run;
pub mod model_status;
pub mod module;
pub mod notch;
pub mod office;
pub mod org;
pub mod outside;
pub mod plans;
pub mod previews;
pub mod queueing;
pub mod read_markers;
pub mod runner;
pub mod schedule_log;
pub mod schedule_review;
pub mod schedules;
pub mod settings;
pub mod skills;
pub mod storage;
pub mod store;
pub mod tool_protocol;
pub mod transcription;
pub mod web;
pub mod worker;
pub mod workspaces;
mod xml;

pub use entry::Entry;
pub use error::{Error, Result, allow, require, stale, valid};
pub use model_run::Models;
pub use module::{Action, Command, Hook, Module, Next, Phase, Tool, ToolContext, ToolOutput, execute, input};
pub use store::{Config, Ctx, Event, Store, now, uid};
pub use worker::Worker;
