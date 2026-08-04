// Test assertion helpers for BDK integration tests.

use bdk_bitcoind_rpc::bitcoincore_rpc::{Client, RpcApi};
use bdk_wallet::bitcoin::Amount;
use bdk_wallet::bitcoin::Transaction;
use bdk_wallet::Wallet;

/// Assert that a transaction is currently in the mempool.
pub fn assert_mempool_contains(rpc: &Client, txid: &bdk_wallet::bitcoin::Txid) {
    match rpc.get_mempool_entry(txid) {
        Ok(_) => {}
        Err(e) => panic!("Expected tx {} in mempool, but not found: {}", txid, e),
    }
}

/// Assert that a transaction is NOT in the mempool.
pub fn assert_mempool_not_contains(rpc: &Client, txid: &bdk_wallet::bitcoin::Txid) {
    match rpc.get_mempool_entry(txid) {
        Ok(entry) => panic!(
            "Expected tx {} to NOT be in mempool, but found with fee {}",
            txid, entry.fees.base
        ),
        Err(_) => {}
    }
}

/// Assert the confirmed balance of a wallet.
pub fn assert_confirmed_balance(wallet: &Wallet, expected: Amount) {
    let balance = wallet.balance();
    assert_eq!(
        balance.confirmed, expected,
        "Expected confirmed balance {}, got {}",
        expected, balance.confirmed
    );
}

/// Assert the pending (untrusted) balance of a wallet.
pub fn assert_pending_balance(wallet: &Wallet, expected: Amount) {
    let balance = wallet.balance();
    assert_eq!(
        balance.untrusted_pending, expected,
        "Expected untrusted_pending balance {}, got {}",
        expected, balance.untrusted_pending
    );
}

/// Assert that a transaction has the expected version (e.g., 2 for non-TRUC, 3 for TRUC).
pub fn assert_tx_version(tx: &Transaction, expected: i32) {
    assert_eq!(
        tx.version.0, expected,
        "Expected tx version {}, got {}",
        expected, tx.version.0
    );
}

/// Assert that all inputs of a transaction have nSequence above a threshold.
pub fn assert_sequences_above(tx: &Transaction, threshold: u32) {
    for (i, input) in tx.input.iter().enumerate() {
        assert!(
            input.sequence.0 > threshold,
            "Input {} has sequence {} (must be > {})",
            i,
            input.sequence.0,
            threshold
        );
    }
}
