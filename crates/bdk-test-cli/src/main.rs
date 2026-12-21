mod cli;
mod context;
mod error;
mod handlers;
mod output;

use crate::cli::Cli;
use crate::context::AppContext;
use crate::error::CliError;
use crate::handlers::AppCommand;
use crate::output::{FormatOutput, OutputFormat};
use clap::Parser;
use serde_json::json;
use std::process::ExitCode;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    init_tracing();

    let cli = Cli::parse();
    let format = cli.format;

    match run_cli(cli).await {
        Ok(exit_code) => ExitCode::from(clamp_exit_code(exit_code)),
        Err(err) => {
            let code = err.exit_code();
            emit_error(&err, format, code);
            ExitCode::from(clamp_exit_code(code))
        }
    }
}

async fn run_cli(cli: Cli) -> Result<i32, CliError> {
    let ctx = AppContext::from_cli(cli.repro_dir, cli.format)?;
    let output = cli.command.execute(&ctx).await?;
    let rendered = output.format(ctx.format)?;
    println!("{rendered}");
    Ok(output.exit_code)
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

fn emit_error(err: &CliError, format: OutputFormat, exit_code: i32) {
    match format {
        OutputFormat::Text => {
            eprintln!("error: {err}");
        }
        OutputFormat::Json => {
            let payload = json!({
                "status": "error",
                "exit_code": exit_code,
                "error": err.to_string(),
            });
            match serde_json::to_string_pretty(&payload) {
                Ok(rendered) => println!("{rendered}"),
                Err(_) => eprintln!("error: {err}"),
            }
        }
    }
}

fn clamp_exit_code(code: i32) -> u8 {
    u8::try_from(code).unwrap_or(1)
}
