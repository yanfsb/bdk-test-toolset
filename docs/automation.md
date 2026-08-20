# Automation contract

`bdk-test-toolset` is an agent-neutral CLI. Humans, CI, and coding agents use
the same repro directory and commands. Human-readable text is the default;
structured output is opt-in.

## Repro metadata

`bdk-test new NNN` creates `bdk-test.json`:

```json
{
  "schema_version": 1,
  "repository": "bdk_wallet",
  "pr_number": 500,
  "pr_url": "https://github.com/bitcoindevkit/bdk_wallet/pull/500",
  "wallet_name": "pr500"
}
```

This file is versionable and must not contain credentials, descriptors, private
keys, RPC passwords, or machine-specific runtime state. Runtime state remains in
`state.env`; reports and logs belong under `.bdk-test/`.

## Explicit directories

Agents and CI should always pass an absolute repro directory:

```bash
bdk-test --repro-dir /path/to/bdk-pr500-repro inspect --format json
bdk-test --repro-dir /path/to/bdk-pr500-repro lint --format json
bdk-test --repro-dir /path/to/bdk-pr500-repro run \
  --report /path/to/bdk-pr500-repro/.bdk-test/run.json
```

The `$PWD` fallback remains for interactive human use.

## Output and exit codes

- Default output is human-readable text.
- `inspect --format json` returns a schema-versioned object describing metadata,
  resolved paths, available dependencies, and warnings. It does not start
  services or read `state.env`.
- `lint --format json` returns the lint output, status, and exit code.
- `run --report PATH` writes status, exit code, timestamps, duration, and repro
  directory. The command preserves the repro's exit code.
- Exit code `0` means success. A non-zero exit code means the requested operation
  failed. The exact non-zero value from `run` is preserved when possible.
- Set `NO_COLOR=1` or `BDK_TEST_PLAIN=1` when consuming text output.

## Effects and authorization

| Operation | Effect | Recommended automation policy |
|---|---|---|
| `version` | read-only | allow |
| `inspect` | read-only | allow |
| `lint` | read-only | allow |
| `new` | creates repro files | explicit scope/approval |
| `run` | may build, start Docker/Nigiri, write state | explicit phase approval |
| `clean` | stops services | explicit approval |
| `clean --purge` | deletes runtime data and state | human-only by default |

The toolset never fetches PRs, creates branches, cherry-picks commits, or posts
to GitHub. Those concerns belong to the surrounding workflow.

## Collaboration modes

- **Human writable:** edit `repro.sh` and run the CLI directly.
- **AI assisted:** the agent proposes file changes and commands; a person
  approves each mutation or validation phase.
- **AI handled:** the user authorizes a bounded phase and repro directory; the
  agent may complete that phase inside the scope. GitHub writes and purge remain
  excluded.
