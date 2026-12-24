# Changelog

One section per release tag. Each section has three parts: "Document" lists changes to the settings document format and the sections, "Envelope" lists changes to the encryption envelope, and "API" lists changes to the public API of the crates and the bindings, and the Hub API. The rules are in [Versions and compatibility](docs/spec/versioning.md).

All crates share one workspace version and are not published to crates.io. Consumers depend on them through git with `rev` pinned to the commit of a tag.

## Unreleased

This is the specification, the document crate, the envelope crate, the Hub client and the bindings for Android.

### Document

- Specification of the settings document: format `tasty-settings` version 1, every section at schema 1, and the list of shortcut actions.

### Envelope

- Specification of the save slot envelope (version 1) and of the account key state (version 1).
- A device that remembers an account as encrypted accepts plain mode in a newer key epoch without asking: the user turned the password off on another device. Plain mode in the same key epoch is refused, and an older key epoch is reported as an old state.

### API

- Specification of the Hub API the apps call: app login, save slots and connected apps.
- `tasty-account-doc` reads, creates and overwrites settings documents, checks and normalizes every section, and holds the action registry.
- `tasty-account-envelope`: sealing and opening save slots, the data key with its password and recovery key locks, the account key state and its changes, the checks against a device record, and test vectors. `AccountStatus::PasswordTurnedOff` tells the app that it can delete the stored data key.
- `tasty-account-hub`: app login with PKCE (desktop loopback receiver and Android redirect URI), token refresh and revocation, and the save slot requests with outcome types for conflicts, retries and lost responses.
- The `device_name` of the app login must not contain control characters, line or paragraph separators or characters that change the text direction, and must not start or end with a space. The Hub answers such a name with `invalid_request`. `DeviceName::new` refuses it before anything is sent, with the new `InvalidInput::DeviceNameCharacter` and `InvalidInput::DeviceNameSpace`. In the bindings these are `HubInputProblem.DeviceNameCharacter` and `HubInputProblem.DeviceNameSpace`.
- The `type` of a Problem Details error is always `about:blank`. Apps tell the errors apart by `code`.
- A 429 answer may have no body, or a body without a `code`. The client reports it as a rate limit from the status and `Retry-After` alone.
- The `state` of an authorization request has 43 to 512 characters of unpadded Base64url. The client sends 43.
- The Hub remembers a `request_id` for each account separately and compares the bytes of the body. A request that is sent again after a lost response or a token refresh keeps its id, and may keep it after a 429. `SlotSave::new` and `KeyStateChange::new` take the account id as a new first argument, and both types have `account_id()`. A `Session` of another account refuses to send or confirm them with the new `InvalidInput::OtherAccount`. In the bindings, `SlotSave` takes the account id first, `KeyStateRequest` takes it from the `KeyChange`, and the refusal is `HubInputProblem.OtherAccount`.
- A token request that the Hub refuses because of its `device_name` does not use up the authorization code. The app can send the same code with another name until the code expires.
- An authorization request with a wrong `state` is answered at the redirect URI with `error=invalid_request`. The answer repeats the `state` only if there was exactly one, not empty and of at most 512 characters. With a wrong `client_id` or `redirect_uri` nothing is sent to the app.
- The Hub refuses a `key_state` that the apps could not read, or could read differently, with `invalid_request`: one with a special key of `serde_json`, with an unpaired surrogate, nested too deeply, with the same key twice in an object, with a number beyond ±1.797e308, or with a `key_epoch` not written as an integer. It may also refuse a number written with more than 1,000 characters. The client reads values up to 127 levels deep in a response, which leaves 126 for the key state.
- A request with a JSON body and another `Content-Type` is answered with 415, which may have no `code`. The client decides on the status and does not retry.
- If several errors apply to a request, the Hub answers with the first of these groups: 401 and 403, then 415, then 404, 428 and 400 `invalid_if_match`, then 413 and 400 for the body, then 409 and 412. A 429 can come at any point.
- The Hub may limit how many large settings requests an account sends at the same time. Above the limit it answers 429 `rate_limited` with `Retry-After`. Apps do not send many slot requests at once.
- The approval page of the Hub must tell the user not to approve a login they did not start in the app. Another app can start a login that looks like one of Tasty: on Android with the same redirect scheme, on the desktop with the same `client_id` and a loopback port of its own. After the approval it can read the key state, try passwords on it, clear or overwrite the slots, and turn encryption off, so that later saves are not encrypted.
- `tasty-account-envelope` and `tasty-account-hub` refuse JSON with the object key `$serde_json::private::RawValue` or `$serde_json::private::Number` at any depth, so the `raw_value` and `arbitrary_precision` features of `serde_json` elsewhere in a build do not make them read such an object as another value.
- `tasty-account-ffi`: UniFFI bindings (namespace `tasty_account`) of the settings document with the sections Android has, the envelope, and the Hub login and save slots, for an app that links the crate as an rlib.
- `tasty-account-ffi` has the Cargo feature `hub`, on by default. Without it the bindings of the Hub login and save slots are left out, and `tasty-account-hub` and its HTTP and TLS crates are not built. The bindings of the document and the envelope are the same either way.
- `DesktopLogin::wait` returns the grant together with a `PendingPage`, and `LoginError::Refused` carries one next to the refusal. The browser waits until the app calls `PendingPage::send` with a complete HTML document, so the page can tell the result of the whole login. A handle that is dropped sends a default page. The page may use inline styles. `DesktopLogin::with_pages`, `LoginPages` and `LoginPage` are gone.
- `SessionError::Unconfirmed` has a `kind` (`UnconfirmedKind`): the Hub refused the write with 412 (`SlotConflict`) or 409 (`AccountConflict`) and the account could not be read again, or a sending got no usable response (`NoResponse`). A lost response followed by a refusal is `NoResponse`. `confirm_key_state` sends no write and reports `NotRead`. In the bindings `SessionFailure.Unconfirmed` has the same `kind`.
- `LostValues` lists the paths of the values that an overwrite would remove, so an app can name them. It holds at most `MAX_LOST_PATHS` paths of at most `MAX_LOST_PATH_CHARS` characters, and the number of values left out in `unlisted`. The field `count` is now the method `count()`, the sum of both. The bindings have the same fields and method.
- `enable_password` also works for an account that never saved a slot or turned the password on. The change makes the first key state, in encrypted mode at key epoch 1, and leaves the three slots empty. It failed with `NoKeyState` before, which now is only for an account without a key state whose slots were written to. The same holds for the bindings.
- A success that the session found by reading again comes with what it read, so the app can compare it with the device record. `SaveOutcome::Saved` and `ClearOutcome::Cleared` have the new field `observed`, and `KeyStateOutcome::Committed` is now a variant with the fields `commit` and `observed`. The field is `None` after a success response. The bindings have the same fields.
- `ClearOutcome::Changed` and `KeyStateOutcome::Superseded` have the new field `maybe_applied`. It is true if the first response was lost before the Hub refused the repetition: the write may have been in effect before the account changed again, so the app must not say that it was not carried out. `confirm_key_state` sends no write and always reports true. The bindings have the same field.
- The overview tells an app which account is logged in: `SettingsOverview` has the new field `account`, an `AccountProfile` with `display_name` and `login_provider`. An answer without them is unreadable. The name is made safe to show in one line, cut to `MAX_DISPLAY_NAME_CHARS` characters, and `None` if nothing is left. A service this version does not know is `LoginProvider::Other`, not an error. Both are only for display; `account_id` tells whether it is the same account. The name is left out of `Debug`, and of `toString()` in Kotlin. The bindings have the same types.
