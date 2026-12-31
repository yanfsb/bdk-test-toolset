---
name: bdk-pr-review
description: Review, reproduce, and validate Bitcoin Dev Kit PRs using bdk-test-toolset. Use for bdk, bdk_wallet, bdk-tx, or bdk-cli PRs, bug reproductions, regtest validation, and review handoff. Supports human-written, AI-assisted, and AI-handled workflows.
metadata:
  workflow: code-review
  audience: bdk-contributors
  toolset: bdk-test-toolset
---

# BDK PR review

This skill is toolset-neutral. Call the Rust `bdk-test` binary as a subprocess as
the execution boundary.

## Safety and ownership

Never post comments, approve, request changes, merge, or otherwise act as the
reviewer on GitHub. The human reviewer edits and publishes the final review.

Never mutate existing user checkouts (no resets, branch switches, or
cherry-picks in dirty checkouts without explicit approval). Always use
`bdk-test checkout <repo> <pr>` to fetch `pull/<pr>/head` into a detached
worktree.

Keep these artifacts separate inside `reviews/<repo>-pr<N>/`:

- `notes/pr-<N>-review.md`: internal questions, evidence, findings, and tracing.
- `notes/pr-<N>-comments.md`: only candidate text for the human to edit and publish.
- `bdk-test.json`: versioned, non-secret repro metadata.
- `.bdk-test/`: runtime reports (`run.json`), pipeline artifacts (`pipeline/`), and cross-run feedback (`feedback/`), all gitignored.

## Phase 1: understand & scaffold

1. Identify the target repository: `bdk_wallet`, `bdk`, `bdk-tx`, or `bdk-cli`.
2. Read the PR metadata, PR description (especially author notes/questions),
   full diff, linked issue, base/head SHAs, existing review comments, and CI state
   using read-only GitHub commands.
3. Check environment readiness:

   ```bash
   bdk-test doctor --format json
   ```

   **Fail-fast rule:** if `bdk-test` is missing, not executable, or `bdk-test doctor`
   fails on a required dependency, stop and report the blocker instead of
   improvising an alternate layout or root-level `notes.md` / `draft-comment.md`.

4. Scaffold the repro directory and isolate the PR head in a detached worktree:

   ```bash
   bdk-test new <repo> <N>
   bdk-test --repro-dir reviews/<repo>-pr<N> checkout <repo> <N>
   ```

## Phase 2: automated multi-agent review or manual analysis

### Option A: Staged multi-agent pipeline (`bdk-test review`)

When a supported CLI provider (`codex-daybreak`, `codex`, `claude`, `opencode`,
`cursor-agent`, `grok`, or a custom `--provider-config`) is available:

```bash
bdk-test --repro-dir reviews/<repo>-pr<N> \
  review <repo> <N> \
  --provider codex-daybreak \
  --worktree reviews/<repo>-pr<N>/.worktrees/<repo>-pr<N> \
  --format json
```

Pass `--resume` to continue from matching cached stages under `.bdk-test/pipeline/`;
changed base/head/worktree targets invalidate the cache. Online review reads the PR's
base branch and commit from GitHub and calculates the merge base with the selected
head. For offline review, pass `--base-sha <commit>` (available in the worktree) along
with `--offline`; the CLI will not guess a base. Always audit generated findings and
comments against the actual diff before handoff.

### Option B: Direct review (without external sub-CLI)

Inspect the diff and codebase directly across three angles:

1. **Behavioral & safety (`repro`)**: invariants, fee/weight math, RBF/TRUC/mempool
   policy, wallet graph/sync semantics, and whether any defect predates the PR.
2. **Rust idioms & BDK conventions (`static-idioms`)**:
   - Check sibling patterns across the crate (grep similar functions/handlers/error
     types) before suggesting changes.
   - Check `error.rs` idioms: `#[non_exhaustive]`, `thiserror` / `Display` phrasing,
     propagating with `?`, avoiding production `.unwrap()`/`.expect()`.
   - Check public API visibility, rustdoc intra-doc links (`[`Type`]`), `# Errors`
     sections, and `no_std` / optional feature gating.
3. **Test-suite gaps (`test-gaps`)**:
   - Verify the PR's new/modified tests actually exercise the claimed bug (would fail
     if the fix is reverted) and cover boundary/edge cases.
   - Flag non-deterministic sleeps (`thread::sleep`) where deterministic hooks or
     assertions can be used.

## Phase 3: run repro & record evidence

Run focused unit/integration tests in the worktree first, then execute the repro
through the CLI so a schema v2 `run.json` is recorded:

```bash
bdk-test --repro-dir reviews/<repo>-pr<N> \
  run --report reviews/<repo>-pr<N>/.bdk-test/run.json --format json
```

`bdk-test run` executes `rust-repro/Cargo.toml` via `cargo test` (or falls back to a
legacy `repro.sh` if present). The template from `bdk-test new` contains a deliberately
failing TODO test; replace it with a PR-specific regression test before relying on a
successful run.

## Phase 4: notes & candidate comments

### `notes/pr-<N>-review.md`
Must include:
- Full GitHub PR URL (never bare `#N`), base/head SHAs, and tested commands/results.
- `## Code & style (BDK conventions)` with concrete observations.
- `AI slop: none | low | medium | high` with observable evidence under `## AI-slop signal` (and matching `"ai_slop"` in `bdk-test.json`).
  - Never accuse anyone of using AI in upstream GitHub comments; translate observations into concrete technical feedback.

### `notes/pr-<N>-comments.md`
Write direct, natural engineer-to-engineer prose (2-5 plain sentences for a general
comment, no LLM checklist filler):
- Anchor inline comments with exact `file` and `start-end` line ranges verified against the PR head.
- Use GitHub ```` ```suggestion ```` fences **only** for literal drop-in code patches matching the anchored line range — never put English prose inside a suggestion block.
- Do not restate what CI already proves, and do not repeat points already raised in the PR thread unless adding new evidence.
- **Verdict calibration**:
  - `Request changes` only for real bugs, regressions, API/safety breaks, or missing core behavior introduced by the diff.
  - `tACK` or `Comment` with non-blocking nits for doc clarifications, code/style suggestions, test improvements, and pre-existing follow-ups outside the PR scope.

## Phase 5: mandatory exit gate & handoff

Before finishing, ensure `verify` exits `0`:

```bash
bdk-test --repro-dir reviews/<repo>-pr<N> \
  verify --require-run-report --format json
```

Report paths to `notes/pr-<N>-review.md`, `notes/pr-<N>-comments.md`, and
`.bdk-test/run.json`, along with the `verify` result, `AI slop` rating, executed
commands, and recommended GitHub action. The workflow ends at handoff.
