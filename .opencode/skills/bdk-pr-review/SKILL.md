---
name: bdk-pr-review
description: Use ONLY when reviewing a BDK (Bitcoin Dev Kit) PR, reproducing a BDK bug, or verifying a BDK fix. Covers 5 phases: understanding the PR, creating repro tests with bdk-test-toolset, analyzing approach/correctness, preparing GitHub-ready comments, and handoff. Triggered by "review this PR", "bdk PR", "test this change", "reproduce bug", "verify fix". Can be invoked at any phase — if existing artifacts (repro.sh, review.md) are already present, skip to the next needed phase.
metadata:
  workflow: code-review
  audience: bdk-contributors
---

# BDK PR Review

## CRITICAL: Non-impersonation rule

**NEVER post comments to GitHub. NEVER act as the user. NEVER impersonate the user.**

This agent prepares review artifacts. The user is the only person who reviews, approves, and posts. The agent's job ends when the files are ready for the user to inspect, edit, and publish.

- ❌ Posting comments, reviews, or any content to GitHub
- ❌ Using "I" as if the agent is the reviewer
- ❌ Implying the agent reviewed the code
- ❌ Taking any action on the GitHub PR page (approve, request changes, merge)

The agent may:
- ✅ Create and populate `notes/pr-NNN-review.md` (internal tracing)
- ✅ Create and populate `notes/pr-NNN-comments.md` (draft comments for the user)
- ✅ Run repro tests and document results
- ✅ Analyze the diff and produce findings

**The user always does the publishing.** Phase 5 is "Handoff," not "Publish."

---

## Artifacts this workflow produces

Every review creates these files inside the repro directory:

```
bdk-prNNN-repro/notes/
├── pr-NNN-review.md       # Internal tracing: questions, findings, analysis, evidence
└── pr-NNN-comments.md     # Draft comments for user review — human voice, no AI slop
```

Plus the repro test script itself:

```
bdk-prNNN-repro/
├── repro.sh               # Test logic (via `bdk-test new NNN`)
├── patches/               # Optional bdk-cli patches
└── state.env              # Runtime state (gitignored)
```

**Rule:** `pr-NNN-review.md` contains analysis and context. `pr-NNN-comments.md` contains ONLY draft comments for the user to review, edit, and publish. Never mix the two. The agent never posts.

---

## Workflow — 5 phases

Each phase can be invoked independently. The agent determines which phase(s) to execute based on what the user asked and what artifacts already exist.

### Phase 1 — Understand the PR

**Goal:** Read the PR and create the review skeleton.

**Steps:**

1. Read the PR page, diff, linked issue, description, labels, milestone.
2. Note the author's branch name, the commit being reviewed, the base branch.
3. Formulate 4-7 specific review questions that the rest of the workflow will answer. Questions should be falsifiable: "Does this preserve X invariant?" not "Is this good?".
4. Create `notes/pr-NNN-review.md` using the template structure (see Template section below). Populate these sections:
   - Identificação (PR link, issue, branch, commit, milestone, labels)
   - Perguntas da review
   - Resumo do diff (files changed, insertions/deletions, nature of change)

**Output:** `notes/pr-NNN-review.md` with Identification, Questions, and Diff Summary filled in.

**Convention:** Use Portuguese for internal tracing (review.md) since this is your personal working document. Comments file can be in English (the PR's language).

### Phase 2 — Reproduce and Validate

**Goal:** Prove the behavior empirically — either the bug exists (pre-fix) or the fix works (post-fix).

**Steps:**

1. **Scaffold the repro** — if `repro.sh` doesn't exist:
   ```bash
   cd ~/www/btc
   ./bdk-test-toolset/bdk-test new NNN
   ```
   If you need Rust-level testing:
   ```bash
   ./bdk-test-toolset/bdk-test new NNN --rust
   ```

2. **Set up branches:**
   ```bash
   cd ../bdk_wallet
   # Create review branch from upstream/master
   git checkout -b review/prNNN-on-master upstream/master
   # Apply the PR's commit(s)
   git fetch origin pull/NNN/head:pr-NNN-head
   git cherry-pick <commit>   # or git merge pr-NNN-head
   ```
   If bdk-cli needs adaptation (e.g., exposing a new flag), create a review branch there too:
   ```bash
   cd ../bdk-cli
   git checkout -b review/prNNN-regtest
   ```

3. **Write `repro.sh`:**

   ```bash
   #!/usr/bin/env bash
   set -euo pipefail
   TOOLSET="${BDK_TOOLSET_DIR:-$(dirname "$0")/../bdk-test-toolset}"
   source "$TOOLSET/lib.sh"

   WALLET_NAME="prNNN"         # Always use prNNN format
   BDK_CLI_MODE="source"       # source | release | binary

   run_test() {
       nigiri_up
       bdk_cli_ensure

       # Apply patch if needed:
       # bdk_cli_build_source --patch patches/my-patch.patch

       bdk_wallet_init
       bdk_wallet_fund 1

       # --- PR-specific assertions ---
       # Demonstrate the bug or verify the fix here.

       done_test "PR #NNN: [result]"
   }
   run_test
   ```

   **Test strategy by PR type:**
   - Fee bump / RBF → bash. Use `bdk_cli [...] bump_fee`, `assert_mempool_missing`, `assert_mempool_has`
   - Coin selection (TRUC/v3) → prefer Rust with `RegtestHarness`. Assert `InsufficientFunds` or `TrucSizeExceeded`
   - Descriptor changes → bash. Use `bdk_wallet_init` then `bdk_cli` operations with the new descriptor variant
   - Sync/RPC changes → Rust. Use `Emitter` + `sync_wallet` to verify sync state
   - CLI-only changes → bash with `--patch` and `bdk_cli_build_source`

4. **Run and iterate:**
   ```bash
   bdk-test run       # Run repro.sh
   BDK_TEST_DEBUG=1 bdk-test run   # Verbose
   ```

5. **Document in review.md** — populate "Validação executada" with three levels:
   - **Unitário:** `cargo test --test <file> <test_name>` on the submitted head
   - **Suite completa:** Full test suite on the locally integrated merge with master
   - **Regtest:** End-to-end results from repro.sh (txids, fees, sequences, mempool state)

**Output:** Working `repro.sh` + "Validação executada" section in review.md populated.

### Phase 3 — Analyze Approach and Correctness

**Goal:** Understand whether the PR solves the problem at the right level, maintains invariants, and aligns with specs.

**Steps — fill these sections in review.md:**

1. **Findings** — each finding gets:
   - Severity: `blocking` (must fix before merge) / `média` / `baixa` / `informativa`
   - Exact reference: `src/wallet/mod.rs:1558` (line in the PR's head)
   - Evidence: test output, code snippet, or spec quote
   - Conclusion: what should happen

2. **Avaliação do approach** — does the PR solve the issue at the right level? Is the abstraction boundary correct? Does it push policy decisions to the right layer (library vs node)?

3. **Corretude do fluxo** — walk through the execution paths:
   - Input selection, coin selection, fee calculation
   - Sequence values, version signaling, conflict detection
   - Descendant handling, error propagation

4. **Specs e policy** — relevant BIPs, Bitcoin Core release notes, mempool policy docs. Check if the change aligns with or conflicts with these. Cite specific BIP numbers and Core versions.

5. **Limitações preexistentes** — what was already limited before this PR and is not introduced by it. This prevents false findings.

6. **Conclusão interna** — aggregate verdict:
   - Concept ACK / tACK / Code ACK
   - What's blocking? (rebase needed, CI failures, missing tests)
   - Recommendation: Comment, Request Changes, or Approve

**Output:** review.md fully populated.

### Phase 4 — Prepare Comments

**Goal:** Produce human-sounding, ready-to-paste draft comments. **Never post them.** The user reviews, edits, and publishes.

**Steps:**

1. Create/populate `notes/pr-NNN-comments.md`.

2. Structure:
   - **Review recommendation** (action + rationale)
   - **General review comment** — the main review body
   - **Inline comments** — one per finding, each with: file, line number (in PR head), severity, text
   - **Follow-up** — what to do after author responds/rebases

3. **Anti-slop rules — NEVER use:**
   - "I hope this helps!" / "Great work!" / "Let me know what you think"
   - "This is a great PR" / "Thanks for the contribution" / "Nice catch!"
   - "This looks good overall" / "LGTM!" / "Awesome!"
   - Emojis, markdown headers with ##, decorative formatting
   - Explaining the obvious ("this test tests the thing it's testing")
   - Corporate-speak: "align", "leverage", "delve into", "surface"
   - Hedge words: "might want to consider", "perhaps", "just a thought", "I wonder if"

4. **ALWAYS do:**
   - Short sentences. "Concept ACK." is a complete, valid comment.
   - Code snippets that are minimal, correct, and match the PR's style
   - Exact line references: `The guard at L242 skips the check when...`
   - Direct, engineer-to-engineer tone. Colleague reviewing colleague.
   - If unsure whether something sounds like slop: read it aloud. If you wouldn't say it to a coworker at a whiteboard, cut it.

5. **Comment format examples:**

   Good:
   ```
   Concept ACK.

   Removing the sequence check makes sense. `build_fee_bump` constructs the replacement;
   acceptance depends on the node's mempool policy.

   Could you rebase onto current master? The PR branch predates the migration in #455.
   ```

   Bad:
   ```
   Great work on this PR! I really like the approach here. ✨

   I was wondering if you might want to consider rebasing onto the current master branch,
   as there have been some changes that could potentially affect this PR. Just a thought!

   Let me know what you think! 😊
   ```

**Output:** `notes/pr-NNN-comments.md` populated with draft comment text. Ready for the user to review, edit, and publish. No placeholders, no notes-to-self — everything in this file is a candidate for posting once the user approves it.

### Phase 5 — Handoff and Track

**Goal:** Prepare a clean handoff for the user to review and publish.

**Steps:**
1. Ensure `notes/pr-NNN-comments.md` is complete, polished, and free of placeholders. The user will copy-paste from this file.
2. Ensure `notes/pr-NNN-review.md` is complete with all evidence, findings, and analysis.
3. Provide a summary to the user:
   - Which files are ready for review (`notes/pr-NNN-review.md`, `notes/pr-NNN-comments.md`)
   - The recommended GitHub action (Comment vs Approve) and rationale
   - Any blockers that should prevent publishing (missing evidence, untested claims)
4. Do NOT post anything. The user decides when and what to publish.
5. Document "Estado local após a revisão" in review.md:
   - Which branches exist locally and their state (clean/dirty)
   - Any uncommitted changes in bdk-cli or bdk_wallet
   - Docker/Nigiri state (containers left running? data preserved?)
   - Any uncommitted changes in bdk-cli or bdk_wallet
   - Docker/Nigiri state (containers left running? data preserved?)

---

## Conventions

- **Wallet name:** always `WALLET_NAME="prNNN"` (the PR number, not a descriptive name)
- **Toolset path:** `"${BDK_TOOLSET_DIR:-$(dirname "$0")/../bdk-test-toolset}"` — toolset is sibling to the repro directory
- **bdk_wallet path:** `../bdk_wallet` relative to repro. Configurable via `BDK_WALLET_REPO` env or toolset `config` file.
- **bdk-cli branch naming:** `review/prNNN-regtest` for bdk-cli adaptation branches
- **bdk_wallet branch naming:** `review/prNNN-on-master` for locally integrated review branches
- **State between steps:** `save_state KEY value` → `load_state KEY` / `require_state KEY`
- **Nigiri:** never use `nigiri push` in mempool-sensitive tests (it mines a block). Use `nigiri_mine N` instead when blocks are needed explicitly.
- **Patch files:** store in `patches/` directory. Name descriptively: `enable-rbf-false.patch`, `expose-v3-flag.patch`.
- **Debugging:** `BDK_TEST_DEBUG=1 bdk-test run` enables `set -x` for verbose output.

## Template for `pr-NNN-review.md`

```markdown
# Review tracing — bdk_wallet PR #NNN

Documento interno. Análise e contexto aqui. Comentários prontos em `pr-NNN-comments.md`.

## Identificação

- PR: https://github.com/bitcoindevkit/bdk_wallet/pull/NNN
- Issue: ...
- Branch do autor: ...
- Commit revisado: ...
- Base original: ...
- `master` usado na integração: ...
- Commit local integrado: ...
- Milestone: ...
- Labels: ...
- Resultado: ...

## Perguntas da review

1. ...
2. ...
3. ...

## Resumo do diff

...

## Findings

### F1. [Título descritivo]

**Severidade:** blocking | média | baixa | informativa
**Referência:** `src/arquivo.rs:linha`

...

## Avaliação do approach

...

## Corretude do fluxo

### Conflito direto
...

### Sequences
...

### Fees
...

## Specs e policy

### [BIP ou doc relevante]
...

### Bitcoin Core
...

## Limitações preexistentes

...

## Validação executada

### Unitário (head submetido)
...

### Integração local sobre master
...

### Regtest com bdk-cli e Nigiri
...

## Handoff / publicação

(Preencher após publicar no GitHub — links dos comentários postados)

- Review geral:
- Inline:

## Estado local após a revisão

### bdk_wallet
- Branch: ...
- Estado: ...

### bdk-cli
- Branch: ...
- Mudanças locais: ...

### Docker/Nigiri
...

## Conclusão interna

...
```

---

## Quick reference — common test patterns

| PR type | Tool | Key functions to use |
|---|---|---|
| Fee bump / RBF | bash | `bump_fee`, `assert_mempool_missing`, `assert_mempool_has`, `assert_gt` (fee comparison) |
| Coin selection | Rust | `RegtestHarness`, assert `InsufficientFunds` or `CoinSelection` error |
| TRUC / v3 | either | `create_tx --version 3`, `assert_tx_version(tx, 3)`, `TrucSizeExceeded` |
| Descriptors | bash | `bdk_wallet_init` (override `DESCRIPTOR`), `full_scan`, balance assertions |
| Sync / RPC | Rust | `Emitter`, `sync_wallet`, `txgraph_check` for partial node detection |
| CLI args | bash | `bdk_cli_build_source --patch`, assert help text contains new flag |
| Breaking changes | both | `release` mode to demo bug, `source` mode to verify fix |
