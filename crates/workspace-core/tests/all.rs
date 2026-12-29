//! The test files of this crate as one program. A program for each would take over 100 MB and a
//! link of its own. A file that is missing here fails tests/programs.rs in workspace-core.

mod checker_trust;
mod context_pack;
mod folder;
mod folders;
mod identity;
mod imports;
mod in_step;
mod in_step_random;
mod locked;
mod locks;
mod meetings;
mod notes;
mod programs;
mod recall_eval;
mod review;
mod tidy;
mod words;
