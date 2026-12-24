use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tasty_account_hub::{
    DesktopLogin, HubClient, HubUrl, LoginError, LoginGrant, PendingPage, TokenError,
};

use crate::server::{TestServer, json, tokens_json};

struct Running {
    authority: String,
    state: String,
    result: JoinHandle<Result<(LoginGrant, PendingPage), LoginError>>,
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
    fn open(&self, request: &str) -> TcpStream {
        let mut stream = TcpStream::connect(&self.authority).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        stream
    }

    fn raw(&self, request: &str) -> String {
        read(self.open(request))
    }

    fn request(&self, target: &str) -> String {
        format!("GET {target} HTTP/1.1\r\nHost: {}\r\n\r\n", self.authority)
    }

    fn get(&self, target: &str) -> String {
        self.raw(&self.request(target))
    }

    /// Brings the answer of the Hub. The browser then waits for its page.
    fn answer(&self, parameter: &str) -> TcpStream {
        let target = format!("/callback?{parameter}&state={}", self.state);
        self.open(&self.request(&target))
    }
}

fn read(mut browser: TcpStream) -> String {
    let mut response = String::new();
    browser.read_to_string(&mut response).unwrap();
    response
}

/// Checks that nothing arrived yet.
fn still_waits(browser: &mut TcpStream) {
    let limit = browser.read_timeout().unwrap();
    browser
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let error = browser.read(&mut [0]).unwrap_err();
    assert!(
        matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
        "{error:?}"
    );
    browser.set_read_timeout(limit).unwrap();
}

/// A login with its waiting browser. The handle comes from the approval or from the refusal.
fn answered(parameter: &str) -> (TcpStream, PendingPage) {
    let running = run(start());
    let browser = running.answer(parameter);
    let page = match running.result.join().unwrap() {
        Ok((_, page)) | Err(LoginError::Refused { page, .. }) => page,
        Err(other) => panic!("{other:?}"),
    };
    (browser, page)
}

const ANSWERS: [&str; 2] = ["code=the-code", "error=access_denied"];

#[test]
fn callback_gives_a_grant_that_can_be_exchanged() {
    let server = TestServer::script(vec![json(200, tokens_json(1))]);
    let running = run(start_at(server.url()));
    let mut browser = running.answer(ANSWERS[0]);
    let authority = running.authority.clone();
    let (grant, page) = running.result.join().unwrap().unwrap();

    server.client().exchange_code(&grant, None).unwrap();
    let form = server.requests()[0].form();
    assert_eq!(form[1].1, "the-code");
    assert_eq!(form[2].1, format!("http://{authority}/callback"));

    still_waits(&mut browser);
    page.send("<p>done</p>");
    assert!(read(browser).ends_with("\r\n\r\n<p>done</p>"));
}

#[test]
fn the_browser_gets_the_page_of_the_app_when_the_app_sends_it() {
    let html = "<!doctype html><style>p { color: red }</style><p>로그인됨</p>";
    for parameter in ANSWERS {
        let (mut browser, page) = answered(parameter);
        still_waits(&mut browser);
        page.send(html);
        let response = read(browser);
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        assert_eq!(body, html);
        let mut lines = head.split("\r\n");
        assert_eq!(lines.next(), Some("HTTP/1.1 200 OK"));
        let headers: Vec<_> = lines.collect();
        for expected in [
            "Content-Type: text/html; charset=utf-8",
            &format!("Content-Length: {}", html.len()),
            "Cache-Control: no-store",
            "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; \
             frame-ancestors 'none'; form-action 'none'; base-uri 'none'",
        ] {
            assert!(headers.contains(&expected), "{expected}: {head}");
        }
    }
}

#[test]
fn a_dropped_handle_sends_the_default_page() {
    for (parameter, title) in ANSWERS
        .into_iter()
        .zip(["Return to Tasty", "Login not completed"])
    {
        let (mut browser, page) = answered(parameter);
        still_waits(&mut browser);
        drop(page);
        let response = read(browser);
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(response.contains(&format!("<h1>{title}</h1>")));
        assert!(!response.contains("the-code"));
    }
}

#[test]
fn a_browser_that_goes_away_does_not_change_the_login() {
    let server = TestServer::script(vec![json(200, tokens_json(1))]);
    let running = run(start_at(server.url()));
    drop(running.answer(ANSWERS[0]));
    let (grant, page) = running.result.join().unwrap().unwrap();
    page.send(&"x".repeat(1 << 20));
    server.client().exchange_code(&grant, None).unwrap();

    let running = run(start());
    drop(running.answer(ANSWERS[1]));
    match running.result.join().unwrap() {
        Err(LoginError::Refused { refusal, .. }) => assert!(refusal.is_access_denied()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_browser_that_reads_slowly_does_not_hold_the_app() {
    let (mut browser, page) = answered(ANSWERS[0]);
    // Far more than the buffers of the sockets hold, and some progress all the time.
    let reader = std::thread::spawn(move || {
        let mut chunk = vec![0; 256 * 1024];
        while browser.read(&mut chunk).is_ok_and(|n| n > 0) {
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let html = "x".repeat(128 << 20);
    let started = Instant::now();
    page.send(&html);
    // The limit is 2 seconds. The rest is for a slow machine.
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
    reader.join().unwrap();
}

#[test]
fn a_page_larger_than_the_buffers_arrives_whole() {
    let (mut browser, page) = answered(ANSWERS[0]);
    // Closing with unread input would reset the connection and lose what is still in the buffers.
    browser.write_all(&[b'x'; 8 * 1024]).unwrap();
    let reader = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        read(browser)
    });
    let html = "x".repeat(4 << 20);
    page.send(&html);
    let response = reader.join().unwrap();
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    assert_eq!(body.len(), html.len());
}

#[test]
fn debug_shows_neither_the_code_nor_the_state() {
    for parameter in ANSWERS {
        let running = run(start());
        let _browser = running.answer(parameter);
        let result = running.result.join().unwrap();
        let text = format!("{result:?}");
        assert!(text.contains("PendingPage"), "{text}");
        assert!(!text.contains("the-code") && !text.contains(&running.state));
    }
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
    let browser = running.open(&running.request(&good));
    running.result.join().unwrap().unwrap();
    assert_eq!(status(read(browser)), "200");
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
fn a_grant_is_not_sent_to_another_hub() {
    let (first, second) = (
        TestServer::script(vec![json(200, tokens_json(1))]),
        TestServer::script(vec![json(200, tokens_json(1))]),
    );
    let running = run(start_at(first.url()));
    let _browser = running.answer("code=c");
    let (grant, _) = running.result.join().unwrap().unwrap();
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
