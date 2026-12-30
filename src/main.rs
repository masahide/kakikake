mod cli;
mod demo;

use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let output = cli::run(std::env::args_os().skip(1).collect());
    if io::stdout()
        .lock()
        .write_all(output.stdout.as_bytes())
        .is_err()
        || io::stderr()
            .lock()
            .write_all(output.stderr.as_bytes())
            .is_err()
    {
        return ExitCode::FAILURE;
    }
    ExitCode::from(output.code)
}
