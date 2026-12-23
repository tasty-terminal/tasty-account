# tasty-account

Account and settings sharing for [Tasty](https://github.com/tasty-terminal/tasty): one TOML settings document shared by the desktop app and Tasty Android, an optional encryption envelope locked by a sharing password and a recovery key, and a client for the save slots of a Tasty Hub account.

The desktop app uses the crates through git dependencies. Tasty Android uses them through UniFFI bindings. This repository does not depend on either app.

Status: under construction.

## Specification

See the [specification](docs/spec/index.md) (in Korean): the settings document, the sections each platform exports, the encryption envelope, and the Hub API the apps call.

## Development

After cloning, run once:

```bash
bash scripts/dev-setup.sh
```

It points `core.hooksPath` at `.githooks`, so commits, merges and pushes run the checks, and prepares shellcheck and the cargo dependencies. All checks go through one entry point:

```bash
bash scripts/check.sh          # fmt, shellcheck, no-app-deps, clippy, test
bash scripts/check.sh help     # every step
```

- [Branches](docs/dev-guide/branching.md): git-flow with `develop`, `release`, and `main`, as in Tasty
- [Git hooks](docs/dev-guide/git-hooks.md)
- [CI](docs/dev-guide/ci.md)

## License

MIT. See [LICENSE](LICENSE).
