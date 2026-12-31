# Staged review providers

`bdk-test review` runs the engine pipeline (`recon` -> `hunt` -> `validate` -> `draft`). The engine stays the orchestrator. A provider is a local CLI the engine invokes for hunt and validate. `recon` and `draft` do not call a model.

```bash
bdk-test --repro-dir reviews/bdk_wallet-pr611 \
  review bdk_wallet 611 \
  --provider grok \
  --worktree reviews/bdk_wallet-pr611/.worktrees/bdk_wallet-pr611
```

Built-in presets: `claude`, `opencode`, `codex`, `codex-daybreak`, `cursor-agent`, `grok`, and `mock`. Custom providers go in a TOML file passed with `--provider-config`.

## Grok preset

The `grok` preset runs the Grok Build CLI in headless print mode:

```text
grok --no-auto-update --output-format plain \
  --permission-mode dontAsk --allow Read --allow Grep \
  --sandbox read-only -p <prompt>
```

The prompt is passed as the `-p` argument. Headless Grok does not take the review prompt from stdin. `--output-format plain` prints the assistant text, which the engine already parses for a fenced JSON block. `--output-format json` wraps that text in an envelope the engine does not unwrap.

`--permission-mode dontAsk` denies any tool that is not explicitly allowed. The preset allows `Read` and `Grep` so hunters can inspect the worktree. `--sandbox read-only` is the documented review profile: writes are limited to `~/.grok/` and temp. `--sandbox strict` still allows writes in the current working directory, which is the shared worktree.

`recon` model keys are accepted in config for completeness. Those stages do not invoke the provider today.

## Per-role models

Set a default `model` and optional per-role overrides. Unset hunter roles fall back to `models.hunt`, then `model`, then the CLI default. Existing provider files that omit these fields keep working.

```toml
[providers.grok]
command = "grok"
args = [
  "--no-auto-update",
  "--output-format", "plain",
  "--permission-mode", "dontAsk",
  "--allow", "Read",
  "--allow", "Grep",
  "--sandbox", "read-only",
  "-p", "{prompt}",
]
model = "grok-4.6"

[providers.grok.models]
hunt_repro = "grok-4.6"
hunt_static_idioms = "grok-4.6"
hunt_test_gaps = "grok-4.6"
validate = "grok-4.6"
```

```bash
bdk-test --repro-dir reviews/bdk_wallet-pr611 \
  review bdk_wallet 611 \
  --provider grok \
  --provider-config providers.toml \
  --worktree reviews/bdk_wallet-pr611/.worktrees/bdk_wallet-pr611
```

A configured model is passed as `--model <id>`.

## Authentication

On a headless host, sign in with a refreshable device-code session:

```bash
grok login --device-auth
```

For CI and ephemeral machines, set an API key instead:

```bash
export XAI_API_KEY="xai-..."
```

API-key billing may differ from a subscription session. Check the account that owns the key or login before running reviews.
