# Automation contract

`bdk-test` is the Rust CLI used by people, CI, and coding agents to scaffold, run, verify, and optionally review BDK pull-request reproductions. Text is the default output; use `--format json` for machine-readable output.

## Repro layout and metadata

`bdk-test new <repo> <pr> [--dir <path>]` creates a repro directory containing `bdk-test.json`, `README.md`, a Rust repro package, review-note templates, and a `.gitignore` for local runtime artifacts. The generated Rust test is a failing TODO until replaced by a PR-specific regression test.

The versioned manifest contains non-secret identification only, for example:

```json
{
  "schema_version": 1,
  "repository": "bdk_wallet",
  "pr_number": 611,
  "pr_url": "https://github.com/bitcoindevkit/bdk_wallet/pull/611",
  "ai_slop": "low"
}
```

Never put credentials, descriptors, private keys, RPC passwords, local paths, or runtime state in the manifest. Reports and review pipeline state belong under `.bdk-test/` and should not be committed.

## Commands

```bash
bdk-test doctor --format json
bdk-test new bdk_wallet 611
BDK_WALLET_REPO=/path/to/bdk_wallet \
  bdk-test --repro-dir reviews/bdk_wallet-pr611 checkout bdk_wallet 611
bdk-test --repro-dir reviews/bdk_wallet-pr611 run \
  --report reviews/bdk_wallet-pr611/.bdk-test/run.json --format json
bdk-test --repro-dir reviews/bdk_wallet-pr611 verify \
  --require-run-report --format json
```

- `doctor` reports required local tools and configured BDK checkout paths. It does not start services.
- `new` creates a repro and does not overwrite a non-empty target directory.
- `checkout` fetches a PR head to a detached worktree; it does not switch or reset the existing checkout.
- `run` executes `rust-repro/Cargo.toml`, with a legacy `repro.sh` fallback. It writes schema-v2 run-report JSON when `--report` is provided and preserves the repro's exit code.
- `verify` checks the manifest, review notes, and an optional or required schema-v2 report. It is a deterministic artifact gate; it does not run a separate lint command.
- `review` runs `recon`, parallel `hunt`, adversarial `validate`, and `draft`. It writes resumable JSON artifacts under `.bdk-test/pipeline/` and cross-run feedback under `.bdk-test/feedback/`. Provider presets, including `grok`, are documented in [review.md](review.md).

Supported `<repo>` values are `bdk_wallet`, `bdk`, `bdk-tx`, and `bdk-cli`.

## Review base and resume behavior

Online review reads the PR's base branch and current base commit through `gh`, then computes the merge base of that commit and the selected PR head. If the base commit is not present locally, the CLI fetches the named base branch from the corresponding public BDK repository before calculating the merge base. It does not use `HEAD~1` as a guess.

Offline review must pass `--base-sha <commit>` and the commit must exist in the selected worktree. The CLI fails rather than guessing when GitHub metadata is disabled or unavailable. `--head-sha` can override the head commit; otherwise it defaults to the worktree's `HEAD`.

With `--resume`, cached stages are reused only when the cached PR target matches the current repository, PR, base, head, worktree, and repro directory. A changed target invalidates the prior stage cache.

## Output and side effects

All commands accept `--format text|json`. Relative `--report` paths resolve against the caller's working directory.

| Command | Main effect |
|---|---|
| `doctor` | Reads tool availability and configured paths. |
| `new` | Creates files in the requested repro directory. |
| `checkout` | Fetches a PR and creates or updates a detached worktree at the explicit/default destination. |
| `run` | Executes repro code, which may build binaries, start local services, or write local artifacts. It is not a sandbox. |
| `verify` | Reads repro metadata, notes, and run reports. |
| `review` | Runs configured external provider programs and writes local review artifacts. It never publishes a GitHub review. |

Only run code and provider CLIs you trust. Reviewers must inspect candidate comments before any manual GitHub publication; `bdk-test` never posts comments, approves, or requests changes.
