#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

fn main() {
    // Before anything else: as a reading process it opens no window, folder or Keychain.
    local_brain_server::answer_if_reading_files();
    let mut arguments = std::env::args_os().skip(1);
    match arguments.next() {
        Some(first) if first == "mcp" => {}
        // Runs as the server that "Try a server on this Mac" starts.
        Some(first) if first == "server" => {
            if mercury_desktop::try_server::serve_command(arguments).is_err() {
                std::process::exit(2);
            }
            return;
        }
        // Says which folders a start would use, and starts nothing.
        Some(first) if first == "paths" => return println!("{}", mercury_desktop::storage()),
        _ => return mercury_desktop::run(),
    }
    if let Err(error) = mercury_desktop::assistant::serve(arguments) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
