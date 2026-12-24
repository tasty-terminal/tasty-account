use std::time::Duration;

use tasty_account_hub::{
    AppClient, CallbackOutcome, DeviceName, HubUrl, InvalidInput, LoginAttempt, LoginGrant,
    OAuthErrorCode, RefreshToken, TokenError, TransientKind,
};

use crate::server::{ACCOUNT, Reply, TestServer, json, rate_limited, tokens_json};

const REDIRECT: &str = "io.github.tasty-terminal.tasty:/hub-auth";

fn grant(server: &TestServer) -> LoginGrant {
    let mut attempt = LoginAttempt::android(&HubUrl::parse(server.url()).unwrap()).unwrap();
    let url = url::Url::parse(attempt.authorize_url()).unwrap();
    let state = url.query_pairs().find(|(n, _)| n == "state").unwrap().1;
    match attempt.check_callback(&format!("{REDIRECT}?code=c%26d&state={state}")) {
        CallbackOutcome::Approved(grant) => grant,
        other => panic!("{other:?}"),
    }
}

fn refresh(server: &TestServer) -> Result<tasty_account_hub::TokenSet, TokenError> {
    server
        .client()
        .refresh(AppClient::Desktop, &RefreshToken::new("r+/=".into()))
}

fn transient(result: Result<impl std::fmt::Debug, TokenError>) -> tasty_account_hub::Transient {
    match result {
        Err(TokenError::Transient(t)) => t,
        other => panic!("{other:?}"),
    }
}

#[test]
fn code_exchange_sends_the_form_and_returns_the_tokens() {
    let server = TestServer::script(vec![json(200, tokens_json(1)), json(200, tokens_json(2))]);
    let grant = grant(&server);
    let name = DeviceName::new("작업용 노트북").unwrap();
    let tokens = server.client().exchange_code(&grant, Some(&name)).unwrap();
    assert_eq!(tokens.access_token.expose(), "access-1");
    assert_eq!(tokens.refresh_token.expose(), "refresh-1");
    assert_eq!(tokens.expires_in, Duration::from_secs(3600));
    assert_eq!(tokens.scope, "settings-slots");
    assert_eq!(tokens.account_id.to_string(), ACCOUNT);
    assert!(!format!("{tokens:?}").contains("access-1"));
    assert!(!format!("{tokens:?}").contains("refresh-1"));

    server.client().exchange_code(&grant, None).unwrap();
    let requests = server.requests();
    assert_eq!(requests[0].line(), "POST /api/v1/app-auth/token");
    assert_eq!(
        requests[0].header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(requests[0].header("authorization"), None);
    let form = requests[0].form();
    let names: Vec<_> = form.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "grant_type",
            "code",
            "redirect_uri",
            "client_id",
            "code_verifier",
            "device_name"
        ]
    );
    assert_eq!(form[0].1, "authorization_code");
    assert_eq!(form[1].1, "c&d");
    assert_eq!(form[2].1, REDIRECT);
    assert_eq!(form[3].1, "tasty-android");
    assert_eq!(form[4].1.len(), 43);
    assert_eq!(form[5].1, "작업용 노트북");
    assert_eq!(requests[1].form().len(), 5);
}

/// The Hub does not use up the code when it refuses the name.
#[test]
fn a_grant_can_be_sent_again_with_another_name() {
    let refused = json(400, r#"{"error":"invalid_request"}"#);
    let server = TestServer::script(vec![refused, json(200, tokens_json(1))]);
    let (client, grant) = (server.client(), grant(&server));
    let exchange = |name| client.exchange_code(&grant, Some(&DeviceName::new(name).unwrap()));
    match exchange("first") {
        Err(TokenError::OAuth(e)) => assert_eq!(e.code, OAuthErrorCode::InvalidRequest),
        other => panic!("{other:?}"),
    }
    exchange("second").unwrap();
    let forms: Vec<_> = server.requests().iter().map(|r| r.form()).collect();
    assert_eq!(forms[0][..5], forms[1][..5]);
    assert_eq!((&*forms[0][5].1, &*forms[1][5].1), ("first", "second"));
}

#[test]
fn refresh_and_revoke_send_their_forms() {
    let server = TestServer::script(vec![json(200, tokens_json(2)), json(200, "")]);
    assert_eq!(
        refresh(&server).unwrap().refresh_token.expose(),
        "refresh-2"
    );
    server
        .client()
        .revoke(AppClient::Desktop, "refresh-2")
        .unwrap();
    let requests = server.requests();
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        requests[0].form(),
        [
            pair("grant_type", "refresh_token"),
            pair("refresh_token", "r+/="),
            pair("client_id", "tasty-desktop")
        ]
    );
    assert_eq!(requests[1].line(), "POST /api/v1/app-auth/revoke");
    assert_eq!(
        requests[1].form(),
        [
            pair("token", "refresh-2"),
            pair("client_id", "tasty-desktop")
        ]
    );
}

#[test]
fn oauth_errors_are_typed() {
    for (error, code) in [
        ("invalid_request", OAuthErrorCode::InvalidRequest),
        ("invalid_client", OAuthErrorCode::InvalidClient),
        ("invalid_grant", OAuthErrorCode::InvalidGrant),
        (
            "unsupported_grant_type",
            OAuthErrorCode::UnsupportedGrantType,
        ),
        ("new_error", OAuthErrorCode::Other("new_error".into())),
    ] {
        let server = TestServer::script(vec![json(400, serde_json::json!({ "error": error }))]);
        let failure = refresh(&server).unwrap_err();
        assert_eq!(failure.is_invalid_grant(), error == "invalid_grant");
        match failure {
            TokenError::OAuth(e) => assert_eq!(e.code, code),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn other_failures_are_transient() {
    let grant = r#"{"error":"invalid_grant"}"#;
    for (status, body, kind) in [
        (400, "<html>", TransientKind::Unreadable),
        (401, grant, TransientKind::Unreadable),
        (302, "", TransientKind::Unreadable),
        (404, "", TransientKind::Unreadable),
        (500, grant, TransientKind::Server),
        (503, "", TransientKind::Server),
        (200, "{}", TransientKind::Unreadable),
    ] {
        let server = TestServer::script(vec![json(status, body)]);
        let t = transient(refresh(&server));
        assert_eq!((t.kind, t.status), (kind, Some(status)), "{status} {body}");
    }

    let server = TestServer::script(vec![Reply::Send {
        status: 429,
        headers: vec![("Retry-After", "7".into())],
        body: String::new(),
    }]);
    let t = transient(refresh(&server));
    assert_eq!(t.kind, TransientKind::RateLimited);
    assert_eq!(t.retry_after, Some(Duration::from_secs(7)));
    assert!(!t.outcome_unknown());

    let server = TestServer::script(vec![Reply::Drop]);
    let t = transient(refresh(&server));
    assert_eq!(t.kind, TransientKind::ResponseLost);
    assert!(t.outcome_unknown());
}

#[test]
fn a_rate_limit_of_a_token_request_needs_no_readable_body() {
    let (replies, waits): (Vec<_>, Vec<_>) = rate_limited().into_iter().unzip();
    let server = TestServer::script(replies);
    for after in waits {
        let t = transient(refresh(&server));
        assert_eq!((t.kind, t.status), (TransientKind::RateLimited, Some(429)));
        assert_eq!(t.retry_after, after);
        assert!(!t.outcome_unknown());
    }
}

#[test]
fn refused_connection_means_not_sent() {
    // The system does not give port 1 to a listener that asks for any free port, so no server of
    // another test can have it.
    let hub = HubUrl::parse("http://127.0.0.1:1").unwrap();
    let client = tasty_account_hub::HubClient::new(hub).unwrap();
    let t = transient(client.revoke(AppClient::Desktop, "t"));
    assert_eq!(t.kind, TransientKind::NotConnected);
    assert!(!t.outcome_unknown());
}

#[test]
fn token_responses_of_another_form_are_not_accepted() {
    let good: serde_json::Value = serde_json::from_str(&tokens_json(1)).unwrap();
    for (field, value) in [
        ("token_type", serde_json::json!("mac")),
        ("access_token", serde_json::json!("")),
        ("refresh_token", serde_json::Value::Null),
        ("expires_in", serde_json::json!(-1)),
        ("scope", serde_json::json!("")),
        ("scope", serde_json::json!("settings-slots-read other")),
        ("scope", serde_json::Value::Null),
        (
            "account_id",
            serde_json::json!("00112233445566778899AABBCCDDEEFF"),
        ),
    ] {
        let mut body = good.clone();
        body[field] = value;
        let server = TestServer::script(vec![json(200, body)]);
        assert_eq!(
            transient(refresh(&server)).kind,
            TransientKind::Unreadable,
            "{field}"
        );
    }
}

#[test]
fn https_client_can_be_built() {
    let hub = HubUrl::parse("https://hub.example.test").unwrap();
    assert!(tasty_account_hub::HubClient::new(hub).is_ok());
}

#[test]
fn localhost_reaches_the_loopback_server() {
    let server = TestServer::script(vec![json(200, "")]);
    let hub = HubUrl::parse(&server.url().replace("127.0.0.1", "localhost")).unwrap();
    let client = tasty_account_hub::HubClient::new(hub).unwrap();
    client.revoke(AppClient::Desktop, "t").unwrap();
}

#[test]
fn device_name_length() {
    assert!(DeviceName::new("가".repeat(64)).is_ok());
    assert_eq!(
        DeviceName::new("a".repeat(65)),
        Err(InvalidInput::DeviceName)
    );
    assert_eq!(DeviceName::new(""), Err(InvalidInput::DeviceName));
}

/// The characters are written out as in the specification, not taken from the code.
#[test]
fn device_name_characters() {
    let refused = [
        '\u{0}'..='\u{1f}',
        '\u{7f}'..='\u{9f}',
        '\u{2028}'..='\u{2029}',
        '\u{61c}'..='\u{61c}',
        '\u{200e}'..='\u{200f}',
        '\u{202a}'..='\u{202e}',
        '\u{2066}'..='\u{2069}',
    ];
    let spaces = [
        ' '..=' ',
        '\u{a0}'..='\u{a0}',
        '\u{1680}'..='\u{1680}',
        '\u{2000}'..='\u{200a}',
        '\u{202f}'..='\u{202f}',
        '\u{205f}'..='\u{205f}',
        '\u{3000}'..='\u{3000}',
    ];
    for c in '\0'..=char::MAX {
        let inside = DeviceName::new(format!("a{c}b")).err();
        let around = [c.to_string(), format!("{c}a"), format!("a{c}")];
        let around = around.map(|name| DeviceName::new(name).err());
        let (for_inside, for_around) = if refused.iter().any(|r| r.contains(&c)) {
            let error = Some(InvalidInput::DeviceNameCharacter);
            (error, error)
        } else if spaces.iter().any(|r| r.contains(&c)) {
            (None, Some(InvalidInput::DeviceNameSpace))
        } else {
            (None, None)
        };
        assert_eq!(inside, for_inside, "U+{:04X} inside", u32::from(c));
        assert_eq!(around, [for_around; 3], "U+{:04X} around", u32::from(c));
    }
}

#[test]
fn additional_scopes_are_accepted() {
    let mut body: serde_json::Value = serde_json::from_str(&tokens_json(1)).unwrap();
    body["scope"] = serde_json::json!("other settings-slots");
    let server = TestServer::script(vec![json(200, body)]);
    assert_eq!(refresh(&server).unwrap().scope, "other settings-slots");
}

#[test]
fn overload_is_recognized_by_its_headers() {
    for status in [429, 503] {
        let headers = || vec![("Retry-After", "7".to_owned())];
        let server = TestServer::script(vec![
            Reply::Truncated {
                status,
                headers: headers(),
            },
            Reply::Send {
                status,
                headers: headers(),
                body: "x".repeat(1024 * 1024),
            },
        ]);
        for _ in 0..2 {
            let t = transient(refresh(&server));
            assert_eq!(t.status, Some(status));
            assert_eq!(t.retry_after, Some(Duration::from_secs(7)));
        }
    }
}

#[test]
fn responses_above_the_limit_are_not_read() {
    let mut body: serde_json::Value = serde_json::from_str(&tokens_json(1)).unwrap();
    body["filler"] = serde_json::json!("x".repeat(300 * 1024));
    let server = TestServer::script(vec![json(200, body)]);
    assert_eq!(transient(refresh(&server)).kind, TransientKind::Unreadable);
}
