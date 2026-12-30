//! The test files of this crate as one program. A program for each would take over 100 MB and a
//! link of its own. A file that is missing here fails tests/programs.rs in workspace-core.

#[cfg(feature = "desk")]
#[path = "../../voice/tests/common/mod.rs"]
mod speech;

mod admin;
mod brain_mcp;
#[cfg(feature = "desk")]
mod command_line;
#[cfg(feature = "desk")]
mod call_help;
mod field_guide;
mod hosting;
mod hostile_files;
mod meeting_ask;
#[cfg(feature = "desk")]
mod meeting_keep;
#[cfg(feature = "desk")]
mod meeting_minutes;
#[cfg(feature = "desk")]
mod meeting_notes;
mod models;
#[path = "outside/mod.rs"]
mod outside;
mod outside_tools;
mod reading_limits;
mod rules;
#[cfg(feature = "desk")]
mod voice_http;
