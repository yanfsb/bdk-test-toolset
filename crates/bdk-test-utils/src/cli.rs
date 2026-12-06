//! Wrapper around `bdk-cli` (or arbitrary CLI binaries) for integration tests.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use serde_json::Value;

/// Default Bitcoin network passed to `bdk-cli`.
pub const DEFAULT_NETWORK: &str = "regtest";

/// Default binary name when `BDK_CLI_BIN` is not set.
pub const DEFAULT_BIN: &str = "bdk-cli";

/// Environment variable overriding the `bdk-cli` binary path.
pub const BDK_CLI_BIN_ENV: &str = "BDK_CLI_BIN";

/// Captured output of a CLI invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    pub stdout: String,
    pub stderr: String,
    pub status_code: i32,
}

impl CliOutput {
    /// Returns `true` when the process exited with status code `0`.
    pub fn success(&self) -> bool {
        self.status_code == 0
    }
}

/// Runs `bdk-cli` commands with a configured binary path, datadir, and network.
#[derive(Debug, Clone)]
pub struct CliRunner {
    bin_path: PathBuf,
    datadir: PathBuf,
    network: String,
    global_flags: bool,
}

impl CliRunner {
    /// Create a new `CliRunner` with an explicit binary path, datadir, and network.
    ///
    /// If `network` is empty or whitespace, defaults to [`DEFAULT_NETWORK`] (`"regtest"`).
    pub fn new(
        bin_path: impl Into<PathBuf>,
        datadir: impl Into<PathBuf>,
        network: impl Into<String>,
    ) -> Self {
        let network = network.into();
        let network = if network.trim().is_empty() {
            DEFAULT_NETWORK.to_string()
        } else {
            network
        };
        Self {
            bin_path: bin_path.into(),
            datadir: datadir.into(),
            network,
            global_flags: true,
        }
    }

    /// Create a `CliRunner` resolving the binary from `BDK_CLI_BIN` or falling back to `"bdk-cli"`.
    pub fn from_env_or_path(datadir: impl Into<PathBuf>, network: impl Into<String>) -> Self {
        let bin_path = std::env::var(BDK_CLI_BIN_ENV)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_BIN.to_string());
        Self::new(bin_path, datadir, network)
    }

    /// Disable automatic prepending of `--datadir <dir> --network <net>` flags.
    ///
    /// Useful when wrapping helper scripts or non-`bdk-cli` binaries.
    pub fn without_global_flags(mut self) -> Self {
        self.global_flags = false;
        self
    }

    /// Return the configured binary path.
    pub fn bin_path(&self) -> &Path {
        &self.bin_path
    }

    /// Return the configured data directory.
    pub fn datadir(&self) -> &Path {
        &self.datadir
    }

    /// Return the configured network name.
    pub fn network(&self) -> &str {
        &self.network
    }

    /// Execute the binary with the given arguments and return its captured output.
    ///
    /// Non-zero exit codes are returned in [`CliOutput::status_code`] rather than as an `Err`;
    /// an error is returned only if spawning or waiting on the process fails.
    pub fn run(&self, args: &[&str]) -> Result<CliOutput> {
        let mut cmd = Command::new(&self.bin_path);
        if self.global_flags {
            cmd.arg("--datadir")
                .arg(&self.datadir)
                .arg("--network")
                .arg(&self.network);
        }
        cmd.args(args);

        let output = cmd
            .output()
            .with_context(|| format!("failed to execute `{}`", self.bin_path.display()))?;

        Ok(CliOutput {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            status_code: output.status.code().unwrap_or(-1),
        })
    }

    /// Execute the binary, require a zero exit status, and parse `stdout` as JSON.
    pub fn run_json(&self, args: &[&str]) -> Result<Value> {
        let output = self.run(args)?;
        if !output.success() {
            bail!(
                "command `{}` failed with exit code {}: {}",
                self.bin_path.display(),
                output.status_code,
                output.stderr.trim()
            );
        }

        serde_json::from_str(&output.stdout).with_context(|| {
            format!(
                "failed to parse JSON from `{}` stdout: {}",
                self.bin_path.display(),
                output.stdout.trim()
            )
        })
    }

    /// Execute the binary and assert that it exits non-zero with `stderr` containing `stderr_needle`.
    pub fn expect_fail(&self, args: &[&str], stderr_needle: &str) -> Result<CliOutput> {
        let output = self.run(args)?;
        if output.success() {
            bail!(
                "expected `{}` to fail, but it succeeded with stdout: {}",
                self.bin_path.display(),
                output.stdout.trim()
            );
        }
        if !output.stderr.contains(stderr_needle) {
            bail!(
                "expected stderr of `{}` to contain {:?}, got: {:?}",
                self.bin_path.display(),
                stderr_needle,
                output.stderr
            );
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn new_defaults_empty_network_to_regtest() {
        let runner = CliRunner::new("echo", "/tmp/bdk-cli-test", "");
        assert_eq!(runner.bin_path(), Path::new("echo"));
        assert_eq!(runner.datadir(), Path::new("/tmp/bdk-cli-test"));
        assert_eq!(runner.network(), DEFAULT_NETWORK);
    }

    #[test]
    fn from_env_or_path_uses_env_and_fallback() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = std::env::var_os(BDK_CLI_BIN_ENV);

        std::env::remove_var(BDK_CLI_BIN_ENV);
        let fallback = CliRunner::from_env_or_path("/tmp/data", "signet");
        assert_eq!(fallback.bin_path(), Path::new(DEFAULT_BIN));
        assert_eq!(fallback.network(), "signet");

        std::env::set_var(BDK_CLI_BIN_ENV, "/custom/bin/bdk-cli");
        let custom = CliRunner::from_env_or_path("/tmp/data", "regtest");
        assert_eq!(custom.bin_path(), Path::new("/custom/bin/bdk-cli"));

        match prev {
            Some(val) => std::env::set_var(BDK_CLI_BIN_ENV, val),
            None => std::env::remove_var(BDK_CLI_BIN_ENV),
        }
    }

    #[test]
    fn run_passes_global_flags_and_captures_stdout() {
        let runner = CliRunner::new("echo", "/tmp/bdk-datadir", "regtest");
        let out = runner.run(&["wallet", "balance"]).expect("echo should run");
        assert!(out.success());
        assert_eq!(out.status_code, 0);
        assert_eq!(
            out.stdout.trim(),
            "--datadir /tmp/bdk-datadir --network regtest wallet balance"
        );
        assert!(out.stderr.is_empty());
    }

    #[test]
    fn run_captures_nonzero_exit_code() {
        let runner = CliRunner::new("false", "/tmp/bdk-datadir", "regtest").without_global_flags();
        let out = runner.run(&[]).expect("false should execute");
        assert!(!out.success());
        assert_ne!(out.status_code, 0);
    }

    #[test]
    fn run_json_parses_valid_json_output() {
        let runner = CliRunner::new("sh", "/tmp/bdk-datadir", "regtest").without_global_flags();
        let val = runner
            .run_json(&["-c", r#"printf '{"confirmed":1000,"untrusted":0}'"#])
            .expect("valid JSON should parse");
        assert_eq!(val["confirmed"], 1000);
        assert_eq!(val["untrusted"], 0);
    }

    #[test]
    fn run_json_fails_on_invalid_json() {
        let runner = CliRunner::new("sh", "/tmp/bdk-datadir", "regtest").without_global_flags();
        let err = runner
            .run_json(&["-c", "echo not-json"])
            .expect_err("invalid JSON should fail");
        assert!(
            err.to_string().contains("failed to parse JSON"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn run_json_fails_on_nonzero_status() {
        let runner = CliRunner::new("sh", "/tmp/bdk-datadir", "regtest").without_global_flags();
        let err = runner
            .run_json(&["-c", "echo boom >&2; exit 2"])
            .expect_err("non-zero exit should fail");
        let msg = err.to_string();
        assert!(msg.contains("exit code 2"), "unexpected error: {msg}");
        assert!(msg.contains("boom"), "unexpected error: {msg}");
    }

    #[test]
    fn expect_fail_succeeds_when_exit_nonzero_and_stderr_matches() {
        let runner = CliRunner::new("sh", "/tmp/bdk-datadir", "regtest").without_global_flags();
        let out = runner
            .expect_fail(
                &["-c", "echo 'invalid descriptor' >&2; exit 1"],
                "descriptor",
            )
            .expect("expected failure should match");
        assert_eq!(out.status_code, 1);
        assert!(out.stderr.contains("invalid descriptor"));
    }

    #[test]
    fn expect_fail_errors_when_command_succeeds() {
        let runner = CliRunner::new("sh", "/tmp/bdk-datadir", "regtest").without_global_flags();
        let err = runner
            .expect_fail(&["-c", "echo ok"], "anything")
            .expect_err("zero exit should error in expect_fail");
        assert!(
            err.to_string().contains("succeeded"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn expect_fail_errors_when_stderr_needle_missing() {
        let runner = CliRunner::new("sh", "/tmp/bdk-datadir", "regtest").without_global_flags();
        let err = runner
            .expect_fail(&["-c", "echo 'wrong error' >&2; exit 1"], "expected needle")
            .expect_err("missing needle should error");
        assert!(
            err.to_string().contains("expected needle"),
            "unexpected error: {err}"
        );
    }
}
