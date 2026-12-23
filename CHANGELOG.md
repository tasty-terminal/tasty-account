# Changelog

One section per release tag. Each section has three parts: "Document" lists changes to the settings document format and the sections, "Envelope" lists changes to the encryption envelope, and "API" lists changes to the public API of the crates and the bindings, and the Hub API. The rules are in [Versions and compatibility](docs/spec/versioning.md).

All crates share one workspace version and are not published to crates.io. Consumers depend on them through git with `rev` pinned to the commit of a tag.

## Unreleased

This is the specification only. The crates are empty and export nothing yet.

### Document

- Specification of the settings document: format `tasty-settings` version 1, every section at schema 1, and the list of shortcut actions.

### Envelope

- Specification of the save slot envelope (version 1) and of the account key state (version 1).

### API

- Specification of the Hub API the apps call: app login, save slots and connected apps.
- Empty crates `tasty-account-doc`, `tasty-account-envelope`, `tasty-account-hub` and `tasty-account-ffi`.
