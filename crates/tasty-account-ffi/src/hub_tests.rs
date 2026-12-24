use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tasty_account_hub as core;

use crate::*;

const ACCOUNT: &str = "00112233-4455-6677-8899-aabbccddeeff";

/// Status, extra header line and body. `None` closes the connection without an answer.
pub(crate) type Reply = Option<(u16, String, String)>;

fn ok(body: Value) -> Reply {
    Some((200, String::new(), body.to_string()))
}

fn problem(status: u16, code: &str) -> Reply {
    let body = json!({ "status": status, "code": code, "title": "T" });
    Some((status, String::new(), body.to_string()))
}

fn retry_after(status: u16, seconds: u64) -> Reply {
    Some((status, format!("Retry-After: {seconds}\r\n"), String::new()))
}

/// A Hub that answers with the replies one after the other and records the requests as
/// `METHOD path` and body.
pub(crate) struct Hub {
    client: Arc<HubClient>,
    requests: Arc<Mutex<Vec<(String, String)>>>,
}

impl Hub {
    pub(crate) fn new<R: Iterator<Item = Reply>>(
        replies: impl IntoIterator<Item = Reply, IntoIter = R> + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        std::thread::spawn(move || {
            let mut replies = replies.into_iter();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(20)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    if reader.read_line(&mut head).unwrap_or(0) == 0 {
                        break;
                    }
                }
                let Some((line, headers)) = head.split_once(" HTTP/1.1\r\n") else {
                    continue;
                };
                let length = headers
                    .lines()
                    .filter_map(|h| h.split_once(": "))
                    .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                    .map_or(0, |(_, value)| value.parse().unwrap());
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                seen.lock()
                    .unwrap()
                    .push((line.to_owned(), String::from_utf8(body).unwrap()));
                if let Some((status, header, body)) = replies.next().flatten() {
                    let length = body.len();
                    let answer = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\n{header}Connection: close\r\n\r\n{body}"
                    );
                    stream.write_all(answer.as_bytes()).ok();
                }
            }
        });
        Self {
            client: HubClient::new(address).unwrap(),
            requests,
        }
    }

    fn lines(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        requests.iter().map(|(line, _)| line.clone()).collect()
    }

    fn body(&self, index: usize) -> String {
        self.requests.lock().unwrap()[index].1.clone()
    }
}

#[derive(Default)]
struct Store {
    log: Mutex<Vec<String>>,
    fail: bool,
    fail_clear: bool,
}

impl TokenStore for Store {
    fn save(&self, tokens: Arc<TokenSet>) -> Result<(), TokenStoreError> {
        self.write(String::from_utf8(tokens.refresh_token()).unwrap())
    }

    fn clear(&self) -> Result<(), TokenStoreError> {
        self.write("clear".into())?;
        if self.fail_clear {
            return Err(locked());
        }
        Ok(())
    }
}

fn locked() -> TokenStoreError {
    TokenStoreError::Failed {
        reason: "locked".into(),
    }
}

impl Store {
    fn write(&self, entry: String) -> Result<(), TokenStoreError> {
        self.log.lock().unwrap().push(entry);
        if self.fail {
            return Err(locked());
        }
        Ok(())
    }

    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

fn tokens(n: u32) -> Reply {
    ok(json!({
        "access_token": format!("access-{n}"), "token_type": "Bearer", "expires_in": 3600,
        "refresh_token": format!("refresh-{n}"), "scope": "settings-slots", "account_id": ACCOUNT,
    }))
}

fn overview(key_state: Value, generations: [u64; 3], empty: [bool; 3]) -> Reply {
    let slot = |i: usize| {
        json!({
            "slot": i + 1, "generation": generations[i], "empty": empty[i],
            "saved_at": (!empty[i]).then_some("2026-12-23T09:30:00Z"),
            "size": if empty[i] { 0 } else { 3 },
        })
    };
    ok(json!({
        "account_id": ACCOUNT, "account": { "display_name": "mi\nna", "login_provider": "naver" },
        "account_revision": 6, "key_state": key_state,
        "slots": [slot(0), slot(1), slot(2)],
    }))
}

fn plain(epoch: u64) -> Value {
    json!({ "v": 1, "mode": "plain", "key_epoch": epoch })
}

/// A session with only a refresh token. The first reply of the Hub is a new pair.
fn session_with(store: Arc<Store>, replies: Vec<Reply>) -> (Arc<HubSession>, Hub) {
    let hub = Hub::new(replies);
    (restored(&hub, store), hub)
}

pub(crate) fn restored(hub: &Hub, store: Arc<dyn TokenStore>) -> Arc<HubSession> {
    let token = b"refresh-0".to_vec();
    HubSession::restore(hub.client.clone(), ACCOUNT.into(), token, store).unwrap()
}

fn session(mut replies: Vec<Reply>) -> (Arc<HubSession>, Hub) {
    replies.insert(0, tokens(1));
    session_with(Arc::default(), replies)
}

fn callback(login: &HubLogin, rest: &str) -> String {
    let url = login.authorize_url();
    let state = url.split("&state=").nth(1).unwrap();
    let state = state.split('&').next().unwrap();
    format!("io.github.tasty-terminal.tasty:/hub-auth?state={state}&{rest}")
}

#[test]
fn a_login_becomes_a_stored_session() {
    let hub = Hub::new(vec![
        tokens(1),
        overview(plain(2), [5, 2, 1], [false, true, true]),
    ]);
    assert!(!hub.client.address().ends_with('/'));
    let login = hub.client.start_login().unwrap();
    assert!(login.authorize_url().starts_with(&format!(
        "{}/api/v1/app-auth/authorize?",
        hub.client.address()
    )));
    let other = "io.github.tasty-terminal.tasty:/hub-auth?state=x&code=c";
    assert!(matches!(
        login.check_callback(other.into()),
        LoginCallback::Ignored
    ));
    assert!(!login.is_ended());
    let uri = callback(&login, "code=c0de");
    let LoginCallback::Approved { grant } = login.check_callback(uri.clone()) else {
        panic!("not approved");
    };
    assert!(login.is_ended());
    assert!(matches!(login.check_callback(uri), LoginCallback::Ended));

    for (name, problem) in [
        ("x".repeat(65), HubInputProblem::DeviceName),
        ("a\u{202e}b".into(), HubInputProblem::DeviceNameCharacter),
        (" phone".into(), HubInputProblem::DeviceNameSpace),
    ] {
        let refused = hub.client.exchange_code(grant.clone(), Some(name));
        assert_eq!(refused.unwrap_err(), TokenFailure::Input { problem });
    }
    let elsewhere = HubClient::new("https://hub.example.test".into()).unwrap();
    assert_eq!(
        elsewhere.exchange_code(grant.clone(), None).unwrap_err(),
        TokenFailure::WrongHub
    );
    let tokens = hub
        .client
        .exchange_code(grant, Some("phone".into()))
        .unwrap();
    assert!(hub.body(0).contains("client_id=tasty-android"));
    assert!(hub.body(0).contains("device_name=phone"));
    assert_eq!(tokens.account_id(), ACCOUNT);
    assert_eq!(tokens.expires_in_seconds(), 3600);
    assert_eq!(tokens.scope(), "settings-slots");
    assert!(!format!("{tokens:?}").contains("-1"));

    let failing = Arc::new(Store {
        fail: true,
        ..Store::default()
    });
    assert_eq!(
        HubSession::start(hub.client.clone(), tokens.clone(), failing)
            .err()
            .unwrap(),
        TokenStoreError::Failed {
            reason: "locked".into()
        }
    );
    let store = Arc::new(Store::default());
    let session = HubSession::start(hub.client.clone(), tokens, store.clone()).unwrap();
    assert_eq!(store.log(), ["refresh-1"]);
    assert_eq!(session.account_id(), ACCOUNT);
    let overview = session.overview().unwrap();
    assert_eq!((overview.account_revision, overview.key_epoch), (6, 2));
    assert_eq!(overview.account.display_name.as_deref(), Some("mi na"));
    assert_eq!(overview.account.login_provider, LoginProvider::Naver);
    assert_eq!(overview.slots.len(), 3);
    assert_eq!(overview.slots[0].size, 3);
    let state = overview.key_state.as_ref().unwrap();
    assert_eq!(state.read().unwrap().mode(), AccountMode::Plain);
    let text = format!("{overview:?}");
    assert!(!text.contains("plain") && !text.contains("mi na"), "{text}");
}

#[test]
fn every_login_service_has_its_variant() {
    for (service, provider) in [
        (core::LoginProvider::Github, LoginProvider::Github),
        (core::LoginProvider::Google, LoginProvider::Google),
        (core::LoginProvider::Naver, LoginProvider::Naver),
        (core::LoginProvider::Other, LoginProvider::Other),
    ] {
        assert_eq!(LoginProvider::from(service), provider);
    }
}

#[test]
fn a_refused_login_tells_why() {
    let client = HubClient::new("https://hub.example.test".into()).unwrap();
    let login = client.start_login().unwrap();
    let uri = callback(&login, "error=access_denied&error_description=no");
    let LoginCallback::Refused {
        error,
        description,
        access_denied,
    } = login.check_callback(uri)
    else {
        panic!("not refused");
    };
    assert_eq!((error.as_str(), access_denied), ("access_denied", true));
    assert_eq!(description.as_deref(), Some("no"));
}

#[test]
fn setup_refuses_wrong_values() {
    let address = |address: &str| HubClient::new(address.into()).unwrap_err();
    for (text, problem) in [
        ("hub", HubUrlProblem::Malformed),
        ("http://hub.example.test", HubUrlProblem::NotSecure),
        ("https://hub.example.test?a", HubUrlProblem::ExtraParts),
    ] {
        let error = address(text);
        assert_eq!(error, HubSetupFailure::Address { problem });
        let core_error = core::HubUrl::parse(text).unwrap_err();
        assert_eq!(error.to_string(), core_error.to_string());
    }
    let client = HubClient::new("https://hub.example.test".into()).unwrap();
    let restore = |account: &str, token: &[u8]| {
        let store = Arc::new(Store::default());
        HubSession::restore(client.clone(), account.into(), token.to_vec(), store)
            .err()
            .unwrap()
    };
    let input = |problem| HubSetupFailure::Input { problem };
    assert_eq!(restore("me", b"t"), input(HubInputProblem::AccountId));
    assert_eq!(restore(ACCOUNT, b""), input(HubInputProblem::RefreshToken));
    assert_eq!(
        restore(ACCOUNT, b"\xff"),
        input(HubInputProblem::RefreshToken)
    );
    assert_eq!(
        SlotSave::new(ACCOUNT.into(), 4, 0, 1, vec![1]).unwrap_err(),
        input(HubInputProblem::Slot)
    );
    assert_eq!(
        SlotSave::new("me".into(), 1, 0, 1, vec![1]).unwrap_err(),
        input(HubInputProblem::AccountId)
    );
}

#[test]
fn slots_are_read_saved_and_cleared() {
    let slot = |generation: u64, payload: &str| {
        ok(json!({
            "slot": 1, "generation": generation, "key_epoch": 1,
            "saved_at": "2026-12-23T09:30:00Z", "payload": payload,
        }))
    };
    let (session, hub) = session(vec![
        slot(5, "b25l"),
        ok(json!({ "generation": 6 })),
        problem(412, "slot_generation_mismatch"),
        slot(7, "dHdv"),
        problem(409, "key_epoch_mismatch"),
        overview(plain(2), [7, 2, 1], [false, true, true]),
        ok(json!({ "generation": 8 })),
        problem(412, "slot_generation_mismatch"),
        overview(plain(2), [9, 2, 1], [false, true, true]),
    ]);
    let content = session.read_slot(1).unwrap();
    assert_eq!(content.payload.as_deref(), Some(b"one".as_slice()));
    assert_eq!((content.generation, content.key_epoch), (5, 1));
    let save = SlotSave::new(ACCOUNT.into(), 1, 5, 1, b"one".to_vec()).unwrap();
    let saved = session.save_slot(save.clone()).unwrap();
    assert!(matches!(
        saved,
        SaveOutcome::Saved {
            generation: 6,
            observed: None
        }
    ));
    assert!(hub.body(2).contains(&save.request_id()));
    let SaveOutcome::SlotChanged { current } = session.save_slot(save.clone()).unwrap() else {
        panic!("not changed");
    };
    assert_eq!(current.payload.as_deref(), Some(b"two".as_slice()));
    let SaveOutcome::KeyStateChanged { current } = session.save_slot(save).unwrap() else {
        panic!("key state not changed");
    };
    assert_eq!(current.key_epoch, 2);
    let cleared = session.clear_slot(1, 7).unwrap();
    assert!(matches!(
        cleared,
        ClearOutcome::Cleared {
            generation: 8,
            observed: None
        }
    ));
    let ClearOutcome::Changed {
        current,
        maybe_applied: false,
    } = session.clear_slot(1, 7).unwrap()
    else {
        panic!("not changed");
    };
    assert_eq!(current.slots[0].generation, 9);

    let sent = hub.lines().len();
    let error = session.read_slot(0).unwrap_err();
    assert_eq!(error.next_step(), NextStep::DoNotRetry);
    assert_eq!(
        error,
        SessionFailure::Api {
            failure: ApiFailure::Input {
                problem: HubInputProblem::Slot
            },
            next: NextStep::DoNotRetry,
        }
    );
    assert_eq!(hub.lines().len(), sent);
}

#[test]
fn a_clear_refused_after_a_lost_response_may_have_happened() {
    let (session, _hub) = session(vec![
        None,
        problem(412, "slot_generation_mismatch"),
        overview(plain(2), [9, 2, 1], [false, true, true]),
    ]);
    assert!(matches!(
        session.clear_slot(1, 7).unwrap(),
        ClearOutcome::Changed {
            maybe_applied: true,
            ..
        }
    ));
}

#[test]
fn a_success_found_by_reading_again_carries_what_was_read() {
    let empty_slot_one = overview(plain(2), [8, 2, 1], [true, true, true]);
    let password = SharePassword::from_utf8(b"correct horse".to_vec()).unwrap();
    let change = start_over(
        ACCOUNT.into(),
        1,
        vec![5, 2, 1],
        NewMode::Encrypted { password },
    )
    .unwrap();
    let sent: Value = serde_json::from_str(&change.key_state().json()).unwrap();
    let (session, _hub) = session(vec![
        problem(412, "slot_generation_mismatch"),
        ok(json!({
            "slot": 1, "generation": 6, "key_epoch": 1,
            "saved_at": "2026-12-23T09:30:00Z", "payload": "b25l",
        })),
        problem(412, "slot_generation_mismatch"),
        empty_slot_one,
        problem(409, "account_revision_mismatch"),
        overview(sent, [9, 3, 2], [false, true, true]),
    ]);

    let save = SlotSave::new(ACCOUNT.into(), 1, 5, 2, b"one".to_vec()).unwrap();
    let SaveOutcome::Saved {
        generation: 6,
        observed: Some(slot),
    } = session.save_slot(save).unwrap()
    else {
        panic!("not saved");
    };
    assert_eq!((slot.generation, slot.key_epoch), (6, 1));
    assert_eq!(slot.payload.as_deref(), Some(b"one".as_slice()));

    let ClearOutcome::Cleared {
        generation: 8,
        observed: Some(account),
    } = session.clear_slot(1, 7).unwrap()
    else {
        panic!("not cleared");
    };
    assert_eq!(account.key_epoch, 2);

    let request = KeyStateRequest::new(change, 6).unwrap();
    let KeyStateOutcome::Committed {
        commit,
        observed: Some(account),
    } = session.replace_key_state(request).unwrap()
    else {
        panic!("not committed");
    };
    assert_eq!(commit.generations, [6, 3, 2]);
    assert_eq!(account.slots[0].generation, 9);
}

#[test]
fn a_request_for_another_account_is_not_sent() {
    let other = "ffffffff-4455-6677-8899-aabbccddeeff";
    let (session, hub) = session(vec![]);
    let refused = |error: SessionFailure| {
        assert_eq!(
            error,
            SessionFailure::Api {
                failure: ApiFailure::Input {
                    problem: HubInputProblem::OtherAccount
                },
                next: NextStep::DoNotRetry,
            }
        );
    };
    let save = SlotSave::new(other.into(), 1, 5, 1, b"one".to_vec()).unwrap();
    refused(session.save_slot(save).unwrap_err());
    let empty = SlotSnapshot {
        generation: 0,
        payload: None,
    };
    let account = AccountSnapshot {
        account_id: other.into(),
        key_state: None,
        slots: vec![empty; 3],
    };
    for change in [
        first_write(account, NewMode::Plain, 1, b"doc".to_vec()).unwrap(),
        start_over(other.into(), 3, vec![5, 2, 1], NewMode::Plain).unwrap(),
    ] {
        let request = KeyStateRequest::new(change, 6).unwrap();
        refused(session.replace_key_state(request.clone()).unwrap_err());
        refused(session.confirm_key_state(request).unwrap_err());
    }
    assert!(hub.lines().is_empty());
}

#[test]
fn debug_shows_the_length_of_slot_content_only() {
    let content = SlotContent {
        slot: 3,
        generation: 1,
        key_epoch: 1,
        saved_at: None,
        payload: Some(vec![123; 45]),
    };
    let text = format!("{content:?}");
    assert!(text.contains("payload_len: Some(45)"), "{text}");
    assert!(!text.contains("123"), "{text}");
}

#[test]
fn a_key_change_is_committed_as_one_request() {
    let slot = SlotSnapshot {
        generation: 0,
        payload: None,
    };
    let account = AccountSnapshot {
        account_id: ACCOUNT.into(),
        key_state: None,
        slots: vec![slot; 3],
    };
    let change = first_write(account, NewMode::Plain, 1, b"doc".to_vec()).unwrap();
    let request = KeyStateRequest::new(change.clone(), 0).unwrap();
    let commit = json!({ "account_revision": 1, "key_epoch": 1, "slots": [
        { "slot": 1, "generation": 1 }, { "slot": 2, "generation": 1 }, { "slot": 3, "generation": 1 },
    ] });
    let (session, hub) = session(vec![
        ok(commit),
        problem(409, "account_revision_mismatch"),
        overview(plain(4), [5, 2, 1], [false, true, true]),
    ]);
    let KeyStateOutcome::Committed {
        commit,
        observed: None,
    } = session.replace_key_state(request.clone()).unwrap()
    else {
        panic!("not committed");
    };
    assert_eq!(
        commit,
        KeyStateCommit {
            account_revision: 1,
            key_epoch: 1,
            generations: vec![1, 1, 1],
        }
    );
    let body: Value = serde_json::from_str(&hub.body(1)).unwrap();
    assert_eq!(body["request_id"], request.request_id());
    assert_eq!(body["expected_account_revision"], 0);
    assert_eq!(body["key_state"].to_string(), {
        let sent: Value = serde_json::from_str(&change.key_state().json()).unwrap();
        sent.to_string()
    });
    assert!(body["slots"][0]["payload"].is_string() && body["slots"][1]["payload"].is_null());
    let outcome = session.replace_key_state(request).unwrap();
    let KeyStateOutcome::Superseded {
        current,
        maybe_applied: false,
    } = outcome
    else {
        panic!("not superseded");
    };
    assert_eq!(current.key_epoch, 4);
}

#[test]
fn an_unconfirmed_write_keeps_its_cause() {
    let save = SlotSave::new(ACCOUNT.into(), 1, 5, 1, b"one".to_vec()).unwrap();
    // Both sendings get no answer.
    let (lost, _hub) = session(vec![None, None]);
    let error = lost.save_slot(save.clone()).unwrap_err();
    assert_eq!(
        error.next_step(),
        NextStep::ConfirmOutcome {
            after_seconds: None
        }
    );
    let SessionFailure::Unconfirmed { failure, kind, .. } = error else {
        panic!("{error:?}");
    };
    assert_eq!(kind, UnconfirmedKind::NoResponse);
    let SessionFailure::Api {
        failure: ApiFailure::Transient { failure },
        ..
    } = *failure
    else {
        panic!("{failure:?}");
    };
    assert_eq!(failure.kind, TransientKind::ResponseLost);
    assert!(failure.outcome_unknown && !failure.earlier_outcome_unknown);

    // The login ends between the two sendings, and the store cannot delete the tokens.
    let store = Arc::new(Store {
        fail_clear: true,
        ..Store::default()
    });
    let (ended, _hub) = session_with(
        store,
        vec![
            tokens(1),
            None,
            problem(401, "unauthorized"),
            Some((400, String::new(), r#"{"error":"invalid_grant"}"#.into())),
        ],
    );
    let error = ended.save_slot(save).unwrap_err();
    let SessionFailure::Unconfirmed { failure, next, .. } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(
        *next,
        NextStep::ConfirmOutcome {
            after_seconds: None
        }
    );
    assert_eq!(failure.next_step(), NextStep::LogIn);
    assert_eq!(
        **failure,
        SessionFailure::LoginRequired {
            clear_failure: Some("locked".into()),
            next: NextStep::LogIn,
        }
    );
}

#[test]
fn an_unconfirmed_write_tells_how_the_hub_answered() {
    use core::UnconfirmedKind as K;
    for (kind, expected) in [
        (K::NoResponse, UnconfirmedKind::NoResponse),
        (K::SlotConflict, UnconfirmedKind::SlotConflict),
        (K::AccountConflict, UnconfirmedKind::AccountConflict),
        (K::NotRead, UnconfirmedKind::NotRead),
    ] {
        assert_eq!(UnconfirmedKind::from(kind), expected);
    }
    let save = SlotSave::new(ACCOUNT.into(), 1, 5, 1, b"one".to_vec()).unwrap();
    let (session, _hub) = session(vec![
        problem(412, "slot_generation_mismatch"),
        retry_after(503, 4),
    ]);
    let error = session.save_slot(save).unwrap_err();
    assert!(matches!(
        error,
        SessionFailure::Unconfirmed {
            kind: UnconfirmedKind::SlotConflict,
            ..
        }
    ));
}

#[test]
fn a_refresh_failure_tells_how_long_the_token_lives() {
    let (session, _hub) = session_with(Arc::default(), vec![None, retry_after(429, 30)]);
    let error = session.overview().unwrap_err();
    let SessionFailure::Refresh {
        failure: TokenFailure::Transient { failure },
        within_seconds: Some(within),
        next,
    } = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(failure.kind, TransientKind::RateLimited);
    assert_eq!(failure.status, Some(429));
    assert_eq!(failure.retry_after_seconds, Some(30));
    assert!(failure.earlier_outcome_unknown && failure.outcome_unknown);
    assert!(*within <= 60 && *within > 20);
    assert_eq!(
        *next,
        NextStep::RefreshAgain {
            within_seconds: *within,
            after_seconds: Some(30),
        }
    );
}

#[test]
fn store_failures_are_reported() {
    let failing = || {
        Arc::new(Store {
            fail: true,
            ..Store::default()
        })
    };
    let (session, _hub) = session_with(failing(), vec![tokens(1)]);
    let error = session.overview().unwrap_err();
    assert_eq!(
        error,
        SessionFailure::Store {
            reason: "locked".into(),
            next: NextStep::RetryLater {
                after_seconds: None
            },
        }
    );

    let grant = || Some((400, String::new(), r#"{"error":"invalid_grant"}"#.into()));
    let (session, _hub) = session_with(failing(), vec![grant()]);
    assert_eq!(
        session.overview().unwrap_err(),
        SessionFailure::LoginRequired {
            clear_failure: Some("locked".into()),
            next: NextStep::LogIn,
        }
    );

    let (session, hub) = session_with(failing(), vec![None]);
    let report = session.logout();
    assert_eq!(report.clear_failure.as_deref(), Some("locked"));
    assert!(matches!(
        report.revoke_failure,
        Some(TokenFailure::Transient { .. })
    ));
    assert_eq!(hub.lines(), ["POST /api/v1/app-auth/revoke"]);

    let store = Arc::new(Store::default());
    let (session, _hub) = session_with(store.clone(), vec![ok(json!({}))]);
    assert_eq!(
        session.logout(),
        LogoutReport {
            clear_failure: None,
            revoke_failure: None,
        }
    );
    assert_eq!(store.log(), ["clear"]);
}

#[test]
fn an_exception_of_the_store_is_not_quoted() {
    let unexpected = uniffi::UnexpectedUniFFICallbackError::new("refresh-1");
    let error = TokenStoreError::from(unexpected);
    assert!(!error.to_string().contains("refresh-1"));
}

fn transient(kind: core::TransientKind, status: Option<u16>) -> core::Transient {
    core::Transient {
        kind,
        status,
        retry_after: Some(Duration::from_secs(3)),
        earlier_outcome_unknown: false,
    }
}

#[test]
fn error_texts_and_steps_are_those_of_the_hub_crate() {
    use core::{ApiError as A, InvalidInput as I, SessionError as S, TokenError as T};
    use core::{OAuthErrorCode as O, ProblemCode as P, TransientKind as K};
    let mut errors = vec![
        S::LoginRequired,
        S::Store(core::StoreError("full".into())),
        S::Refresh {
            error: T::WrongHub,
            within: None,
        },
    ];
    for kind in [
        K::NotConnected,
        K::ResponseLost,
        K::RateLimited,
        K::Server,
        K::Unreadable,
    ] {
        for status in [None, Some(503)] {
            errors.push(S::Api(A::Transient(transient(kind, status))));
            for within in [None, Some(Duration::from_secs(9))] {
                errors.push(S::Refresh {
                    error: T::Transient(transient(kind, status)),
                    within,
                });
            }
        }
    }
    for code in [
        O::InvalidRequest,
        O::InvalidClient,
        O::InvalidGrant,
        O::UnsupportedGrantType,
        O::Other("later".into()),
    ] {
        errors.push(S::Refresh {
            error: T::OAuth(core::OAuthError {
                code,
                description: None,
            }),
            within: Some(Duration::ZERO),
        });
    }
    for input in [
        I::DeviceName,
        I::DeviceNameCharacter,
        I::DeviceNameSpace,
        I::Slot,
        I::Counter,
        I::EmptyPayload,
        I::PayloadTooLarge,
        I::KeyStateTooLarge,
        I::KeyState,
        I::AccessToken,
        I::OtherAccount,
    ] {
        errors.push(S::Api(A::Input(input)));
    }
    for status in [401, 409, 412, 418] {
        for code in [
            None,
            Some(P::InvalidRequest),
            Some(P::InvalidIfMatch),
            Some(P::Unauthorized),
            Some(P::Forbidden),
            Some(P::NotFound),
            Some(P::KeyEpochMismatch),
            Some(P::AccountRevisionMismatch),
            Some(P::SlotGenerationMismatch),
            Some(P::RequestIdReused),
            Some(P::PayloadTooLarge),
            Some(P::IfMatchRequired),
            Some(P::RateLimited),
            Some(P::Other("later".into())),
        ] {
            errors.push(S::Api(A::Refused(core::ApiProblem {
                status,
                code,
                title: Some("t".into()),
                detail: None,
            })));
        }
    }
    let unconfirmed = |cause: &S| S::Unconfirmed {
        kind: core::UnconfirmedKind::NoResponse,
        cause: Box::new(cause.clone()),
    };
    let wrapped: Vec<_> = errors.iter().map(unconfirmed).collect();
    for error in errors.into_iter().chain(wrapped) {
        let mirrored = SessionFailure::from_core(error.clone(), None);
        assert_eq!(mirrored.to_string(), error.to_string());
        assert_eq!(mirrored.next_step(), NextStep::from(error.next_step()));
        assert_ne!(mirrored.next_step(), NextStep::Unknown);
    }
}

#[test]
fn only_an_invalid_grant_is_one() {
    let failure = |code| TokenFailure::OAuth {
        code,
        description: None,
    };
    assert!(failure(OAuthCode::InvalidGrant).is_invalid_grant());
    assert!(!failure(OAuthCode::InvalidClient).is_invalid_grant());
    assert!(!TokenFailure::WrongHub.is_invalid_grant());
}

#[test]
fn a_commit_is_confirmed_by_reading_only() {
    let change = start_over(ACCOUNT.into(), 3, vec![5, 2, 1], NewMode::Plain).unwrap();
    let request = KeyStateRequest::new(change, 6).unwrap();
    let empty = |slot: u8, generation: u64| {
        ok(json!({
            "slot": slot, "generation": generation, "key_epoch": 4,
            "saved_at": null, "payload": null,
        }))
    };
    let (session, hub) = session(vec![
        overview(plain(4), [6, 3, 2], [true; 3]),
        empty(1, 6),
        empty(2, 3),
        empty(3, 2),
        overview(plain(5), [7, 4, 3], [true; 3]),
    ]);
    let outcome = session.confirm_key_state(request.clone()).unwrap();
    let KeyStateOutcome::Committed {
        commit,
        observed: Some(observed),
    } = outcome
    else {
        panic!("not committed");
    };
    assert_eq!((observed.key_epoch, observed.account_revision), (4, 6));
    assert_eq!((commit.key_epoch, commit.generations), (4, vec![6, 3, 2]));
    let outcome = session.confirm_key_state(request).unwrap();
    let KeyStateOutcome::Superseded {
        current,
        maybe_applied: true,
    } = outcome
    else {
        panic!("not superseded");
    };
    assert_eq!(current.key_epoch, 5);
    let overview = "GET /api/v1/me/settings";
    assert_eq!(
        hub.lines()[1..],
        [
            overview,
            "GET /api/v1/me/settings/slots/1",
            "GET /api/v1/me/settings/slots/2",
            "GET /api/v1/me/settings/slots/3",
            overview,
        ]
    );
}

fn approved(hub: &Hub) -> Arc<TokenSet> {
    let login = hub.client.start_login().unwrap();
    let LoginCallback::Approved { grant } = login.check_callback(callback(&login, "code=c")) else {
        panic!("not approved");
    };
    hub.client.exchange_code(grant, None).unwrap()
}

#[test]
fn tokens_without_a_session_can_be_revoked() {
    let hub = Hub::new(vec![tokens(1), ok(json!({})), retry_after(503, 4)]);
    let tokens = approved(&hub);
    assert_eq!(hub.client.revoke(tokens.clone()), Ok(()));
    assert_eq!(hub.lines()[1], "POST /api/v1/app-auth/revoke");
    assert_eq!(hub.body(1), "token=refresh-1&client_id=tasty-android");
    let error = hub.client.revoke(tokens).unwrap_err();
    assert!(matches!(
        error,
        TokenFailure::Transient { failure } if failure.retry_after_seconds == Some(4)
    ));
}

#[test]
fn times_of_any_length_arrive() {
    let long = json!({
        "access_token": "a", "token_type": "Bearer", "expires_in": u64::MAX,
        "refresh_token": "r", "scope": "settings-slots", "account_id": ACCOUNT,
    });
    let hub = Hub::new(vec![ok(long)]);
    assert_eq!(approved(&hub).expires_in_seconds(), u64::MAX);

    for seconds in [1 << 63, u64::MAX] {
        let (session, _hub) = session(vec![retry_after(503, seconds)]);
        let save = SlotSave::new(ACCOUNT.into(), 1, 5, 1, b"one".to_vec()).unwrap();
        let error = session.save_slot(save).unwrap_err();
        let after_seconds = Some(seconds);
        let next = NextStep::ConfirmOutcome { after_seconds };
        assert_eq!(error.next_step(), next);
        let SessionFailure::Unconfirmed { failure, .. } = error else {
            panic!("{error:?}");
        };
        assert_eq!(failure.next_step(), next);
        assert!(matches!(
            *failure,
            SessionFailure::Api { failure: ApiFailure::Transient { failure }, .. }
                if failure.retry_after_seconds == Some(seconds)
        ));
    }
}

#[test]
fn waits_are_rounded_up_and_the_time_left_down() {
    let step = core::NextStep::RefreshAgain {
        within: Duration::from_millis(9_900),
        after: Some(Duration::from_millis(3_100)),
    };
    assert_eq!(
        NextStep::from(step),
        NextStep::RefreshAgain {
            within_seconds: 9,
            after_seconds: Some(4),
        }
    );
    assert_eq!(wait_seconds(Duration::MAX), u64::MAX);
    assert_eq!(wait_seconds(Duration::from_secs(3)), 3);
}

/// Fails to delete the first time only.
#[derive(Default)]
pub(crate) struct FailsOnce {
    clears: Mutex<u32>,
}

impl TokenStore for FailsOnce {
    fn save(&self, _: Arc<TokenSet>) -> Result<(), TokenStoreError> {
        Ok(())
    }

    fn clear(&self) -> Result<(), TokenStoreError> {
        let mut clears = self.clears.lock().unwrap();
        *clears += 1;
        if *clears > 1 {
            return Ok(());
        }
        Err(locked())
    }
}

#[test]
fn overlapping_logouts_report_their_own_failure() {
    let (release, held) = std::sync::mpsc::channel::<()>();
    let hub = Hub::new(std::iter::once_with(move || {
        held.recv().unwrap();
        ok(json!({}))
    }));
    let session = restored(&hub, Arc::new(FailsOnce::default()));
    let first = std::thread::spawn({
        let session = session.clone();
        move || session.logout()
    });
    // The first call has deleted the tokens and waits for the Hub.
    let started = std::time::Instant::now();
    while hub.lines().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(session.logout().clear_failure, None);
    release.send(()).unwrap();
    let first = first.join().unwrap();
    assert_eq!(first.clear_failure.as_deref(), Some("locked"));
    assert_eq!(first.revoke_failure, None);
}

#[test]
fn steps_and_fields_are_carried_over() {
    let seconds = Duration::from_secs;
    for (step, expected) in [
        (core::NextStep::LogIn, NextStep::LogIn),
        (core::NextStep::RefreshToken, NextStep::RefreshToken),
        (core::NextStep::ReadAgain, NextStep::ReadAgain),
        (
            core::NextStep::RetryLater {
                after: Some(seconds(3)),
            },
            NextStep::RetryLater {
                after_seconds: Some(3),
            },
        ),
        (
            core::NextStep::RefreshAgain {
                within: seconds(9),
                after: Some(seconds(4)),
            },
            NextStep::RefreshAgain {
                within_seconds: 9,
                after_seconds: Some(4),
            },
        ),
        (
            core::NextStep::ConfirmOutcome {
                after: Some(seconds(5)),
            },
            NextStep::ConfirmOutcome {
                after_seconds: Some(5),
            },
        ),
        (core::NextStep::DoNotRetry, NextStep::DoNotRetry),
    ] {
        assert_eq!(NextStep::from(step), expected);
    }
    let refused = core::TokenError::OAuth(core::OAuthError {
        code: core::OAuthErrorCode::InvalidGrant,
        description: Some("expired".into()),
    });
    assert_eq!(
        TokenFailure::from(refused),
        TokenFailure::OAuth {
            code: OAuthCode::InvalidGrant,
            description: Some("expired".into()),
        }
    );
    let problem = core::ApiError::Refused(core::ApiProblem {
        status: 403,
        code: Some(core::ProblemCode::Forbidden),
        title: Some("title".into()),
        detail: Some("detail".into()),
    });
    assert_eq!(
        ApiFailure::from(problem),
        ApiFailure::Refused {
            status: 403,
            code: Some(ProblemCode::Forbidden),
            title: Some("title".into()),
            detail: Some("detail".into()),
        }
    );
}
