// Regtest harness — bundles RPC client + wallet for integration tests.

use anyhow::Result;
use bdk_bitcoind_rpc::bitcoincore_rpc::{Auth, Client};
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
    rpc_url: String,
}

pub struct RegtestHarnessBuilder {
    descriptor: Option<String>,
    change_descriptor: Option<String>,
    rpc_url: String,
    rpc_user: String,
    rpc_pass: String,
    funding_amount: Option<Amount>,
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
        let rpc_url = format!(
            "http://{}:{}@{}",
            self.rpc_user, self.rpc_pass, self.rpc_url
        );
        let rpc = Client::new(&rpc_url, Auth::None)?;

        let descriptor = self
            .descriptor
            .unwrap_or_else(|| "wpkh(tprv...)".to_string());
        let change_descriptor = self
            .change_descriptor
            .unwrap_or_else(|| "wpkh(tprv...)".to_string());

        let wallet = crate::wallet::create_regtest_wallet(&descriptor, &change_descriptor)?;

        let harness = RegtestHarness {
            wallet: Mutex::new(wallet),
            rpc,
            rpc_url,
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

    /// Sync the wallet against the bitcoind RPC backend.
    pub fn sync(&self) -> Result<()> {
        let mut wallet = self.wallet.lock().unwrap();
        crate::wallet::sync_wallet(&mut wallet, &self.rpc_url)
    }

    /// Send funds to the wallet and mine a confirmation block.
    pub fn fund(&self, amount: Amount) -> Result<()> {
        let wallet = self.wallet.lock().unwrap();
        let addr = wallet.reveal_next_address(bdk_wallet::KeychainKind::External);
        let btc_amount = amount.to_btc();

        self.rpc
            .send_to_address(&addr.address, btc_amount, None, None, None, None, None)?;
        self.rpc.generate_to_address(1, &addr.address)?;

        drop(wallet);
        self.sync()
    }

    /// Mine N blocks.
    pub fn mine_blocks(&self, n: u64) -> Result<()> {
        let wallet = self.wallet.lock().unwrap();
        let addr = wallet.reveal_next_address(bdk_wallet::KeychainKind::External);
        self.rpc.generate_to_address(n, &addr.address)?;
        drop(wallet);
        self.sync()
    }
}
