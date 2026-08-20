# Repro authoring

A repro is a small, reviewable project that references the toolset instead of
copying it. Keep PR-specific logic in `repro.sh` or `rust-repro/`; common
lifecycle, wallet, assertion, and state helpers belong in the toolset.

## Create a repro

```bash
bdk-test new 500 --target bdk_wallet
bdk-test new 501 --target bdk --rust
```

The generated directory is `bdk-prNNN-repro`. It contains:

- `bdk-test.json`: non-secret metadata;
- `repro.sh`: PR-specific shell logic;
- `rust-repro/`: optional Rust repro;
- `notes/`: review tracing and candidate comments;
- `.bdk-test/`: ignored reports and logs;
- `state.env`: ignored runtime state when used by the library.

## Targets

`bdk_wallet` repros can use Nigiri, `bdk-cli`, and the wallet helpers in
`lib.sh`. `bdk` repros are Cargo-oriented and should select the smallest affected
workspace crate. The `--target bdk --rust` scaffold starts with a path dependency
to `bdk/crates/chain`; replace it with the affected crate when authoring the
case.

## Rules

- Keep the repro deterministic and focused on one PR behavior.
- Do not put secrets or machine-specific paths in `bdk-test.json`.
- Use `save_state`/`load_state` for multi-step runtime state.
- Use `NO_COLOR=1` in logs intended for CI or agents.
- Do not use `nigiri push` in mempool-sensitive tests; mine explicitly.
- Leave branch and worktree preparation to Git tooling outside the sidecar.
