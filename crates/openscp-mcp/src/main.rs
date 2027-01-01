#![forbid(unsafe_code)]
//! One stdio connection per process. The application and model credentials are never loaded.
mod config;
mod protocol;
mod server;

use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    let host = match config::Host::parse(env::args_os().skip(1)) {
        Ok(Some(host)) => host,
        Ok(None) => return ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("openscp-mcp: {reason}\n{}", config::USAGE);
            return ExitCode::from(2);
        }
    };
    match server::serve(&host, io::stdin().lock(), io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("openscp-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}
