//! Answers an assistant such as Claude Desktop. Settings connects one by naming this app and `mcp --vault FOLDER`.

use std::ffi::OsString;
use std::path::PathBuf;

use workspace_core::WorkspaceVault;

/// Serves the assistant until it leaves. `arguments` are those after `mcp`. Shows no window.
pub fn serve(mut arguments: impl Iterator<Item = OsString>) -> Result<(), String> {
    let folder = match (arguments.next(), arguments.next()) {
        (Some(name), Some(folder)) if name == "--vault" => PathBuf::from(folder),
        _ => return Err("mcp needs --vault and the folder with your notes.".into()),
    };
    let vault = WorkspaceVault::open_or_init(&folder, "Mercury").map_err(|error| error.to_string())?;
    local_brain_server::shared_tools::run_stdio(&vault).map_err(|error| error.to_string())
}
