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
            .filter(|tx| tx.chain_position.is_unconfirmed())
            .map(|tx| tx.tx_node.tx),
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

/// Full-scan and sync a wallet against an Electrum server (e.g., `"tcp://127.0.0.1:50000"`).
#[cfg(feature = "electrum")]
pub fn sync_wallet_electrum(
    wallet: &mut Wallet,
    electrum_url: &str,
    stop_gap: usize,
    batch_size: usize,
) -> Result<()> {
    let client = bdk_electrum::BdkElectrumClient::new(bdk_electrum::electrum_client::Client::new(
        electrum_url,
    )?);
    client.populate_tx_cache(wallet.tx_graph().full_txs().map(|tx_node| tx_node.tx));

    let request = wallet.start_full_scan();
    let update = client.full_scan(request, stop_gap, batch_size, true)?;
    wallet.apply_update(update)?;
    Ok(())
}

/// Full-scan and sync a wallet against an Esplora server (e.g., `"http://127.0.0.1:3000"`).
#[cfg(feature = "esplora")]
pub fn sync_wallet_esplora(
    wallet: &mut Wallet,
    esplora_url: &str,
    stop_gap: usize,
    parallel_requests: usize,
) -> Result<()> {
    use bdk_esplora::EsploraExt;

    let client = bdk_esplora::esplora_client::Builder::new(esplora_url).build_blocking();
    let request = wallet.start_full_scan();
    let update = client.full_scan(request, stop_gap, parallel_requests)?;
    wallet.apply_update(update)?;
    Ok(())
}
