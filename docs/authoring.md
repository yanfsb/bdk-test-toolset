# Repro authoring

A repro is a small, reviewable project that demonstrates one behavior in a BDK change. Keep the PR-specific assertion in the repro and use the shared `bdk-test-utils` harness when it genuinely reduces setup or boilerplate.

## Create a PR repro

```bash
bdk-test new bdk_wallet 611
```

The command creates `reviews/bdk_wallet-pr611/` with:

- `bdk-test.json`: non-secret PR metadata;
- `README.md`: the PR URL and run/verify commands;
- `rust-repro/`: a standalone Cargo package with an intentionally failing TODO test;
- `notes/pr-611-review.md` and `notes/pr-611-comments.md`;
- `.gitignore`: excludes local `.bdk-test/` reports, detached `.worktrees/`, and `rust-repro/target/` build output.

Replace the TODO with a focused regression test before running or sharing the repro. A scaffold passing without a real assertion is not evidence that the PR behavior was tested.

Use another output location with `--dir`:

```bash
bdk-test new bdk_wallet 611 --dir /tmp/bdk-wallet-pr611
```

Supported targets are `bdk_wallet`, `bdk`, `bdk-tx`, and `bdk-cli`.

## Check out the PR head

Configure an existing local checkout through the matching environment variable, or pass its auto-detected remote directly:

```bash
BDK_WALLET_REPO=/path/to/bdk_wallet \
  bdk-test --repro-dir reviews/bdk_wallet-pr611 \
  checkout bdk_wallet 611
```

This fetches `pull/611/head` and creates a detached worktree under the repro's `.worktrees/` directory. It does not switch branches or reset the existing checkout. Review the worktree path before running untrusted changes.

## Run and verify

```bash
bdk-test --repro-dir reviews/bdk_wallet-pr611 \
  run --report reviews/bdk_wallet-pr611/.bdk-test/run.json

bdk-test --repro-dir reviews/bdk_wallet-pr611 \
  verify --require-run-report --format json
```

`run` executes `rust-repro/Cargo.toml` when present. The CLI retains a `repro.sh` fallback for older repro directories. The exit status from the repro is preserved.

## Optional staged review

```bash
bdk-test --repro-dir reviews/bdk_wallet-pr611 \
  review bdk_wallet 611 \
  --provider codex-daybreak \
  --worktree reviews/bdk_wallet-pr611/.worktrees/bdk_wallet-pr611
```

The CLI resolves the GitHub PR base branch and computes its merge base with the selected head. For offline work, supply a locally available base commit explicitly:

```bash
bdk-test --repro-dir reviews/bdk_wallet-pr611 \
  review bdk_wallet 611 --provider mock --offline \
  --worktree reviews/bdk_wallet-pr611/.worktrees/bdk_wallet-pr611 \
  --base-sha <local-base-commit>
```

When `--resume` is used, pipeline artifacts are reused only if the cached target (including base and head commits) matches the requested target.

## Repro principles

- Test one behavior and make the regression assertion fail if the fix is removed.
- Record exact commits and commands in review notes; do not claim a test passed when it did not run.
- Do not put credentials, private keys, machine-specific paths, or runtime state in `bdk-test.json`.
- Keep runtime reports, logs, and pipeline state under ignored `.bdk-test/`.
- Use a detached worktree for a PR head; never reset or switch a user's existing checkout.
- Reproduce with the smallest deterministic test that proves the behavior.
