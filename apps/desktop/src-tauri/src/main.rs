#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_none_or(|first| first != "mcp") {
        return mercury_desktop::run();
    }
    if let Err(error) = mercury_desktop::assistant::serve(arguments) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
