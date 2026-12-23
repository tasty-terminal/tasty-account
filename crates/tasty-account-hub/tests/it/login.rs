use std::io::{Read, Write};
use std::net::TcpStream;
use std::thread::JoinHandle;
use std::time::Duration;

use tasty_account_hub::{
    DesktopLogin, HubClient, HubUrl, LoginError, LoginGrant, LoginPage, LoginPages, TokenError,
};

use crate::server::{TestServer, json, tokens_json};

struct Running {
    authority: String,
    state: String,
    result: JoinHandle<Result<LoginGrant, LoginError>>,
}

fn run(login: DesktopLogin) -> Running {
    let url = url::Url::parse(login.authorize_url()).unwrap();
    let value = |name: &str| url.query_pairs().find(|(n, _)| n == name).unwrap().1;
    let redirect = url::Url::parse(&value("redirect_uri")).unwrap();
    assert_eq!(value("client_id"), "tasty-desktop");
    assert_eq!(redirect.path(), "/callback");
    Running {
        authority: format!("127.0.0.1:{}", redirect.port().unwrap()),
        state: value("state").into_owned(),
        result: std::thread::spawn(move || login.wait()),
    }
}

fn start_at(hub: &str) -> DesktopLogin {
    DesktopLogin::start(&HubUrl::parse(hub).unwrap()).unwrap()
}

fn start() -> DesktopLogin {
    start_at("https://hub.example.test")
}

impl Running {
    fn raw(&self, request: &str) -> String {
        let mut stream = TcpStream::connect(&self.authority).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    fn get(&self, target: &str) -> String {
        self.raw(&format!(
            "GET {target} HTTP/1.1\r\nHost: {}\r\n\r\n",
            self.authority
        ))
    }
}

#[test]
fn callback_gives_a_grant_that_can_be_exchanged() {
    let pages = LoginPages {
        approved: LoginPage {
            title: "완료".into(),
            message: "창을 닫으세요".into(),
        },
        ..LoginPages::default()
    };
    let server = TestServer::script(vec![json(200, tokens_json(1))]);
    let running = run(start_at(server.url()).with_pages(pages));
    let response = running.get(&format!("/callback?code=the-code&state={}", running.state));
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
    assert!(response.contains("<h1>완료</h1>"));
    assert!(response.contains("Cache-Control: no-store"));
    assert!(!response.contains("the-code"));
    let authority = running.authority.clone();
    let grant = running.result.join().unwrap().unwrap();

    server.client().exchange_code(&grant, None).unwrap();
    let form = server.requests()[0].form();
    assert_eq!(form[1].1, "the-code");
    assert_eq!(form[2].1, format!("http://{authority}/callback"));
}

#[test]
fn other_requests_do_not_end_the_wait() {
    let running = run(start());
    // A spare connection that never sends anything, and one that sends half a request.
    let _silent = TcpStream::connect(&running.authority).unwrap();
    let mut half = TcpStream::connect(&running.authority).unwrap();
    half.write_all(b"GET /callback?co").unwrap();

    let s = running.state.clone();
    let good = format!("/callback?code=c&state={s}");
    let status = |response: String| response[9..12].to_owned();
    assert_eq!(status(running.get("/favicon.ico")), "404");
    assert_eq!(status(running.get("/callback?code=c&state=wrong")), "400");
    assert_eq!(status(running.get("/callback")), "400");
    assert_eq!(
        status(running.get(&format!("/callback/x?code=c&state={s}"))),
        "404"
    );
    let a = &running.authority;
    for (request, expected) in [
        (format!("POST {good} HTTP/1.1\r\nHost: {a}\r\n\r\n"), "405"),
        (
            format!("GET {good} HTTP/1.1\r\nHost: evil.test\r\n\r\n"),
            "400",
        ),
        (format!("GET {good} HTTP/1.1\r\n\r\n"), "400"),
        (
            format!("GET {good} HTTP/1.1\r\nHost: {a}\r\nHost: {a}\r\n\r\n"),
            "400",
        ),
        (
            format!("GET http://{a}{good} HTTP/1.1\r\nHost: {a}\r\n\r\n"),
            "400",
        ),
        ("nonsense\r\n\r\n".into(), "400"),
    ] {
        assert_eq!(status(running.raw(&request)), expected, "{request}");
    }
    assert!(!running.result.is_finished());
    assert_eq!(status(running.get(&good)), "200");
    running.result.join().unwrap().unwrap();
}

#[test]
fn a_request_can_arrive_in_pieces() {
    let running = run(start());
    let request = format!(
        "GET /callback?code=c&state={} HTTP/1.1\r\nHost: {}\r\n\r\n",
        running.state, running.authority
    );
    let mut stream = TcpStream::connect(&running.authority).unwrap();
    let (first, second) = request.split_at(30);
    stream.write_all(first.as_bytes()).unwrap();
    std::thread::sleep(Duration::from_millis(60));
    stream.write_all(second.as_bytes()).unwrap();
    running.result.join().unwrap().unwrap();
}

#[test]
fn refusal_ends_the_wait() {
    let running = run(start());
    let response = running.get(&format!(
        "/callback?error=access_denied&state={}",
        running.state
    ));
    assert!(response.contains("Login not completed"));
    match running.result.join().unwrap() {
        Err(LoginError::Refused(refusal)) => assert!(refusal.is_access_denied()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_grant_is_not_sent_to_another_hub() {
    let (first, second) = (
        TestServer::script(vec![json(200, tokens_json(1))]),
        TestServer::script(vec![json(200, tokens_json(1))]),
    );
    let running = run(start_at(first.url()));
    running.get(&format!("/callback?code=c&state={}", running.state));
    let grant = running.result.join().unwrap().unwrap();
    assert!(matches!(
        second.client().exchange_code(&grant, None),
        Err(TokenError::WrongHub)
    ));
    assert_eq!(second.lines().len(), 0);
    // The same address in another spelling is the same Hub.
    let hub = HubUrl::parse(&format!("{}/", first.url())).unwrap();
    let client = HubClient::new(hub).unwrap();
    client.exchange_code(&grant, None).unwrap();
    assert_eq!(first.lines().len(), 1);
}
