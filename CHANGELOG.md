# Changelog

One section per release tag. Each section has three parts: "Document" lists changes to the settings document format and the sections, "Envelope" lists changes to the encryption envelope, and "API" lists changes to the public API of the crates and the bindings, and the Hub API. The rules are in [Versions and compatibility](docs/spec/versioning.md).

All crates share one workspace version and are not published to crates.io. Consumers depend on them through git with `rev` pinned to the commit of a tag.

## Unreleased

This is the specification, the document crate and the envelope crate. The other crates are empty and export nothing yet.

### Document

- Specification of the settings document: format `tasty-settings` version 1, every section at schema 1, and the list of shortcut actions.

### Envelope

- Specification of the save slot envelope (version 1) and of the account key state (version 1).

### API

- Specification of the Hub API the apps call: app login, save slots and connected apps.
- `tasty-account-doc` reads, creates and overwrites settings documents, checks and normalizes every section, and holds the action registry.
- `tasty-account-envelope`: sealing and opening save slots, the data key with its password and recovery key locks, the account key state and its changes, the checks against a device record, and test vectors.
- Empty crates `tasty-account-hub` and `tasty-account-ffi`.
