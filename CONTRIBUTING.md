# Contributing

Use the same commands locally and in CI:

```bash
shellcheck -x lib.sh bdk-test
bash tests/test_lib.sh
bash tests/test_cli.sh
```

`bdk-test run` executes repro code directly and is not a sandbox. Test untrusted
repros in a disposable environment. Source builds require clean checkouts and
must not modify them. Keep runtime secrets out of versioned files.
