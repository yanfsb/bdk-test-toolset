pub mod checkout;
pub mod doctor;
pub mod new;
pub mod review;
pub mod run;
pub mod verify;

use crate::cli::Commands;
use crate::context::AppContext;
use crate::error::CliError;
use crate::output::CommandOutput;
use async_trait::async_trait;

/// Unified command execution trait modeled on `bdk-cli`.
#[async_trait]
pub trait AppCommand {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError>;
}

#[async_trait]
impl AppCommand for Commands {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError> {
        match self {
            Self::Doctor(cmd) => cmd.execute(ctx).await,
            Self::New(cmd) => cmd.execute(ctx).await,
            Self::Checkout(cmd) => cmd.execute(ctx).await,
            Self::Run(cmd) => cmd.execute(ctx).await,
            Self::Verify(cmd) => cmd.execute(ctx).await,
            Self::Review(cmd) => cmd.execute(ctx).await,
        }
    }
}
