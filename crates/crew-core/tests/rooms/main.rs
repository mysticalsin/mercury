//! Rooms, room tasks and requests, standing work, discovery and agent imports. One module per
//! reference test file.

#[path = "../people/case.rs"]
#[allow(dead_code)]
mod case;
mod run;

mod agent_imports;
mod discovery;
mod room_editor;
mod room_requests;
mod room_tasks;
mod rooms;
mod workflows;
