//! parakeet-cli: speech to text with NVIDIA Parakeet ONNX models.
//!
//! stdout carries machine readable output only; diagnostics go to stderr.

mod args;
mod audio;
mod capture;
mod commands;
mod config;
mod download;
mod engine;
mod error;
mod model;
mod protocol;
mod runtime;
mod serve;
mod signals;

use std::process::ExitCode;

/// Component/CLI version. `combined Build` keeps Cargo.toml and this crate in
/// step, and every protocol payload reports it from here.
pub const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    // A Ctrl-C during `serve` must flush the model tail before exiting.
    signals::install();
    runtime::prepare();
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match run(&argv) {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => error.exit(),
    }
}

fn run(argv: &[String]) -> error::Result<i32> {
    let parsed = args::parse(argv)?;
    commands::run(parsed.command, &parsed)
}
