// bdk-test-utils — shared test utilities for BDK PR reproductions
//
// Provides a RegtestHarness that bundles wallet creation, syncing, and
// assertion helpers for use in Rust-based repro tests.

mod assertions;
pub mod cli;
mod harness;
mod wallet;

pub use assertions::*;
pub use harness::*;
pub use wallet::*;

#[cfg(feature = "electrum")]
pub use bdk_electrum;
#[cfg(feature = "esplora")]
pub use bdk_esplora;
#[cfg(feature = "testenv")]
pub use bdk_testenv;
