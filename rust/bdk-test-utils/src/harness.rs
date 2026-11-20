// Regtest harness — bundles RPC client + wallet for integration tests.

use anyhow::Result;
use bdk_bitcoind_rpc::bitcoincore_rpc::{Auth, Client, RpcApi};
use bdk_wallet::bitcoin::Amount;
use bdk_wallet::Wallet;
use std::sync::Mutex;

/// A pre-configured regtest test harness.
///
/// Creates a wallet connected to a local regtest bitcoind (Nigiri defaults).
/// Use the builder to customize descriptors, RPC connection, and funding.
pub struct RegtestHarness {
    pub wallet: Mutex<Wallet>,
    pub rpc: Client,
}

pub struct RegtestHarnessBuilder {
    descriptor: Option<String>,
    change_descriptor: Option<String>,
    rpc_url: String,
    rpc_user: String,
    rpc_pass: String,
    funding_amount: Option<Amount>,
}

impl Default for RegtestHarnessBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl RegtestHarnessBuilder {
    fn new() -> Self {
        Self {
            descriptor: None,
            change_descriptor: None,
            rpc_url: "127.0.0.1:18443".to_string(),
            rpc_user: "admin1".to_string(),
            rpc_pass: "123".to_string(),
            funding_amount: None,
        }
    }

    pub fn with_descriptor(mut self, desc: &str, change: &str) -> Self {
        self.descriptor = Some(desc.to_string());
        self.change_descriptor = Some(change.to_string());
        self
    }

    pub fn with_rpc_url(mut self, url: &str, user: &str, pass: &str) -> Self {
        self.rpc_url = url.to_string();
        self.rpc_user = user.to_string();
        self.rpc_pass = pass.to_string();
        self
    }

    pub fn with_funding(mut self, amount: Amount) -> Self {
        self.funding_amount = Some(amount);
        self
    }

    pub fn build(self) -> Result<RegtestHarness> {
        let descriptor = self.descriptor.ok_or_else(|| {
            anyhow::anyhow!(
                "missing descriptor: call .with_descriptor(desc, change) before .build()"
            )
        })?;
        let change_descriptor = self.change_descriptor.ok_or_else(|| {
            anyhow::anyhow!(
                "missing change descriptor: call .with_descriptor(desc, change) before .build()"
            )
        })?;

        let rpc_url = if self.rpc_url.starts_with("http://") || self.rpc_url.starts_with("https://")
        {
            self.rpc_url
        } else {
            format!("http://{}", self.rpc_url)
        };
        let rpc = Client::new(&rpc_url, Auth::UserPass(self.rpc_user, self.rpc_pass))?;

        let wallet = crate::wallet::create_regtest_wallet(&descriptor, &change_descriptor)?;

        let harness = RegtestHarness {
            wallet: Mutex::new(wallet),
            rpc,
        };

        // Sync wallet
        harness.sync()?;

        // Optional funding
        if let Some(amount) = self.funding_amount {
            harness.fund(amount)?;
        }

        Ok(harness)
    }
}

impl RegtestHarness {
    pub fn new() -> RegtestHarnessBuilder {
        RegtestHarnessBuilder::new()
    }

    /// Return the current wallet balance.
    pub fn balance(&self) -> bdk_wallet::Balance {
        let wallet = self.wallet.lock().unwrap();
        wallet.balance()
    }

    /// Sync the wallet against the bitcoind RPC backend.
    pub fn sync(&self) -> Result<()> {
        let mut wallet = self.wallet.lock().unwrap();
        crate::wallet::sync_wallet(&mut wallet, &self.rpc)
    }

    /// Send funds to the wallet and mine a confirmation block.
    pub fn fund(&self, amount: Amount) -> Result<()> {
        let mut wallet = self.wallet.lock().unwrap();
        let addr = wallet.reveal_next_address(bdk_wallet::KeychainKind::External);
        let address = addr.address;
        drop(wallet);

        self.rpc
            .send_to_address(&address, amount, None, None, None, None, None, None)?;
        self.rpc.generate_to_address(1, &address)?;

        self.sync()
    }

    /// Mine N blocks.
    pub fn mine_blocks(&self, n: u64) -> Result<()> {
        let mut wallet = self.wallet.lock().unwrap();
        let addr = wallet.reveal_next_address(bdk_wallet::KeychainKind::External);
        drop(wallet);
        self.rpc.generate_to_address(n, &addr.address)?;
        self.sync()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_fails_fast_when_descriptors_missing() {
        let err = RegtestHarness::new()
            .build()
            .err()
            .expect("build() should fail when descriptors are not provided");
        let msg = err.to_string();
        assert!(
            msg.contains("descriptor"),
            "expected missing-descriptor error, got: {msg}"
        );
        assert!(
            !msg.contains("tprv"),
            "build() should not fall back to placeholder descriptors, got: {msg}"
        );
    }
}
