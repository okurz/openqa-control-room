use std::process::ExitCode;

fn main() -> ExitCode {
    match ocr_cli::run_cli(std::env::args().collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
