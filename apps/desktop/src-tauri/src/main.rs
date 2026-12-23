#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    match arguments.next() {
        Some(first) if first == "mcp" => {}
        // Says which folders a start would use, and starts nothing.
        Some(first) if first == "paths" => return println!("{}", mercury_desktop::storage()),
        _ => return mercury_desktop::run(),
    }
    if let Err(error) = mercury_desktop::assistant::serve(arguments) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
