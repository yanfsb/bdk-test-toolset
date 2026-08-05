// Wallet lifecycle helpers.

use anyhow::Result;
use bdk_bitcoind_rpc::{bitcoincore_rpc::Client, Emitter};
use bdk_wallet::bitcoin::Network;
use bdk_wallet::{PersistedWallet, Wallet};

/// Create a regtest wallet in memory with the given descriptors.
pub fn create_regtest_wallet(descriptor: &str, change_descriptor: &str) -> Result<Wallet> {
    let wallet = Wallet::create(descriptor.to_owned(), change_descriptor.to_owned())
        .network(Network::Regtest)
        .create_wallet_no_persist()?;
    Ok(wallet)
}

/// Create a persisted SQLite wallet for regtest testing.
pub fn create_persisted_wallet(
    descriptor: &str,
    change_descriptor: &str,
    db_path: &str,
) -> Result<PersistedWallet<bdk_wallet::rusqlite::Connection>> {
    let mut connection = bdk_wallet::rusqlite::Connection::open(db_path)?;
    let wallet = Wallet::create(descriptor.to_owned(), change_descriptor.to_owned())
        .network(Network::Regtest)
        .create_wallet(&mut connection)?;
    Ok(wallet)
}

/// Sync a wallet using the bdk_bitcoind_rpc emitter.
pub fn sync_wallet(wallet: &mut Wallet, rpc: &Client) -> Result<()> {
    let mut emitter = Emitter::new(
        rpc,
        wallet.latest_checkpoint(),
        0,
        wallet
            .transactions()
            .filter(|tx| tx.chain_position.is_unconfirmed()),
    );

    while let Some(block) = emitter.next_block()? {
        wallet.apply_block_connected_to(
            &block.block,
            block.block_height(),
            block.connected_to(),
        )?;
    }

    let mempool = emitter.mempool()?;
    wallet.apply_evicted_txs(mempool.evicted);
    wallet.apply_unconfirmed_txs(mempool.update);
    Ok(())
}
