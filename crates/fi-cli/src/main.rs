use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(fi_cli::run_cli())
}
