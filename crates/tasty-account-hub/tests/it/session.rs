use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

use serde_json::{Value, json as value};
use tasty_account_hub::{
    ApiError, AppClient, ClearOutcome, InvalidInput, KeyStateOutcome, NextStep, RefreshToken,
    SaveOutcome, Session, SessionError, SlotId, SlotSave, StoreError, TokenError, TokenSet,
    TokenStore, Transient, TransientKind, UnconfirmedKind, Uuid,
};

use crate::server::{Reply, TestServer, json, problem, retry_after, tokens_json};
use crate::slots::{account, change, commit, overview, plain};

const TOKEN: &str = "POST /api/v1/app-auth/token";
const OVERVIEW: &str = "GET /api/v1/me/settings";
const SAVE: &str = "PUT /api/v1/me/settings/slots/1";
const READ: &str = "GET /api/v1/me/settings/slots/1";
const CLEAR: &str = "DELETE /api/v1/me/settings/slots/1";
const KEY_STATE: &str = "PUT /api/v1/me/settings/key-state";

#[derive(Default)]
struct Store {
    log: Mutex<Vec<String>>,
    fail: AtomicBool,
}

impl Store {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

impl TokenStore for Store {
    fn save(&self, tokens: &TokenSet) -> Result<(), StoreError> {
        if self.fail.load(Ordering::Relaxed) {
            return Err(StoreError("locked".into()));
        }
        let token = tokens.refresh_token.expose().to_owned();
        self.log.lock().unwrap().push(token);
        Ok(())
    }

    fn clear(&self) {
        self.log.lock().unwrap().push("clear".into());
    }
}

/// A session that has only the refresh token `refresh-0`.
fn restored(server: &TestServer) -> (Session, Arc<Store>) {
    let store = Arc::new(Store::default());
    let session = Session::restore(
        server.client(),
        AppClient::Desktop,
        account(),
        RefreshToken::new("refresh-0".into()),
        store.clone(),
    );
    (session, store)
}

/// A session with the fresh pair 1. The server script starts with that pair.
fn started(mut replies: Vec<Reply>) -> (Session, Arc<Store>, TestServer) {
    replies.insert(0, json(200, tokens_json(1)));
    let server = TestServer::script(replies);
    let client = server.client();
    let tokens = client
        .refresh(AppClient::Desktop, &RefreshToken::new("refresh-0".into()))
        .unwrap();
    let store = Arc::new(Store::default());
    let session = Session::start(client, AppClient::Desktop, &tokens, store.clone()).unwrap();
    (session, store, server)
}

fn some_overview() -> Value {
    overview(plain(1), [5, 2, 1], [false, true, true])
}

fn slot_one() -> SlotId {
    SlotId::new(1).unwrap()
}

fn slot_json(generation: u64, payload: Option<&str>) -> Reply {
    json(
        200,
        value!({ "slot": 1, "generation": generation, "key_epoch": 1, "saved_at": payload.map(|_| "2026-12-23T09:30:00Z"), "payload": payload }),
    )
}

fn save() -> SlotSave {
    SlotSave::new(account(), slot_one(), 5, 1, b"one".to_vec()).unwrap()
}

#[test]
fn start_stores_the_tokens_and_uses_them() {
    let (session, store, server) = started(vec![json(200, some_overview())]);
    assert_eq!(store.log(), ["refresh-1"]);
    session.overview().unwrap();
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].header("authorization"), Some("Bearer access-1"));
}

#[test]
fn restore_refreshes_before_the_first_request() {
    let server = TestServer::script(vec![
        json(200, tokens_json(1)),
        json(200, some_overview()),
        json(200, some_overview()),
    ]);
    let (session, store) = restored(&server);
    session.overview().unwrap();
    session.overview().unwrap();
    assert_eq!(server.lines(), [TOKEN, OVERVIEW, OVERVIEW]);
    assert_eq!(store.log(), ["refresh-1"]);
}

#[test]
fn unauthorized_refreshes_once_and_repeats_once() {
    let (session, store, server) = started(vec![
        problem(401, "unauthorized"),
        json(200, tokens_json(2)),
        json(200, some_overview()),
    ]);
    session.overview().unwrap();
    assert_eq!(server.lines()[1..], [OVERVIEW, TOKEN, OVERVIEW]);
    assert_eq!(
        server.requests()[3].header("authorization"),
        Some("Bearer access-2")
    );
    assert_eq!(store.log(), ["refresh-1", "refresh-2"]);

    let (session, store, server) = started(vec![
        problem(401, "unauthorized"),
        json(200, tokens_json(2)),
        problem(401, "unauthorized"),
    ]);
    // Refreshing again is not the next step: the session did that already.
    let error = session.overview().unwrap_err();
    assert_eq!(error.next_step(), NextStep::DoNotRetry);
    assert!(matches!(
        error,
        SessionError::Api(ApiError::Refused(p)) if p.status == 401
    ));
    assert_eq!(server.lines().len(), 4);
    assert_eq!(store.log(), ["refresh-1", "refresh-2"]);
}

#[test]
fn expired_access_token_is_refreshed_first() {
    let mut short: Value = serde_json::from_str(&tokens_json(1)).unwrap();
    short["expires_in"] = value!(0);
    let server = TestServer::script(vec![
        json(200, short),
        json(200, some_overview()),
        json(200, tokens_json(2)),
        json(200, some_overview()),
    ]);
    let (session, _) = restored(&server);
    session.overview().unwrap();
    session.overview().unwrap();
    assert_eq!(server.lines(), [TOKEN, OVERVIEW, TOKEN, OVERVIEW]);
}

#[test]
fn invalid_grant_ends_the_login() {
    let server = TestServer::script(vec![json(400, r#"{"error":"invalid_grant"}"#)]);
    let (session, store) = restored(&server);
    assert_eq!(session.overview(), Err(SessionError::LoginRequired));
    assert_eq!(session.overview(), Err(SessionError::LoginRequired));
    assert_eq!(server.lines().len(), 1);
    assert_eq!(store.log(), ["clear"]);
}

#[test]
fn transient_refresh_failure_keeps_the_tokens() {
    let server = TestServer::script(vec![
        problem(503, "x"),
        json(200, tokens_json(1)),
        json(200, some_overview()),
    ]);
    let (session, store) = restored(&server);
    assert!(matches!(
        session.overview(),
        Err(SessionError::Refresh {
            error: TokenError::Transient(_),
            within: Some(_)
        })
    ));
    assert!(store.log().is_empty());
    assert_eq!(server.lines(), [TOKEN]);
    session.overview().unwrap();
    assert_eq!(server.requests()[1].form()[1].1, "refresh-0");
}

#[test]
fn refresh_without_a_usable_response_is_repeated_at_once() {
    let truncated = Reply::Truncated {
        status: 200,
        headers: vec![],
    };
    for lost in [Reply::Drop, truncated, json(200, "{}")] {
        let server = TestServer::script(vec![
            lost,
            json(200, tokens_json(1)),
            json(200, some_overview()),
        ]);
        let (session, store) = restored(&server);
        session.overview().unwrap();
        assert_eq!(server.lines(), [TOKEN, TOKEN, OVERVIEW]);
        assert_eq!(server.requests()[0].body, server.requests()[1].body);
        assert_eq!(store.log(), ["refresh-1"]);
    }

    // Only once per request, and the error says that the token may have been replaced.
    for (second, wait) in [(Reply::Drop, None), (retry_after(429, 5), Some(5))] {
        let server = TestServer::script(vec![Reply::Drop, second]);
        let (session, store) = restored(&server);
        let error = session.overview().unwrap_err();
        let after = wait.map(Duration::from_secs);
        assert_eq!(refresh_again(&error).1, after);
        assert!(refresh_failure::<()>(Err(error)).outcome_unknown());
        assert_eq!(server.lines(), [TOKEN, TOKEN]);
        assert!(store.log().is_empty());
    }
}

#[test]
fn next_step_after_a_failed_refresh_depends_on_the_failure() {
    let next = |reply| {
        let server = TestServer::script(vec![reply]);
        let (session, store) = restored(&server);
        let error = session.overview().unwrap_err();
        assert!(store.log().is_empty());
        error
    };
    let after = Some(Duration::from_secs(5));
    assert_eq!(
        next(retry_after(429, 5)).next_step(),
        NextStep::RetryLater { after }
    );
    assert_eq!(refresh_again(&next(retry_after(503, 5))).1, after);
    assert_eq!(
        next(json(400, r#"{"error":"invalid_client"}"#)).next_step(),
        NextStep::DoNotRetry
    );
}

/// `within` and `after` of the next step, which has to be another refresh in what is left of 60
/// seconds.
fn refresh_again(error: &SessionError) -> (Duration, Option<Duration>) {
    match error.next_step() {
        NextStep::RefreshAgain { within, after } => {
            assert!(within < Duration::from_secs(60) && within > Duration::from_secs(30));
            (within, after)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_refused_access_token_is_not_used_again() {
    // The refresh fails: the next call starts with the same refresh.
    let (session, _, server) = started(vec![
        expired(),
        problem(503, "x"),
        json(200, tokens_json(2)),
        json(200, some_overview()),
    ]);
    refresh_again(&session.overview().unwrap_err());
    session.overview().unwrap();
    assert_eq!(server.lines()[1..], [OVERVIEW, TOKEN, TOKEN, OVERVIEW]);
    let requests = server.requests();
    assert_eq!(requests[2].form()[1].1, "refresh-1");
    assert_eq!(requests[2].body, requests[3].body);
    assert_eq!(requests[4].header("authorization"), Some("Bearer access-2"));

    // The new token is refused as well.
    let (session, _, server) = started(vec![
        expired(),
        json(200, tokens_json(2)),
        expired(),
        json(200, tokens_json(3)),
        json(200, some_overview()),
    ]);
    session.overview().unwrap_err();
    session.overview().unwrap();
    assert_eq!(
        server.lines()[1..],
        [OVERVIEW, TOKEN, OVERVIEW, TOKEN, OVERVIEW]
    );
}

#[test]
fn a_refused_access_token_waits_for_the_hub() {
    let (session, _, server) = started(vec![
        expired(),
        retry_after(503, 1),
        json(200, tokens_json(2)),
        json(200, some_overview()),
    ]);
    session.overview().unwrap_err();
    refresh_again(&session.overview().unwrap_err());
    assert_eq!(server.lines()[1..], [OVERVIEW, TOKEN]);
    std::thread::sleep(Duration::from_millis(1050));
    session.overview().unwrap();
    assert_eq!(server.lines()[1..], [OVERVIEW, TOKEN, TOKEN, OVERVIEW]);
}

#[test]
fn an_unknown_refresh_is_remembered_until_one_succeeds() {
    let mut short: Value = serde_json::from_str(&tokens_json(1)).unwrap();
    short["expires_in"] = value!(0);
    let server = TestServer::script(vec![
        Reply::Drop,
        retry_after(429, 1),
        retry_after(429, 1),
        json(200, short),
        json(200, some_overview()),
        retry_after(429, 1),
    ]);
    let (session, _) = restored(&server);
    let pause = || std::thread::sleep(Duration::from_millis(1050));
    let second = Some(Duration::from_secs(1));

    let (first_within, after) = refresh_again(&session.overview().unwrap_err());
    assert_eq!(after, second);
    pause();
    let error = session.overview().unwrap_err();
    let (within, after) = refresh_again(&error);
    assert_eq!(after, second);
    // The 60 seconds did not start over.
    assert!(within <= first_within - Duration::from_secs(1));
    let transient = refresh_failure::<()>(Err(error));
    assert_eq!(transient.kind, TransientKind::RateLimited);
    assert!(transient.earlier_outcome_unknown);
    // Neither do they stand still while the session waits.
    std::thread::sleep(Duration::from_millis(5));
    assert!(refresh_again(&session.overview().unwrap_err()).0 < within);
    assert_eq!(server.lines().len(), 3);

    pause();
    session.overview().unwrap();
    // The new refresh token has not been sent before.
    let after = second;
    assert_eq!(
        session.overview().unwrap_err().next_step(),
        NextStep::RetryLater { after }
    );
}

#[test]
fn a_lost_refresh_is_remembered_after_an_oauth_refusal() {
    let server = TestServer::script(vec![
        Reply::Drop,
        json(400, r#"{"error":"invalid_client"}"#),
        retry_after(429, 5),
    ]);
    let (session, store) = restored(&server);
    let error = session.overview().unwrap_err();
    assert_eq!(error.next_step(), NextStep::DoNotRetry);
    let first_within = match error {
        SessionError::Refresh {
            error: TokenError::OAuth(_),
            within: Some(within),
        } => within,
        other => panic!("{other:?}"),
    };
    assert!(first_within < Duration::from_secs(60));

    std::thread::sleep(Duration::from_millis(50));
    let error = session.overview().unwrap_err();
    let (within, after) = refresh_again(&error);
    assert_eq!(after, Some(Duration::from_secs(5)));
    // The 60 seconds did not start over.
    assert!(within <= first_within - Duration::from_millis(50));
    let transient = refresh_failure::<()>(Err(error));
    assert_eq!(transient.kind, TransientKind::RateLimited);
    assert!(transient.earlier_outcome_unknown);
    assert_eq!(server.lines(), [TOKEN, TOKEN, TOKEN]);
    assert!(store.log().is_empty());
}

#[test]
fn a_lost_refresh_is_reported_with_tokens_of_another_account() {
    let mut other: Value = serde_json::from_str(&tokens_json(1)).unwrap();
    other["account_id"] = value!("ffffffff-4455-6677-8899-aabbccddeeff");
    for (replies, lost) in [
        (vec![Reply::Drop, json(200, &other)], true),
        (vec![json(200, &other)], false),
    ] {
        let sent = replies.len();
        let server = TestServer::script(replies);
        let (session, store) = restored(&server);
        let error = session.overview().unwrap_err();
        refresh_again(&error);
        let transient = refresh_failure::<()>(Err(error));
        assert_eq!(transient.kind, TransientKind::Unreadable);
        assert_eq!(transient.earlier_outcome_unknown, lost);
        assert_eq!(server.lines().len(), sent);
        assert!(store.log().is_empty());
    }
}

#[test]
fn malformed_token_errors_do_not_end_the_login() {
    let server = TestServer::script(vec![
        json(400, r#"["invalid_grant",null]"#),
        json(200, tokens_json(1)),
        json(200, some_overview()),
    ]);
    let (session, store) = restored(&server);
    assert_eq!(
        refresh_failure(session.overview()).kind,
        TransientKind::Unreadable
    );
    assert!(store.log().is_empty());
    session.overview().unwrap();
}

#[test]
fn tokens_without_the_slot_scope_are_not_stored() {
    let mut other: Value = serde_json::from_str(&tokens_json(1)).unwrap();
    other["scope"] = value!("");
    let server = TestServer::script(vec![json(200, &other), json(200, &other)]);
    let (session, store) = restored(&server);
    refresh_failure(session.overview());
    assert!(store.log().is_empty());
}

fn refresh_failure<T: std::fmt::Debug>(result: Result<T, SessionError>) -> Transient {
    match result {
        Err(SessionError::Refresh {
            error: TokenError::Transient(t),
            ..
        }) => t,
        other => panic!("{other:?}"),
    }
}

#[test]
fn refresh_waits_as_long_as_the_hub_asks_but_at_most_an_hour() {
    for (asked, longest) in [(60, 60), (31_536_000, 3600), (u64::MAX, 3600)] {
        let server = TestServer::script(vec![retry_after(503, asked), json(200, tokens_json(1))]);
        let (session, _) = restored(&server);
        let longest = Duration::from_secs(longest);
        let first = refresh_failure(session.overview()).retry_after;
        assert_eq!(first, Some(longest));
        std::thread::sleep(Duration::from_millis(5));
        let rest = refresh_failure(session.overview()).retry_after.unwrap();
        assert!(rest < longest && rest > longest - Duration::from_secs(20));
        assert_eq!(server.lines().len(), 1);
    }
}

#[test]
fn a_late_401_shares_the_failed_refresh() {
    let both_sent = Barrier::new(2);
    let (first_done, wait_for_first) = std::sync::mpsc::channel::<()>();
    let wait_for_first = Mutex::new(wait_for_first);
    let server = TestServer::new(move |request, index| match request.path.as_str() {
        "/api/v1/app-auth/token" if index == 0 => json(200, tokens_json(1)),
        "/api/v1/app-auth/token" => problem(503, "x"),
        _ => {
            both_sent.wait();
            if index == 2 {
                // Answer only after the other request has ended with its failed refresh.
                wait_for_first
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap();
            }
            problem(401, "unauthorized")
        }
    });
    let client = server.client();
    let tokens = client
        .refresh(AppClient::Desktop, &RefreshToken::new("refresh-0".into()))
        .unwrap();
    let store = Arc::new(Store::default());
    let session = Session::start(client, AppClient::Desktop, &tokens, store).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..2 {
            let (session, done) = (&session, first_done.clone());
            scope.spawn(move || {
                refresh_failure(session.overview());
                // Nobody waits for the second one.
                done.send(()).ok();
            });
        }
    });
    let refreshes = || server.lines().iter().filter(|line| *line == TOKEN).count() - 1;
    assert_eq!(refreshes(), 1);
}

#[test]
fn tokens_that_cannot_be_stored_are_not_used() {
    let server = TestServer::script(vec![json(200, tokens_json(1)), json(200, some_overview())]);
    let (session, store) = restored(&server);
    store.fail.store(true, Ordering::Relaxed);
    for _ in 0..2 {
        assert!(matches!(session.overview(), Err(SessionError::Store(_))));
    }
    assert_eq!(server.lines(), [TOKEN]);
    store.fail.store(false, Ordering::Relaxed);
    session.overview().unwrap();
    assert_eq!(server.lines(), [TOKEN, OVERVIEW]);
    assert_eq!(store.log(), ["refresh-1"]);
}

/// Sends `THREADS` requests that all get a 401 for the old token before the refresh answers.
fn concurrent_401(refresh: fn() -> Reply) -> (Vec<Result<(), SessionError>>, usize) {
    const THREADS: usize = 6;
    let rejected = Barrier::new(THREADS);
    let server = TestServer::new(move |request, index| match request.path.as_str() {
        "/api/v1/app-auth/token" if index == 0 => json(200, tokens_json(1)),
        "/api/v1/app-auth/token" => {
            // Time for the other threads to receive their 401 and wait for this refresh.
            std::thread::sleep(Duration::from_millis(500));
            refresh()
        }
        _ if request.header("authorization") == Some("Bearer access-1") => {
            rejected.wait();
            problem(401, "unauthorized")
        }
        _ => json(200, some_overview()),
    });
    let client = server.client();
    let tokens = client
        .refresh(AppClient::Desktop, &RefreshToken::new("refresh-0".into()))
        .unwrap();
    let store = Arc::new(Store::default());
    let session = Session::start(client, AppClient::Desktop, &tokens, store).unwrap();
    let results = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS)
            .map(|_| scope.spawn(|| session.overview().map(drop)))
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let refreshes = server.lines().iter().filter(|line| *line == TOKEN).count() - 1;
    (results, refreshes)
}

#[test]
fn threads_share_one_refresh() {
    let (results, refreshes) = concurrent_401(|| json(200, tokens_json(2)));
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(refreshes, 1);
}

#[test]
fn threads_share_one_failed_refresh() {
    let (results, refreshes) = concurrent_401(|| problem(503, "x"));
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Err(SessionError::Refresh { .. }))),
        "{results:?}"
    );
    assert_eq!(refreshes, 1);
}

#[test]
fn another_account_is_not_accepted() {
    let mut other: Value = serde_json::from_str(&tokens_json(1)).unwrap();
    other["account_id"] = value!("ffffffff-4455-6677-8899-aabbccddeeff");
    let server = TestServer::script(vec![json(200, other)]);
    let (session, store) = restored(&server);
    assert!(matches!(
        session.overview(),
        Err(SessionError::Refresh { .. })
    ));
    assert!(store.log().is_empty());

    let mut other = some_overview();
    other["account_id"] = value!("ffffffff-4455-6677-8899-aabbccddeeff");
    let (session, _, _server) = started(vec![json(200, other)]);
    assert!(matches!(session.overview(), Err(SessionError::Api(_))));
}

#[test]
fn a_request_for_another_account_is_not_sent() {
    let server = TestServer::script(vec![]);
    let other = Session::restore(
        server.client(),
        AppClient::Desktop,
        Uuid::parse_str("ffffffff-4455-6677-8899-aabbccddeeff").unwrap(),
        RefreshToken::new("refresh-0".into()),
        Arc::new(Store::default()),
    );
    let (save, change) = (save(), change(encrypted("mine")));
    assert_eq!(
        (save.account_id(), change.account_id()),
        (account(), account())
    );
    for error in [
        other.save_slot(&save).unwrap_err(),
        other.replace_key_state(&change).unwrap_err(),
        // Reading the other account would tell the app to drop the new keys.
        other.confirm_key_state(&change).unwrap_err(),
    ] {
        assert_eq!(error.next_step(), NextStep::DoNotRetry);
        assert_eq!(
            error,
            SessionError::Api(ApiError::Input(InvalidInput::OtherAccount))
        );
    }
    assert_eq!(server.lines().len(), 0);
}

#[test]
fn logout_deletes_the_tokens_even_if_revocation_fails() {
    for (reply, revoked) in [(json(200, ""), true), (problem(503, "x"), false)] {
        let (session, store, server) = started(vec![reply]);
        assert_eq!(session.logout().is_ok(), revoked);
        assert_eq!(store.log(), ["refresh-1", "clear"]);
        assert_eq!(server.requests()[1].form()[0].1, "refresh-1");
        assert_eq!(session.overview(), Err(SessionError::LoginRequired));
        assert_eq!(server.lines().len(), 2);
    }
}

#[test]
fn save_succeeds() {
    let (session, _, _server) = started(vec![json(200, value!({ "generation": 6 }))]);
    assert_eq!(
        session.save_slot(&save()),
        Ok(SaveOutcome::Saved {
            generation: 6,
            observed: None
        })
    );
}

#[test]
fn lost_save_is_repeated_with_the_same_request() {
    let (session, _, server) = started(vec![Reply::Drop, json(200, value!({ "generation": 6 }))]);
    assert_eq!(
        session.save_slot(&save()),
        Ok(SaveOutcome::Saved {
            generation: 6,
            observed: None
        })
    );
    let requests = server.requests();
    assert_eq!(server.lines()[1..], [SAVE, SAVE]);
    assert_eq!(requests[1].body, requests[2].body);
    assert_eq!(
        requests[1].header("if-match"),
        requests[2].header("if-match")
    );

    // Only once.
    let (session, _, server) = started(vec![Reply::Drop, Reply::Drop]);
    assert!(matches!(
        session.save_slot(&save()),
        Err(SessionError::Unconfirmed { .. })
    ));
    assert_eq!(server.lines()[1..], [SAVE, SAVE]);
}

#[test]
fn save_with_an_old_generation_compares_the_bytes() {
    // "b25l" is the payload that `save` sends.
    let (session, _, server) = started(vec![
        problem(412, "slot_generation_mismatch"),
        slot_json(6, Some("b25l")),
    ]);
    // The key epoch of the answer is below the one of the save. The app has to see that.
    let save_in_epoch_2 = SlotSave::new(account(), slot_one(), 5, 2, b"one".to_vec()).unwrap();
    match session.save_slot(&save_in_epoch_2).unwrap() {
        SaveOutcome::Saved {
            generation: 6,
            observed: Some(slot),
        } => {
            assert_eq!((slot.generation, slot.key_epoch), (6, 1));
            assert_eq!(slot.payload.as_deref(), Some(b"one".as_slice()));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(server.lines()[1..], [SAVE, READ]);

    for payload in [Some("dHdv"), None] {
        let (session, _, server) = started(vec![
            problem(412, "slot_generation_mismatch"),
            slot_json(6, payload),
        ]);
        match session.save_slot(&save()).unwrap() {
            SaveOutcome::SlotChanged { current } => assert_eq!(current.generation, 6),
            other => panic!("{other:?}"),
        }
        assert_eq!(server.lines()[1..], [SAVE, READ]);
    }
}

#[test]
fn save_with_an_old_key_epoch_reads_the_overview() {
    let (session, _, server) = started(vec![
        problem(409, "key_epoch_mismatch"),
        json(200, overview(plain(2), [6, 3, 2], [false, true, true])),
    ]);
    match session.save_slot(&save()).unwrap() {
        SaveOutcome::KeyStateChanged { current } => assert_eq!(current.key_epoch(), 2),
        other => panic!("{other:?}"),
    }
    assert_eq!(server.lines()[1..], [SAVE, OVERVIEW]);

    let (session, _, server) = started(vec![problem(409, "request_id_reused")]);
    assert!(matches!(
        session.save_slot(&save()),
        Err(SessionError::Api(ApiError::Refused(_)))
    ));
    assert_eq!(server.lines().len(), 2);
}

#[test]
fn clear_checks_the_overview_after_a_conflict() {
    let empty_at = |generation| overview(plain(2), [generation, 2, 1], [true, true, true]);
    for (status, code, after, cleared) in [
        (412, "slot_generation_mismatch", empty_at(6), true),
        (412, "slot_generation_mismatch", empty_at(7), false),
        (
            412,
            "slot_generation_mismatch",
            overview(plain(1), [6, 2, 1], [false, true, true]),
            false,
        ),
        (409, "key_epoch_mismatch", empty_at(6), false),
    ] {
        let (session, _, server) =
            started(vec![Reply::Drop, problem(status, code), json(200, &after)]);
        let outcome = session.clear_slot(slot_one(), 5).unwrap();
        match outcome {
            ClearOutcome::Cleared {
                generation,
                observed,
            } => {
                assert!(cleared, "{after}");
                assert_eq!(generation, 6);
                let observed = observed.unwrap();
                assert_eq!(observed.key_epoch(), 2);
                assert_eq!(observed.slot(slot_one()).generation, 6);
            }
            ClearOutcome::Changed { maybe_applied, .. } => {
                assert!(!cleared && maybe_applied, "{after}");
            }
        }
        assert_eq!(server.lines()[1..], [CLEAR, CLEAR, OVERVIEW]);
    }
}

#[test]
fn key_state_change_succeeds_after_a_lost_response() {
    let (session, _, server) = started(vec![Reply::Drop, json(200, commit(2))]);
    match session.replace_key_state(&change(plain(2))).unwrap() {
        KeyStateOutcome::Committed { commit, observed } => {
            assert_eq!(commit.generations, [6, 3, 2]);
            assert_eq!(observed, None);
        }
        other => panic!("{other:?}"),
    }
    let requests = server.requests();
    assert_eq!(requests[1].body, requests[2].body);
}

#[test]
fn a_success_response_comes_without_an_observed_state() {
    let (session, _, server) = started(vec![
        json(200, value!({ "generation": 6 })),
        json(200, value!({ "generation": 7 })),
        json(200, commit(2)),
    ]);
    assert_eq!(
        session.save_slot(&save()),
        Ok(SaveOutcome::Saved {
            generation: 6,
            observed: None
        })
    );
    assert_eq!(
        session.clear_slot(slot_one(), 6),
        Ok(ClearOutcome::Cleared {
            generation: 7,
            observed: None
        })
    );
    assert!(matches!(
        session.replace_key_state(&change(plain(2))),
        Ok(KeyStateOutcome::Committed { observed: None, .. })
    ));
    assert_eq!(server.lines()[1..], [SAVE, CLEAR, KEY_STATE]);
}

/// The Hub compares the bytes of the body, so a call of the app for the same request has to send
/// the same ones, also from a copy.
#[test]
fn a_repeated_call_sends_the_same_bytes() {
    let mut state = encrypted("mine");
    state["a"] = value!({ "z": 1, "b": [1.5, "\u{e9}"] });
    let (save, change) = (save(), change(state));
    let (session, _, server) = started((0..8).map(|_| Reply::Drop).collect());
    for _ in 0..2 {
        session.save_slot(&save.clone()).unwrap_err();
    }
    for _ in 0..2 {
        session.replace_key_state(&change.clone()).unwrap_err();
    }
    let requests = server.requests();
    let sent = |line: &str| -> Vec<_> { requests.iter().filter(|r| r.line() == line).collect() };
    for line in [SAVE, KEY_STATE] {
        let sent = sent(line);
        assert_eq!(sent.len(), 4, "{line}");
        for request in &sent {
            assert_eq!(request.body, sent[0].body, "{line}");
            assert_eq!(request.header("if-match"), sent[0].header("if-match"));
        }
    }
}

#[test]
fn a_write_repeated_after_a_refresh_sends_the_same_bytes() {
    let (save, change) = (save(), change(encrypted("mine")));
    // The 401 answers the first sending, or the repetition after a lost response.
    for lost in [0, 1] {
        let script = |done: Value| {
            let mut replies: Vec<_> = (0..lost).map(|_| Reply::Drop).collect();
            replies.push(problem(401, "unauthorized"));
            replies.push(json(200, tokens_json(2)));
            replies.push(json(200, done));
            replies
        };
        let (saving, _, saves) = started(script(value!({ "generation": 6 })));
        saving.save_slot(&save).unwrap();
        let (changing, _, changes) = started(script(commit(2)));
        changing.replace_key_state(&change).unwrap();
        for (server, line) in [(saves, SAVE), (changes, KEY_STATE)] {
            let requests = server.requests();
            let sent: Vec<_> = requests.iter().filter(|r| r.line() == line).collect();
            assert_eq!(sent.len(), lost + 2, "{line}");
            let (first, last) = (sent[0], sent[lost + 1]);
            assert_eq!(first.header("authorization"), Some("Bearer access-1"));
            assert_eq!(last.header("authorization"), Some("Bearer access-2"));
            assert_eq!(first.header("if-match").is_some(), line == SAVE);
            for request in sent {
                assert_eq!(request.body, first.body, "{line}");
                assert_eq!(request.header("if-match"), first.header("if-match"));
            }
        }
    }
}

fn encrypted(nonce: &str) -> Value {
    value!({ "v": 1, "mode": "encrypted", "key_epoch": 2, "password_wrap": { "nonce": nonce } })
}

#[test]
fn encrypted_change_is_confirmed_by_the_key_state() {
    for (nonce, committed) in [("mine", true), ("theirs", false)] {
        // The slots may have been saved again since.
        let now = overview(encrypted(nonce), [9, 3, 2], [false, true, true]);
        let (session, _, server) = started(vec![
            problem(409, "account_revision_mismatch"),
            json(200, now),
        ]);
        let outcome = session
            .replace_key_state(&change(encrypted("mine")))
            .unwrap();
        match outcome {
            KeyStateOutcome::Committed { commit, observed } => {
                assert!(committed);
                // What the change gave to the slots, and what they have now.
                assert_eq!(commit.generations, [6, 3, 2]);
                assert_eq!(observed.unwrap().slots[0].generation, 9);
            }
            KeyStateOutcome::Superseded { maybe_applied, .. } => {
                assert!(!committed && !maybe_applied);
            }
        }
        assert_eq!(server.lines()[1..], [KEY_STATE, OVERVIEW]);
    }
}

/// Whether the first response is lost, and what `maybe_applied` has to be then.
const LOST: [bool; 2] = [false, true];

fn lost_first(lost: bool, then: Vec<Reply>) -> Vec<Reply> {
    lost.then_some(Reply::Drop)
        .into_iter()
        .chain(then)
        .collect()
}

#[test]
fn a_refused_clear_tells_whether_it_may_have_happened() {
    let filled = || json(200, overview(plain(1), [7, 2, 1], [false, true, true]));
    for lost in LOST {
        for refusal in [problem(412, "slot_generation_mismatch"), conflict()] {
            let (session, _, server) = started(lost_first(lost, vec![refusal, filled()]));
            match session.clear_slot(slot_one(), 5).unwrap() {
                ClearOutcome::Changed {
                    current,
                    maybe_applied,
                } => {
                    assert_eq!(current.slot(slot_one()).generation, 7);
                    assert_eq!(maybe_applied, lost);
                }
                other => panic!("{other:?}"),
            }
            assert_eq!(server.lines().len(), if lost { 4 } else { 3 });
        }
    }
}

#[test]
fn a_refused_change_tells_whether_it_may_have_happened() {
    for lost in LOST {
        for (sent, now) in [
            (encrypted("mine"), encrypted("theirs")),
            (plain(2), plain(3)),
        ] {
            let now = json(200, overview(now, [7, 4, 3], [false, true, true]));
            let (session, _, server) = started(lost_first(lost, vec![conflict(), now]));
            match session.replace_key_state(&change(sent)).unwrap() {
                KeyStateOutcome::Superseded { maybe_applied, .. } => {
                    assert_eq!(maybe_applied, lost);
                }
                other => panic!("{other:?}"),
            }
            assert_eq!(server.lines().len(), if lost { 4 } else { 3 });
        }
    }
}

/// The Hub did not carry out a request that it answered with 401.
#[test]
fn a_write_refused_after_a_refresh_did_not_happen() {
    let script = || {
        vec![
            expired(),
            json(200, tokens_json(2)),
            conflict(),
            json(200, overview(plain(3), [7, 4, 3], [false, true, true])),
        ]
    };
    let (session, _, server) = started(script());
    assert!(matches!(
        session.replace_key_state(&change(plain(2))),
        Ok(KeyStateOutcome::Superseded {
            maybe_applied: false,
            ..
        })
    ));
    assert_eq!(server.lines()[1..], [KEY_STATE, TOKEN, KEY_STATE, OVERVIEW]);
    let (session, _, server) = started(script());
    assert!(matches!(
        session.clear_slot(slot_one(), 5),
        Ok(ClearOutcome::Changed {
            maybe_applied: false,
            ..
        })
    ));
    assert_eq!(server.lines()[1..], [CLEAR, TOKEN, CLEAR, OVERVIEW]);
}

#[test]
fn confirming_does_not_rule_out_that_the_change_happened() {
    let now = overview(encrypted("theirs"), [7, 4, 3], [false, true, true]);
    let (session, _, server) = started(vec![json(200, now)]);
    assert!(matches!(
        session.confirm_key_state(&change(encrypted("mine"))),
        Ok(KeyStateOutcome::Superseded {
            maybe_applied: true,
            ..
        })
    ));
    assert_eq!(server.lines()[1..], [OVERVIEW]);
}

#[test]
fn confirming_returns_the_account_it_read() {
    let now = overview(encrypted("mine"), [9, 3, 2], [false, true, true]);
    let (session, _, server) = started(vec![json(200, now)]);
    match session
        .confirm_key_state(&change(encrypted("mine")))
        .unwrap()
    {
        KeyStateOutcome::Committed { commit, observed } => {
            let observed = observed.unwrap();
            assert_eq!(commit.generations, [6, 3, 2]);
            assert_eq!(observed.slots[0].generation, 9);
            assert_eq!(observed.account_revision, commit.account_revision);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(server.lines()[1..], [OVERVIEW]);
}

#[test]
fn plain_change_is_confirmed_by_the_slot_bytes() {
    for (payload, committed) in [("b25l", true), ("dHdv", false)] {
        let server = TestServer::new(move |request, _| {
            let empty = |slot: u8| {
                json(
                    200,
                    value!({ "slot": slot, "generation": 3, "key_epoch": 2, "saved_at": null, "payload": null }),
                )
            };
            match request.line().as_str() {
                TOKEN => json(200, tokens_json(1)),
                OVERVIEW => json(200, overview(plain(2), [6, 3, 2], [false, true, true])),
                READ => slot_json(6, Some(payload)),
                line if line.ends_with('2') => empty(2),
                line if line.ends_with('3') => empty(3),
                _ => problem(409, "key_epoch_mismatch"),
            }
        });
        let (session, _) = restored(&server);
        let outcome = session.replace_key_state(&change(plain(2))).unwrap();
        match outcome {
            KeyStateOutcome::Committed { observed, .. } => {
                assert!(committed);
                assert_eq!(observed.unwrap().key_epoch(), 2);
            }
            KeyStateOutcome::Superseded { maybe_applied, .. } => {
                assert!(!committed && !maybe_applied);
            }
        }
        // The first difference decides.
        assert_eq!(server.lines().len(), if committed { 6 } else { 4 });
    }
}

type Write = fn(&Session) -> Result<(), SessionError>;
type Script = fn() -> Vec<Reply>;

const WRITES: [Write; 3] = [
    |s| s.save_slot(&save()).map(drop),
    |s| s.clear_slot(slot_one(), 5).map(drop),
    |s| s.replace_key_state(&change(plain(2))).map(drop),
];

/// Runs each kind of write with a lost first response. Returns the causes that kept the outcome
/// open, after checking the next step and the number of requests.
fn causes_after_a_loss(replies: Script, after: Option<u64>, requests: usize) -> Vec<SessionError> {
    WRITES
        .iter()
        .map(|write| {
            let mut script = vec![Reply::Drop];
            script.extend(replies());
            let (session, _, server) = started(script);
            let error = write(&session).unwrap_err();
            let after = after.map(Duration::from_secs);
            assert_eq!(error.next_step(), NextStep::ConfirmOutcome { after });
            assert_eq!(server.lines().len() - 1, requests, "{:?}", server.lines());
            match error {
                SessionError::Unconfirmed { kind, cause } => {
                    // Also if the repetition was refused with a conflict.
                    assert_eq!(kind, UnconfirmedKind::NoResponse);
                    *cause
                }
                other => panic!("{other:?}"),
            }
        })
        .collect()
}

fn conflict() -> Reply {
    problem(409, "key_epoch_mismatch")
}

fn expired() -> Reply {
    problem(401, "unauthorized")
}

fn invalid_grant() -> Reply {
    json(400, r#"{"error":"invalid_grant"}"#)
}

#[test]
fn a_lost_write_stays_unconfirmed_when_the_repetition_fails() {
    for cause in causes_after_a_loss(|| vec![retry_after(429, 9)], Some(9), 2) {
        assert!(matches!(cause, SessionError::Api(ApiError::Transient(_))));
    }
    // The repetition needs a new token and gets none.
    for cause in causes_after_a_loss(|| vec![expired(), retry_after(429, 9)], Some(9), 3) {
        assert!(matches!(cause, SessionError::Refresh { .. }));
    }
    for cause in causes_after_a_loss(|| vec![expired(), invalid_grant()], None, 3) {
        assert_eq!(cause, SessionError::LoginRequired);
    }
}

#[test]
fn a_lost_write_stays_unconfirmed_when_the_repetition_is_refused() {
    let status = |cause: SessionError| match cause {
        SessionError::Api(ApiError::Refused(problem)) => problem.status,
        other => panic!("{other:?}"),
    };
    for cause in causes_after_a_loss(|| vec![problem(403, "forbidden")], None, 2) {
        assert_eq!(status(cause), 403);
    }
    // The new token is refused as well.
    let twice: Script = || vec![expired(), json(200, tokens_json(2)), expired()];
    for cause in causes_after_a_loss(twice, None, 4) {
        assert_eq!(cause.next_step(), NextStep::DoNotRetry);
        assert_eq!(status(cause), 401);
    }
}

#[test]
fn a_lost_write_stays_unconfirmed_when_reading_again_fails() {
    for cause in causes_after_a_loss(|| vec![conflict(), retry_after(429, 9)], Some(9), 3) {
        assert!(matches!(cause, SessionError::Api(ApiError::Transient(_))));
    }
    let refresh: Script = || vec![conflict(), expired(), retry_after(503, 9)];
    for cause in causes_after_a_loss(refresh, Some(9), 4) {
        assert!(matches!(cause, SessionError::Refresh { .. }));
    }
    let login: Script = || vec![conflict(), expired(), invalid_grant()];
    for cause in causes_after_a_loss(login, None, 4) {
        assert_eq!(cause, SessionError::LoginRequired);
    }

    // The same after 412, which only the slot writes know.
    for write in &WRITES[..2] {
        let (session, _, _server) = started(vec![
            Reply::Drop,
            problem(412, "slot_generation_mismatch"),
            expired(),
            problem(503, "x"),
        ]);
        match write(&session) {
            Err(SessionError::Unconfirmed { kind, cause }) => {
                assert_eq!(kind, UnconfirmedKind::NoResponse);
                assert!(matches!(*cause, SessionError::Refresh { .. }));
            }
            other => panic!("{other:?}"),
        }
    }
}

fn kind(error: &SessionError) -> UnconfirmedKind {
    match error {
        SessionError::Unconfirmed { kind, .. } => *kind,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_conflict_that_cannot_be_read_again_keeps_its_kind() {
    let slot_conflict = || problem(412, "slot_generation_mismatch");
    let [save, clear, replace] = WRITES;
    for (write, refusal, expected) in [
        (
            save,
            slot_conflict as fn() -> Reply,
            UnconfirmedKind::SlotConflict,
        ),
        (save, conflict, UnconfirmedKind::AccountConflict),
        (clear, slot_conflict, UnconfirmedKind::SlotConflict),
        (clear, conflict, UnconfirmedKind::AccountConflict),
        (replace, conflict, UnconfirmedKind::AccountConflict),
    ] {
        let (session, _, server) = started(vec![refusal(), retry_after(503, 9)]);
        let error = write(&session).unwrap_err();
        assert_eq!(kind(&error), expected);
        let after = Some(Duration::from_secs(9));
        assert_eq!(error.next_step(), NextStep::ConfirmOutcome { after });
        assert_eq!(server.lines().len(), 3);

        // The first sending may have been carried out.
        let (session, _, server) = started(vec![Reply::Drop, refusal(), retry_after(503, 9)]);
        let error = write(&session).unwrap_err();
        assert_eq!(kind(&error), UnconfirmedKind::NoResponse);
        assert_eq!(server.lines().len(), 4);
    }
}

#[test]
fn a_plain_change_keeps_its_kind_when_a_slot_cannot_be_read() {
    let now = || json(200, overview(plain(2), [6, 3, 2], [false, true, true]));
    let (session, _, server) = started(vec![conflict(), now(), retry_after(503, 9)]);
    let error = session.replace_key_state(&change(plain(2))).unwrap_err();
    assert_eq!(kind(&error), UnconfirmedKind::AccountConflict);
    assert_eq!(server.lines()[1..], [KEY_STATE, OVERVIEW, READ]);
}

#[test]
fn confirming_does_not_claim_to_know_the_answer_to_the_write() {
    let (session, _, _server) = started(vec![retry_after(503, 9)]);
    let error = session.confirm_key_state(&change(plain(2))).unwrap_err();
    assert_eq!(kind(&error), UnconfirmedKind::NotRead);
}

#[test]
fn every_write_with_an_unknown_outcome_is_unconfirmed() {
    let replies: [fn() -> Reply; 4] = [
        || retry_after(503, 9),
        || json(302, ""),
        || json(200, "{}"),
        || json(204, ""),
    ];
    for write in WRITES {
        for reply in replies {
            let (session, _, server) = started(vec![reply()]);
            let error = write(&session).unwrap_err();
            assert!(matches!(error.next_step(), NextStep::ConfirmOutcome { .. }));
            assert_eq!(kind(&error), UnconfirmedKind::NoResponse);
            assert_eq!(server.lines().len(), 2);
        }
        // The Hub did not carry out a request it had no time for.
        let (session, _, _server) = started(vec![retry_after(429, 9)]);
        let error = write(&session).unwrap_err();
        let after = Some(Duration::from_secs(9));
        assert_eq!(error.next_step(), NextStep::RetryLater { after });
        assert!(matches!(error, SessionError::Api(ApiError::Transient(_))));
    }
}

#[test]
fn a_refusal_without_a_loss_is_returned_as_it_is() {
    for write in WRITES {
        let (session, _, _server) = started(vec![problem(403, "forbidden")]);
        let error = write(&session).unwrap_err();
        assert!(matches!(error, SessionError::Api(ApiError::Refused(_))));
        assert_eq!(error.next_step(), NextStep::DoNotRetry);
    }
}

#[test]
fn a_redirected_write_is_sent_once_even_if_the_body_breaks() {
    for write in WRITES {
        let (session, _, server) = started(vec![Reply::Truncated {
            status: 307,
            headers: vec![("Location", "http://127.0.0.1:1/".into())],
        }]);
        match write(&session).unwrap_err() {
            SessionError::Unconfirmed { cause, .. } => assert!(matches!(
                *cause,
                SessionError::Api(ApiError::Transient(t))
                    if t.kind == TransientKind::Unreadable && t.status == Some(307)
            )),
            other => panic!("{other:?}"),
        }
        assert_eq!(server.lines().len(), 2);
    }
}
