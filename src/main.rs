use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    println!("Atmosphere Desktop {}", env!("CARGO_PKG_VERSION"));
    match env::args().nth(1).as_deref() {
        Some("--version") => {}
        Some("--dev") => {
            // Keep the development process available for start/stop checks until P0.
            println!("Development scaffold ready. Desktop unchanged.");
            loop {
                std::thread::park();
            }
        }
        None => println!("Project scaffold only. Desktop unchanged."),
        _ => {
            eprintln!("Usage: Atmosphere.exe [--version | --dev]");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
