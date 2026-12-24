//! What happens after a port was closed.
//!
//! The system may give a closed port to the next listener. These tests therefore do not run in the
//! same process as tests that open servers, and only one of them runs at a time.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use tasty_account_hub::{
    ApiError, AppClient, DesktopLogin, HubClient, HubUrl, LoginError, NextStep, RefreshToken,
    Session, SessionError, SlotId, StoreError, TokenError, TokenSet, TokenStore, TransientKind,
    UnconfirmedKind, Uuid,
};

const ACCOUNT: &str = "00112233-4455-6677-8899-aabbccddeeff";

fn one_at_a_time() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

struct NoStore;

impl TokenStore for NoStore {
    fn save(&self, _: &TokenSet) -> Result<(), StoreError> {
        Ok(())
    }

    fn clear(&self) {}
}

fn session(hub: &str) -> Session {
    Session::restore(
        HubClient::new(HubUrl::parse(hub).unwrap()).unwrap(),
        AppClient::Desktop,
        Uuid::parse_str(ACCOUNT).unwrap(),
        RefreshToken::new("refresh-0".into()),
        Arc::new(NoStore),
    )
}

/// Answers one request with each of `bodies`. Then reads one more, closes the port and only after
/// that drops the connection.
fn hub_that_goes_away(bodies: Vec<String>) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let hub = std::thread::spawn(move || {
        for body in bodies {
            let mut stream = accept(&listener);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        let stream = accept(&listener);
        drop(listener);
        drop(stream);
    });
    (url, hub)
}

/// Accepts a connection and reads its request.
fn accept(listener: &TcpListener) -> TcpStream {
    let (stream, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(&stream);
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let line = line.trim_end().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    reader.read_exact(&mut vec![0; length]).unwrap();
    stream
}

/// The address and the state of a login.
fn callback(login: &DesktopLogin) -> (String, String) {
    let url = url::Url::parse(login.authorize_url()).unwrap();
    let value = |name: &str| url.query_pairs().find(|(n, _)| n == name).unwrap().1;
    let redirect = url::Url::parse(&value("redirect_uri")).unwrap();
    (
        format!("127.0.0.1:{}", redirect.port().unwrap()),
        value("state").into_owned(),
    )
}

fn login() -> DesktopLogin {
    DesktopLogin::start(&HubUrl::parse("https://hub.example.test").unwrap()).unwrap()
}

#[test]
fn a_finished_login_closes_the_port() {
    let _guard = one_at_a_time();
    let login = login();
    let (authority, state) = callback(&login);
    let result = std::thread::spawn(move || login.wait());
    let mut stream = TcpStream::connect(&authority).unwrap();
    write!(
        stream,
        "GET /callback?code=c&state={state} HTTP/1.1\r\nHost: {authority}\r\n\r\n"
    )
    .unwrap();
    result.join().unwrap().unwrap();
    assert!(TcpStream::connect(&authority).is_err());
}

#[test]
fn cancelling_closes_the_port() {
    let _guard = one_at_a_time();
    let login = login();
    let (authority, _) = callback(&login);
    let cancel = login.cancel_handle();
    let result = std::thread::spawn(move || login.wait());
    cancel.cancel();
    assert!(matches!(result.join().unwrap(), Err(LoginError::Cancelled)));
    assert!(TcpStream::connect(&authority).is_err());
}

#[test]
fn an_unknown_refresh_is_remembered_when_the_hub_goes_away() {
    let _guard = one_at_a_time();
    let (url, hub) = hub_that_goes_away(vec![]);
    let session = session(&url);
    let mut last = Duration::from_secs(60);
    for _ in 0..3 {
        let error = session.overview().unwrap_err();
        match error.next_step() {
            NextStep::RefreshAgain {
                within,
                after: None,
            } => {
                assert!(within < last && within > Duration::from_secs(30));
                last = within;
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            error,
            SessionError::Refresh { error: TokenError::Transient(t), .. }
                if t.kind == TransientKind::NotConnected && t.earlier_outcome_unknown
        ));
    }
    hub.join().unwrap();
}

#[test]
fn a_lost_write_stays_unconfirmed_when_the_hub_goes_away() {
    let _guard = one_at_a_time();
    let tokens = serde_json::json!({
        "access_token": "access-1",
        "token_type": "Bearer",
        "expires_in": 3600,
        "refresh_token": "refresh-1",
        "scope": "settings-slots",
        "account_id": ACCOUNT
    });
    let (url, hub) = hub_that_goes_away(vec![tokens.to_string()]);
    match session(&url).clear_slot(SlotId::new(1).unwrap(), 5) {
        Err(SessionError::Unconfirmed { kind, cause }) => {
            assert_eq!(kind, UnconfirmedKind::NoResponse);
            assert!(matches!(
                *cause,
                SessionError::Api(ApiError::Transient(t)) if t.kind == TransientKind::NotConnected
            ));
        }
        other => panic!("{other:?}"),
    }
    hub.join().unwrap();
}
