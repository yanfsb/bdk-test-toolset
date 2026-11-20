// PR #{{PR_NAME}} reproduction — Rust test harness
//
// Usage:
//   set -a; source ../state.env; set +a
//   cargo run --release

use bdk_test_utils::RegtestHarness;
use std::env;

fn main() -> anyhow::Result<()> {
    let desc = env::var("DESCRIPTOR")?;
    let change = env::var("CHANGE_DESCRIPTOR")?;

    let h = RegtestHarness::new()
        .with_descriptor(&desc, &change)
        .build()?;

    println!("Wallet balance: {:?}", h.balance());

    // TODO: Implement PR-specific test logic here

    Ok(())
}
