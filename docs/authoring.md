# Repro authoring

A repro is a small, reviewable project that references the toolset instead of
copying it. Keep PR-specific logic in `repro.sh` or `rust-repro/`; common
lifecycle, wallet, assertion, and state helpers belong in the toolset.

## Create a repro

```bash
bdk-test new 500 --target bdk_wallet
bdk-test new 501 --target bdk --crate chain --rust
bdk-test new 502 --target bdk-tx --rust
bdk-test new 503 --target bdk-cli
```

The generated directory is `bdk-prNNN-repro`. It contains:

- `bdk-test.json`: non-secret metadata;
- `repro.sh`: PR-specific shell logic;
- `rust-repro/`: optional Rust repro;
- `notes/`: review tracing and candidate comments;
- `.bdk-test/`: ignored reports and logs;
- `state.env`: ignored runtime state when used by the library.

## Targets

- `bdk_wallet` and `bdk-cli` repros can use the Docker-free `bitcoind` backend (`BDK_TEST_BACKEND=bitcoind`) or Nigiri, `bdk-cli`, and the wallet helpers in `lib.sh`.
- `bdk` repros are Cargo-oriented and select the affected workspace crate via `--crate <name>` (default: `chain`, resolving to `bdk/crates/<name>`).
- `bdk-tx` repros target the `bdk-tx` crate at `BDK_TX_REPO`.

## Rules

- Keep the repro deterministic and focused on one PR behavior.
- Do not put secrets or machine-specific paths in `bdk-test.json`.
- Use `save_state`/`load_state` for multi-step runtime state.
- Use `NO_COLOR=1` in logs intended for CI or agents.
- Do not use `nigiri push` in mempool-sensitive tests; mine explicitly.
- Keep user checkouts untouched; use the opt-in non-destructive `bdk-test checkout --repo <repo> --pr <N> --worktree <path>` helper (or external Git worktrees) when isolating PR heads.
