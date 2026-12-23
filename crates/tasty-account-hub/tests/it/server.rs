//! A small HTTP server that answers from a closure and records the requests.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tasty_account_hub::{AccessToken, HubClient, HubUrl};

pub const ACCOUNT: &str = "00112233-4455-6677-8899-aabbccddeeff";

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn form(&self) -> Vec<(String, String)> {
        url::form_urlencoded::parse(&self.body)
            .into_owned()
            .collect()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    pub fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

pub enum Reply {
    Send {
        status: u16,
        headers: Vec<(&'static str, String)>,
        body: String,
    },
    /// Announce a longer body than is sent.
    Truncated {
        status: u16,
        headers: Vec<(&'static str, String)>,
    },
    /// Close the connection without an answer.
    Drop,
}

pub fn json(status: u16, body: impl ToString) -> Reply {
    Reply::Send {
        status,
        headers: vec![],
        body: body.to_string(),
    }
}

pub fn problem(status: u16, code: &str) -> Reply {
    json(
        status,
        serde_json::json!({ "type": "about:blank", "title": "T", "status": status, "code": code }),
    )
}

pub struct TestServer {
    url: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl TestServer {
    /// Answers every request with `handler`, which gets the request and the number of requests
    /// before it.
    pub fn new(handler: impl Fn(&Request, usize) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        let handler = Arc::new(handler);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (seen, handler) = (Arc::clone(&seen), Arc::clone(&handler));
                std::thread::spawn(move || {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(20)))
                        .unwrap();
                    let Some(request) = read_request(&mut BufReader::new(&stream)) else {
                        return;
                    };
                    let index = {
                        let mut seen = seen.lock().unwrap();
                        seen.push(request.clone());
                        seen.len() - 1
                    };
                    let answer = match handler(&request, index) {
                        Reply::Send {
                            status,
                            headers,
                            body,
                        } => Some((status, headers, body.len(), body)),
                        Reply::Truncated { status, headers } => {
                            Some((status, headers, 100, "{".to_owned()))
                        }
                        Reply::Drop => None,
                    };
                    if let Some((status, headers, length, body)) = answer {
                        let mut head = format!(
                            "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n"
                        );
                        for (name, value) in headers {
                            head += &format!("{name}: {value}\r\n");
                        }
                        // The client may have stopped reading.
                        stream
                            .write_all(format!("{head}\r\n{body}").as_bytes())
                            .ok();
                    }
                });
            }
        });
        Self { url, requests }
    }

    /// Answers the requests one after the other. More requests than replies are dropped.
    pub fn script(replies: Vec<Reply>) -> Self {
        let replies = Mutex::new(replies.into_iter());
        Self::new(move |_, _| replies.lock().unwrap().next().unwrap_or(Reply::Drop))
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn client(&self) -> HubClient {
        HubClient::new(HubUrl::parse(&self.url).unwrap()).unwrap()
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    pub fn lines(&self) -> Vec<String> {
        self.requests().iter().map(Request::line).collect()
    }
}

fn read_request(reader: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        headers.push((name.to_owned(), value.trim().to_owned()));
    }
    let mut request = Request {
        method,
        path,
        headers,
        body: vec![],
    };
    let length = request
        .header("content-length")
        .map_or(0, |v| v.parse().unwrap());
    request.body = vec![0; length];
    reader.read_exact(&mut request.body).ok()?;
    Some(request)
}

pub fn retry_after(status: u16, seconds: u64) -> Reply {
    Reply::Send {
        status,
        headers: vec![("Retry-After", seconds.to_string())],
        body: String::new(),
    }
}

/// The answers with status 429 that the Hub or something in front of it can give, each with the wait
/// its `Retry-After` asks for.
pub fn rate_limited() -> Vec<(Reply, Option<Duration>)> {
    let bodies = [
        "",
        "<html><body>Too Many Requests</body></html>",
        r#"{"type":"about:blank","title":"Too Many Requests","status":429}"#,
        r#"{"type":"about:blank","title":"T","status":429,"code":"rate_limited"}"#,
        r#"{"error":"invalid_grant"}"#,
    ];
    let mut replies = Vec::new();
    for body in bodies {
        for wait in [None, Some(12)] {
            let reply = Reply::Send {
                status: 429,
                headers: wait
                    .map(|s: u64| ("Retry-After", s.to_string()))
                    .into_iter()
                    .collect(),
                body: body.to_owned(),
            };
            replies.push((reply, wait.map(Duration::from_secs)));
        }
    }
    replies
}

pub fn access() -> AccessToken {
    AccessToken::new("access-1".into())
}

pub fn tokens_json(n: u32) -> String {
    serde_json::json!({
        "access_token": format!("access-{n}"),
        "token_type": "Bearer",
        "expires_in": 3600,
        "refresh_token": format!("refresh-{n}"),
        "scope": "settings-slots",
        "account_id": ACCOUNT,
        "later_addition": true
    })
    .to_string()
}
