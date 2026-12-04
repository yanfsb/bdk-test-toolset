# Automation contract

`bdk-test-toolset` is an agent-neutral CLI. Humans, CI, and coding agents use
the same repro directory and commands. Human-readable text is the default;
structured output is opt-in.

## Repro metadata

`bdk-test new NNN [--target bdk_wallet|bdk|bdk-tx|bdk-cli] [--rust] [--crate NAME]`
creates `bdk-test.json`:

```json
{
  "schema_version": 1,
  "repository": "bdk_wallet",
  "pr_number": 500,
  "pr_url": "https://github.com/bitcoindevkit/bdk_wallet/pull/500",
  "wallet_name": "pr500",
  "ai_slop": "none"
}
```

Supported targets are `bdk_wallet`, `bdk`, `bdk-tx`, and `bdk-cli`. The optional
`ai_slop` field accepts `none`, `low`, `medium`, or `high`, is surfaced by
`inspect`, and is cross-checked by `verify` against `notes/pr-NNN-review.md`.

This file is versionable and must not contain credentials, descriptors, private
keys, RPC passwords, or machine-specific runtime state. Runtime state remains in
`state.env`; reports and logs belong under `.bdk-test/`.

## Explicit directories

Agents and CI should always pass an absolute repro directory:

```bash
bdk-test doctor --format json
bdk-test --repro-dir /path/to/bdk-pr500-repro inspect --format json
bdk-test --repro-dir /path/to/bdk-pr500-repro lint --strict --format json
bdk-test --repro-dir /path/to/bdk-pr500-repro run \
  --report /path/to/bdk-pr500-repro/.bdk-test/run.json
bdk-test --repro-dir /path/to/bdk-pr500-repro verify --require-run-report --format json
```

Relative `--report` and `--log` paths passed to `run` resolve against the
caller's working directory (not inside `--repro-dir`). The `$PWD` fallback
remains for interactive human use.

## Output and exit codes

- Default output is human-readable text.
- `doctor --format json` checks required and optional dependencies (`bash`,
  `awk`, `jq`, `git`, `cargo`, `bitcoind`, `bitcoin-cli`, `nigiri`, `docker`,
  etc.), configured vs. selected regtest backend (`bitcoind` or `nigiri`), and
  configured repo paths (`BDK_REPO`, `BDK_WALLET_REPO`, `BDK_TX_REPO`,
  `BDK_CLI_REPO`, `NIGIRI_DIR`). It does not start services. Returns exit code
  `0` when `ready: true`, non-zero when required dependencies or a regtest
  backend are missing.
- `inspect --format json` returns a schema-versioned object describing metadata,
  resolved paths, available dependencies, and warnings. It does not start
  services or read `state.env`.
- `lint --format json` returns the lint output, status, error/warning counts,
  and exit code.
- `verify [--require-run-report] --format json` runs the deterministic review
  gate: validates `bdk-test.json`, runs `lint --strict`, requires canonical
  `notes/pr-NNN-review.md` (with `AI slop:` and `## Code & style` sections) and
  `notes/pr-NNN-comments.md`, rejects stray root `notes.md`/`draft-comment.md`,
  and checks `.bdk-test/run.json` (schema v2, `status: "passed"`, `exit_code: 0`)
  when present or required.
- `run --report PATH` writes a **schema v2** run report containing:
  - `schema_version` (`2`), `command` (`"run"`), `repro_dir`, `status`,
    `exit_code`, `started_at`, `finished_at`, `duration_seconds`
  - `toolset_version`: toolset git tag/SHA
  - `backend`: regtest backend used (e.g. `bitcoind` or `nigiri`)
  - `argv`: command arguments passed to the run
  - `log_path`: path to the captured run log under `.bdk-test/` (when captured)
  - repo commit SHAs for the configured BDK repositories (`bdk`, `bdk_wallet`,
    `bdk-tx`, `bdk-cli`) at execution time
  The command preserves the repro's exit code.
- Exit code `0` means success. A non-zero exit code means the requested operation
  failed. The exact non-zero value from `run` is preserved when possible.
- Set `NO_COLOR=1` or `BDK_TEST_PLAIN=1` when consuming text output.

## Opt-in PR worktree checkout

When a workflow wants an isolated checkout of a PR without modifying any
existing user checkout, it may invoke the opt-in helper:

```bash
bdk-test checkout --repo bdk_wallet --pr 500 --worktree /tmp/wt-bdk-wallet-pr500
```

`bdk-test checkout` fetches the PR ref and creates a new detached git worktree
at `--worktree <path>`. It is strictly non-destructive: it never switches
branches, resets, cherry-picks, or mutates any existing user checkout.

## Effects and authorization

| Operation | Effect | Recommended automation policy |
|---|---|---|
| `version` | read-only | allow |
| `doctor` | read-only environment & backend check | allow |
| `inspect` | read-only | allow |
| `lint` | read-only | allow |
| `verify` | read-only review gate | allow |
| `new` | creates repro files | explicit scope/approval |
| `checkout` | creates detached git worktree at an explicit path (non-destructive) | explicit scope/approval |
| `run` | may build, start regtest backend (`bitcoind` or Docker/Nigiri), write state & reports | explicit phase approval |
| `clean` | stops regtest backend services | explicit approval |
| `clean --purge` | deletes runtime data and state | human-only by default |

The toolset never mutates user checkouts (no branch switches, resets, or
cherry-picks in existing working trees) and never posts to GitHub. GitHub
publication always remains a human action.

## Collaboration modes

- **Human writable:** edit `repro.sh` and run the CLI directly.
- **AI assisted:** the agent proposes file changes and commands; a person
  approves each mutation or validation phase.
- **AI handled:** the user authorizes a bounded phase and repro directory; the
  agent may complete that phase inside the scope. GitHub writes and purge remain
  excluded.
