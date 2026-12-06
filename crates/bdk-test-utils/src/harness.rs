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
    #[allow(clippy::new_ret_no_self)]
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

/// A self-contained regtest harness backed by [`bdk_testenv::TestEnv`].
///
/// Respects `BITCOIND_EXE` and `ELECTRS_EXE` automatically via `bdk_testenv`,
/// and supports custom [`bdk_testenv::bitcoind::Conf`] (for example `-mocktime`
/// or mempool policy flags) while preserving the [`RegtestHarness`] wallet/RPC APIs.
#[cfg(feature = "testenv")]
pub struct TestenvHarness {
    pub env: bdk_testenv::TestEnv,
    pub wallet: Mutex<Wallet>,
    pub rpc: Client,
}

#[cfg(feature = "testenv")]
pub struct TestenvHarnessBuilder<'a> {
    descriptor: Option<String>,
    change_descriptor: Option<String>,
    config: bdk_testenv::Config<'a>,
    funding_amount: Option<Amount>,
}

#[cfg(feature = "testenv")]
impl Default for TestenvHarnessBuilder<'_> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "testenv")]
impl<'a> TestenvHarnessBuilder<'a> {
    fn new() -> Self {
        Self {
            descriptor: None,
            change_descriptor: None,
            config: bdk_testenv::Config::default(),
            funding_amount: None,
        }
    }

    /// Set the external and internal (change) wallet descriptors.
    pub fn with_descriptor(mut self, desc: &str, change: &str) -> Self {
        self.descriptor = Some(desc.to_string());
        self.change_descriptor = Some(change.to_string());
        self
    }

    /// Override the `bitcoind` configuration (e.g. `-mocktime`, mempool flags).
    pub fn with_bitcoind_conf(mut self, conf: bdk_testenv::bitcoind::Conf<'a>) -> Self {
        self.config.bitcoind = conf;
        self
    }

    /// Override the full `bdk_testenv::Config` (`bitcoind` and `electrsd`).
    pub fn with_config(mut self, config: bdk_testenv::Config<'a>) -> Self {
        self.config = config;
        self
    }

    /// Optionally fund the wallet with `amount` after initial sync.
    pub fn with_funding(mut self, amount: Amount) -> Self {
        self.funding_amount = Some(amount);
        self
    }

    /// Inspect the configured `bitcoind::Conf`.
    pub fn bitcoind_conf(&self) -> &bdk_testenv::bitcoind::Conf<'a> {
        &self.config.bitcoind
    }

    /// Start `bdk_testenv::TestEnv`, create and sync the wallet, and optionally fund it.
    pub fn build(self) -> Result<TestenvHarness> {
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

        let env = bdk_testenv::TestEnv::new_with_config(self.config)?;
        let rpc = Client::new(
            &env.bitcoind.rpc_url(),
            Auth::CookieFile(env.bitcoind.params.cookie_file.clone()),
        )?;
        let wallet = crate::wallet::create_regtest_wallet(&descriptor, &change_descriptor)?;

        let harness = TestenvHarness {
            env,
            wallet: Mutex::new(wallet),
            rpc,
        };

        harness.sync()?;

        if let Some(amount) = self.funding_amount {
            harness.fund(amount)?;
        }

        Ok(harness)
    }
}

#[cfg(feature = "testenv")]
impl TestenvHarness {
    /// Start building a [`TestenvHarness`] with default `bdk_testenv` configuration.
    #[allow(clippy::new_ret_no_self)]
    pub fn new<'a>() -> TestenvHarnessBuilder<'a> {
        TestenvHarnessBuilder::new()
    }

    /// Start building a [`TestenvHarness`] with a custom `bitcoind::Conf`.
    pub fn from_testenv_conf<'a>(
        conf: bdk_testenv::bitcoind::Conf<'a>,
    ) -> TestenvHarnessBuilder<'a> {
        TestenvHarnessBuilder::new().with_bitcoind_conf(conf)
    }

    /// Return the current wallet balance.
    pub fn balance(&self) -> bdk_wallet::Balance {
        let wallet = self.wallet.lock().unwrap_or_else(|e| e.into_inner());
        wallet.balance()
    }

    /// Sync the wallet against the managed `bitcoind` RPC backend.
    pub fn sync(&self) -> Result<()> {
        let mut wallet = self.wallet.lock().unwrap_or_else(|e| e.into_inner());
        crate::wallet::sync_wallet(&mut wallet, &self.rpc)
    }

    /// Send funds to the wallet and mine a confirmation block.
    pub fn fund(&self, amount: Amount) -> Result<()> {
        let mut wallet = self.wallet.lock().unwrap_or_else(|e| e.into_inner());
        let addr = wallet.reveal_next_address(bdk_wallet::KeychainKind::External);
        let address = addr.address;
        drop(wallet);

        self.rpc
            .send_to_address(&address, amount, None, None, None, None, None, None)?;
        self.rpc.generate_to_address(1, &address)?;

        self.sync()
    }

    /// Mine `n` blocks to the wallet's next external address and sync.
    pub fn mine_blocks(&self, n: u64) -> Result<()> {
        let mut wallet = self.wallet.lock().unwrap_or_else(|e| e.into_inner());
        let addr = wallet.reveal_next_address(bdk_wallet::KeychainKind::External);
        drop(wallet);
        self.rpc.generate_to_address(n, &addr.address)?;
        self.sync()
    }

    /// Return the managed `bitcoind` RPC URL.
    pub fn rpc_url(&self) -> String {
        self.env.bitcoind.rpc_url()
    }

    /// Return the managed Electrum server URL.
    pub fn electrum_url(&self) -> String {
        self.env.electrsd.electrum_url.clone()
    }

    /// Return the managed Esplora HTTP URL, if enabled.
    pub fn esplora_url(&self) -> Option<String> {
        self.env.electrsd.esplora_url.clone()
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

    #[cfg(feature = "testenv")]
    #[test]
    fn testenv_builder_fails_fast_when_descriptors_missing() {
        let err = TestenvHarness::new()
            .build()
            .err()
            .expect("build() should fail when descriptors are not provided");
        let msg = err.to_string();
        assert!(
            msg.contains("descriptor"),
            "expected missing-descriptor error, got: {msg}"
        );
    }

    #[cfg(feature = "testenv")]
    #[test]
    fn testenv_from_conf_preserves_custom_bitcoind_args() {
        let mut conf = bdk_testenv::bitcoind::Conf::default();
        conf.args.push("-mocktime=1700000000");
        conf.args.push("-mempoolfullrbf=1");

        let builder = TestenvHarness::from_testenv_conf(conf);
        assert!(builder
            .bitcoind_conf()
            .args
            .contains(&"-mocktime=1700000000"));
        assert!(builder.bitcoind_conf().args.contains(&"-mempoolfullrbf=1"));

        let err = builder
            .build()
            .err()
            .expect("build() should still fail fast without descriptors");
        assert!(err.to_string().contains("descriptor"));
    }
}
