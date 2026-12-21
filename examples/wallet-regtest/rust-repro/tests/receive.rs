use bdk_bitcoind_rpc::bitcoincore_rpc::{Auth, Client, RpcApi};
use bdk_test_utils::RegtestHarness;
use bdk_wallet::bitcoin::bip32::{DerivationPath, Xpriv};
use bdk_wallet::bitcoin::secp256k1::Secp256k1;
use bdk_wallet::bitcoin::{Amount, Network};
use std::ffi::OsString;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const RPC_USER: &str = "bdk-test-example";
const RPC_PASSWORD: &str = "local-regtest-only";

struct BitcoindProcess {
    child: Child,
    _data_dir: TempDir,
}

impl Drop for BitcoindProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_bitcoind() -> anyhow::Result<(BitcoindProcess, String)> {
    let data_dir = TempDir::new()?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    drop(listener);

    let bitcoind_exe =
        std::env::var_os("BITCOIND_EXE").unwrap_or_else(|| OsString::from("bitcoind"));
    let child = Command::new(bitcoind_exe)
        .arg(format!("-datadir={}", data_dir.path().display()))
        .args([
            "-regtest",
            "-server=1",
            "-listen=0",
            "-daemon=0",
            "-printtoconsole=0",
            "-fallbackfee=0.0001",
            "-rpcbind=127.0.0.1",
            "-rpcallowip=127.0.0.1",
        ])
        .arg(format!("-rpcport={port}"))
        .arg(format!("-rpcuser={RPC_USER}"))
        .arg(format!("-rpcpassword={RPC_PASSWORD}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bitcoind = BitcoindProcess {
        child,
        _data_dir: data_dir,
    };
    let rpc_url = format!("http://127.0.0.1:{port}");
    let started = Instant::now();

    let rpc = loop {
        if let Some(status) = bitcoind.child.try_wait()? {
            anyhow::bail!("bitcoind exited during startup with {status}");
        }
        if let Ok(client) = Client::new(
            &rpc_url,
            Auth::UserPass(RPC_USER.to_string(), RPC_PASSWORD.to_string()),
        ) {
            if client.get_blockchain_info().is_ok() {
                break client;
            }
        }
        if started.elapsed() >= Duration::from_secs(10) {
            anyhow::bail!("bitcoind RPC did not become ready at {rpc_url}");
        }
        thread::sleep(Duration::from_millis(100));
    };

    rpc.create_wallet("funder", None, None, None, None)?;
    let funder = Client::new(
        &format!("{rpc_url}/wallet/funder"),
        Auth::UserPass(RPC_USER.to_string(), RPC_PASSWORD.to_string()),
    )?;
    let mining_address = funder.get_new_address(None, None)?.assume_checked();
    rpc.generate_to_address(101, &mining_address)?;

    Ok((bitcoind, format!("{rpc_url}/wallet/funder")))
}

fn test_descriptors() -> anyhow::Result<(String, String)> {
    let secp = Secp256k1::new();
    let master = Xpriv::new_master(Network::Regtest, &[42; 32])?;
    let fingerprint = master.fingerprint(&secp);
    let account_path = DerivationPath::from_str("m/84h/1h/0h")?;
    let account = master.derive_priv(&secp, &account_path)?;
    let origin = format!("{fingerprint}/84h/1h/0h");

    Ok((
        format!("wpkh([{origin}]{account}/0/*)"),
        format!("wpkh([{origin}]{account}/1/*)"),
    ))
}

#[test]
fn wallet_receives_a_confirmed_regtest_payment() -> anyhow::Result<()> {
    let (_bitcoind, rpc_url) = start_bitcoind()?;
    let (external, internal) = test_descriptors()?;
    let harness = RegtestHarness::new()
        .with_rpc_url(&rpc_url, RPC_USER, RPC_PASSWORD)
        .with_descriptor(&external, &internal)
        .build()?;
    let payment = Amount::from_sat(100_000_000);

    assert_eq!(harness.balance().confirmed, Amount::ZERO);
    harness.fund(payment)?;
    assert_eq!(harness.balance().confirmed, payment);

    Ok(())
}
