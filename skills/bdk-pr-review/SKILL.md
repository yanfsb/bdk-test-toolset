---
name: bdk-pr-review
description: Review, reproduce, and validate Bitcoin Dev Kit PRs using bdk-test-toolset. Use for bdk, bdk_wallet, bdk-tx, or bdk-cli PRs, bug reproductions, regtest validation, and review handoff. Supports human-written, AI-assisted, and AI-handled workflows.
metadata:
  workflow: code-review
  audience: bdk-contributors
  toolset: bdk-test-toolset
---

# BDK PR review

This skill is toolset-neutral. It can be loaded by Pi, OpenCode, CI helpers, or a
human using it as documentation. The toolset CLI remains the execution boundary:
call `bdk-test` as a subprocess and do not source `lib.sh` into the agent process.

## Safety and ownership

Never post comments, approve, request changes, merge, or otherwise act as the
reviewer on GitHub. The user publishes the final review.

Never run `clean --purge` automatically. It deletes `.data/` and `state.env`.
Never mutate existing user checkouts (no resets, branch switches, or
cherry-picks in dirty checkouts without explicit approval). When an isolated PR
checkout is needed, prefer the opt-in non-destructive `bdk-test checkout`
worktree helper (with approval) over touching the user's primary checkout.

Keep these artifacts separate:

- `notes/pr-NNN-review.md`: internal questions, evidence, findings, and tracing.
- `notes/pr-NNN-comments.md`: only candidate text for the user to edit and publish.
- `bdk-test.json`: versioned, non-secret repro metadata.
- `.bdk-test/`: runtime reports (`run.json`) and logs; do not put secrets here.
- `state.env`: runtime state; never copy it into review prose or comments.

## Collaboration modes

### Human writable

The person edits `repro.sh`, runs the CLI, and decides what to publish. The skill
acts as reference material.

### AI assisted

The agent may inspect, propose edits, and propose commands. Ask before creating
files, creating a PR worktree, starting a regtest backend (`bitcoind` or
Docker/Nigiri), running a repro, or changing Git state. The user approves each
validation phase.

### AI handled

The user authorizes a bounded phase, target repository, and repro directory. The
agent may create or edit repro artifacts and run the toolset inside that scope.
The authorization does not include GitHub writes, destructive purge, or mutating
existing user checkouts. End with a human-readable handoff.

## Phase 1: understand

1. Identify the target repository: `bdk_wallet`, `bdk`, `bdk-tx`, or `bdk-cli`.
2. Read the PR metadata, diff, linked issue, base, head, and CI state using
   read-only GitHub commands or web research when needed.
3. Check environment readiness and inspect the existing repro without changing
   anything:

   ```bash
   bdk-test doctor --format json
   bdk-test --repro-dir /absolute/path inspect --format json
   bdk-test --repro-dir /absolute/path lint --format json
   ```

4. Formulate falsifiable review questions.
5. Populate `notes/pr-NNN-review.md` with identification, questions, and diff
   summary.

If the repro lacks `bdk-test.json`, do not infer target or PR metadata silently;
report the missing manifest and ask whether to add one.

## Phase 2: create or validate a repro

Create a repro only after the selected mode permits file creation:

```bash
bdk-test new NNN --target bdk_wallet
bdk-test new NNN --target bdk --rust --crate bdk_chain
bdk-test new NNN --target bdk-tx --rust
bdk-test new NNN --target bdk-cli
```

The canonical directory is `bdk-prNNN-repro` and the canonical wallet name is
`prNNN`. Existing directories can always be selected explicitly with
`--repro-dir`.

If an isolated PR worktree is approved, use the non-destructive checkout helper
instead of mutating the user's primary checkout:

```bash
bdk-test checkout --repo <repo> --pr <N> --worktree /path/to/worktree
```

Before running a repro, show the intended command and scope:

```bash
bdk-test --repro-dir /absolute/path run \
  --report /absolute/path/.bdk-test/run.json
```

`run --report` writes a schema v2 report capturing status, exit code, timing,
repo SHAs, backend (`bitcoind` or `nigiri`), `toolset_version`, `argv`, and
`log_path`. Reference `.bdk-test/run.json` and the backend used in
`notes/pr-NNN-review.md`.

Run unit or focused checks first, then the complete relevant suite, then the
regtest repro. Record commands, exit codes, relevant transaction IDs, fees,
sequences, mempool state, and limitations in `notes/pr-NNN-review.md`.

Use the existing toolset patterns:

- Fee bump/RBF: bash, mempool assertions, fee comparison.
- Coin selection/TRUC: Rust when wallet internals matter (`--target bdk_wallet --rust` or `--target bdk-tx --rust`).
- Descriptors: bash wallet initialization and balance assertions.
- Sync/RPC/Chain: Rust emitter/sync checks (`--target bdk --rust --crate <crate>`).
- CLI arguments: `--target bdk-cli` in `source` mode (with an explicit patch if needed).

The toolset never mutates user checkouts. Verify checkout or worktree state
before running tests and keep any worktree preparation explicit.

## Phase 3: analyze

Review the submitted code independently of the repro result. Check:

- invariants and error propagation;
- transaction version, sequence, fee, and mempool behavior;
- wallet graph and sync semantics;
- API compatibility and feature flags;
- relevant Bitcoin specifications and Core policy;
- whether a limitation predates the PR.

Use the host review system's typed finding format when available. Findings need an
exact file/line, severity, evidence, and conclusion. Separate observed evidence
from hypotheses.

## Phase 4: draft comments

Write only candidate comments to `notes/pr-NNN-comments.md`. Use direct,
engineer-to-engineer language. Include:

- recommendation and rationale;
- general review comment;
- inline comments with file and head line;
- follow-up validation after rebase.

Do not include internal tracing, unsupported claims, placeholders, or a claim that
the agent posted anything.

## Phase 5: handoff

Report:

- paths to the review, comments, and `.bdk-test/run.json` artifacts;
- tests and repro commands actually run;
- findings and residual uncertainty;
- local branch/worktree state;
- regtest backend state (`bitcoind` or Docker/Nigiri);
- the action the user may choose on GitHub.

Leave the publication links under `## Handoff / publicação` in
`notes/pr-NNN-review.md` blank for the human reviewer. The workflow ends at
handoff; the user reviews, edits, and publishes.

## Toolset contract

The CLI defaults to human-readable output. Agents and CI may use:

```bash
bdk-test doctor --format json
bdk-test --repro-dir PATH inspect --format json
bdk-test --repro-dir PATH lint --format json
bdk-test --repro-dir PATH run --report PATH/.bdk-test/run.json
bdk-test checkout --repo <repo> --pr <N> --worktree <path>
NO_COLOR=1 bdk-test --repro-dir PATH status
```

`bdk-test.json` contains only non-secret metadata. Never read or expose
`state.env` as part of a review summary.
