//! The test files of this crate as one program. A program for each would take over 100 MB and a
//! link of its own. A file that is missing here fails tests/programs.rs in workspace-core.

#[path = "../../app-directory/tests/common/mod.rs"]
mod vendor;
mod jobs_base;

mod actions;
mod apps;
mod attention;
mod backups;
mod beside;
mod board;
mod brain_draft;
mod brain_mcp;
mod browser_tools;
mod capture;
mod company;
mod company_limits;
mod decide;
mod decisions;
mod delegation;
mod first_job;
mod first_model;
mod folder_output;
mod folders;
mod for_every;
mod hiring_model;
mod history;
mod inbox;
mod keep;
mod knowledge;
mod later_work;
mod lead;
mod leaving;
mod mac_tools;
mod models;
mod notch;
mod note_checks;
mod note_requests;
mod office_files;
mod ollama;
mod outside_tools;
mod processes;
mod public_links;
mod queueing;
mod races;
mod records;
mod retrieval;
mod room_keys;
mod runs;
mod screens;
mod server_backup;
mod sign_in;
mod skills_in_runs;
mod store;
mod today;
mod tools;
