// Wallet lifecycle helpers.

use anyhow::Result;
use bdk_wallet::bitcoin::Network;
use bdk_wallet::{KeychainKind, PersistedWallet, Wallet};

/// Create a regtest wallet in memory with the given descriptors.
pub fn create_regtest_wallet(descriptor: &str, change_descriptor: &str) -> Result<Wallet> {
    let wallet = Wallet::create(descriptor, change_descriptor)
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
    let wallet = Wallet::create(descriptor, change_descriptor)
        .network(Network::Regtest)
        .create_wallet(bdk_wallet::rusqlite::Connection::open(db_path)?)?;
    Ok(wallet)
}

/// Sync a wallet using the bdk_bitcoind_rpc emitter.
pub fn sync_wallet(wallet: &mut Wallet, rpc_url: &str) -> Result<()> {
    use bdk_bitcoind_rpc::Emitter;
    use bdk_wallet::chain::bitcoind_rpc::BlockHash;
    use std::collections::BTreeMap;

    let emitter = Emitter::new(rpc_url, std::time::Duration::from_secs(10));

    // Sync blocks
    let blocks = emitter.emit(0, BlockHash::all())?;
    for block in blocks {
        wallet.apply_block_connected_to(
            &block.block,
            block.height,
            &block.connected_to,
            &BTreeMap::new(),
        )?;
    }

    // Sync mempool
    let mempool = emitter.emit_latest_mempool()?;
    for tx in mempool.full_txs {
        let _ = wallet.apply_unconfirmed_txs([(tx.tx, tx.timestamp)]);
    }

    // Commit
    wallet.commit()?;
    Ok(())
}
