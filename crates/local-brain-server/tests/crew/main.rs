//! The workspace server over real loopback connections.

mod case;
#[path = "../outside/mod.rs"]
mod outside;

mod account_removal;
mod actions;
mod apps;
mod backups;
mod brain_client;
mod coding_chats;
mod company;
mod computer;
mod diagnostics;
mod drafting;
mod events;
mod exports;
mod factory;
mod files;
mod folders;
#[path = "../door/free_port.rs"]
mod free_port;
mod full_backup;
mod headroom;
mod hostile;
mod hover;
mod http;
mod identity;
mod launch;
mod local_sessions;
mod model_setup;
mod outside_added;
mod money;
mod policy;
mod refusals;
mod replies;
mod rooms;
mod talk;
mod tools;
#[path = "../../../app-directory/tests/common/mod.rs"]
mod vendor;
mod web;
