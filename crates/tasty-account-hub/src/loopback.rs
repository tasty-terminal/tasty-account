//! Desktop login: receives the callback on a loopback port.

use std::fmt;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::error::SetupError;
use crate::hub_url::HubUrl;
use crate::login::{
    AuthorizationRefusal, CallbackOutcome, DESKTOP_CALLBACK_PATH, LoginAttempt, LoginGrant,
};
use crate::wire::concat_secret;

const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// A connection has this long to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 32;

/// Text of one page the browser shows after the callback. Plain text, not HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPage {
    /// Title and heading.
    pub title: String,
    /// Sentence below the heading.
    pub message: String,
}

/// Texts of the pages the browser shows after the callback. English by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPages {
    /// The Hub sent a code. The app still has to exchange it.
    pub approved: LoginPage,
    /// The Hub sent an error, for example because the user declined.
    pub refused: LoginPage,
}

impl Default for LoginPages {
    fn default() -> Self {
        Self {
            approved: LoginPage {
                title: "Return to Tasty".into(),
                message: "Tasty is finishing the login. You can close this window.".into(),
            },
            refused: LoginPage {
                title: "Login not completed".into(),
                message: "Tasty was not connected. You can close this window.".into(),
            },
        }
    }
}

/// Why a desktop login gave no code.
#[derive(Debug)]
#[non_exhaustive]
pub enum LoginError {
    /// The Hub answered with an error.
    Refused(AuthorizationRefusal),
    /// The app cancelled through a [`CancelHandle`].
    Cancelled,
    /// 10 minutes passed without an answer.
    TimedOut,
    /// The loopback port failed.
    Io(std::io::Error),
}

impl fmt::Display for LoginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => write!(f, "the Hub refused the login: {}", refusal.error),
            Self::Cancelled => f.write_str("the login was cancelled"),
            Self::TimedOut => f.write_str("the login took too long"),
            Self::Io(error) => write!(f, "the loopback port failed: {error}"),
        }
    }
}

impl std::error::Error for LoginError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// Ends [`DesktopLogin::wait`] from another thread.
#[derive(Debug, Clone)]
pub struct CancelHandle(Arc<AtomicBool>);

impl CancelHandle {
    /// Cancels the login. The port closes shortly after.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Login of desktop Tasty with a callback to `127.0.0.1`.
///
/// 1. [`start`](Self::start) opens the port.
/// 2. The app opens [`authorize_url`](Self::authorize_url) in the system browser.
/// 3. [`wait`](Self::wait) blocks until the callback arrives, then closes the port.
///
/// Cancel the previous login before starting a new one.
#[derive(Debug)]
pub struct DesktopLogin {
    listener: TcpListener,
    attempt: LoginAttempt,
    cancelled: Arc<AtomicBool>,
    pages: LoginPages,
}

impl DesktopLogin {
    /// Opens a free port on `127.0.0.1` and prepares the authorization request.
    pub fn start(hub: &HubUrl) -> Result<Self, SetupError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(SetupError::Listen)?;
        listener.set_nonblocking(true).map_err(SetupError::Listen)?;
        let port = listener.local_addr().map_err(SetupError::Listen)?.port();
        Ok(Self {
            listener,
            attempt: LoginAttempt::desktop(hub, port)?,
            cancelled: Arc::new(AtomicBool::new(false)),
            pages: LoginPages::default(),
        })
    }

    /// Replaces the texts of the browser pages.
    pub fn with_pages(mut self, pages: LoginPages) -> Self {
        self.pages = pages;
        self
    }

    /// The address to open in the system browser.
    pub fn authorize_url(&self) -> &str {
        self.attempt.authorize_url()
    }

    /// A handle that cancels this login.
    pub fn cancel_handle(&self) -> CancelHandle {
        CancelHandle(Arc::clone(&self.cancelled))
    }

    /// Blocks until the callback of this login arrives, the login is cancelled or 10 minutes have
    /// passed since [`start`](Self::start).
    ///
    /// Requests that do not answer this login get an error page and do not end the wait.
    pub fn wait(mut self) -> Result<LoginGrant, LoginError> {
        // Browsers open spare connections and may leave them silent, so all connections are read
        // side by side.
        let mut connections: Vec<Connection> = Vec::new();
        loop {
            if self.cancelled.load(Ordering::Acquire) {
                return Err(LoginError::Cancelled);
            }
            if self.attempt.is_ended() {
                return Err(LoginError::TimedOut);
            }
            self.accept(&mut connections)?;
            let mut waiting = Vec::with_capacity(connections.len());
            for mut connection in connections {
                match connection.poll() {
                    Poll::Waiting => waiting.push(connection),
                    Poll::Closed => {}
                    Poll::Invalid(status) => connection.respond(status, &LoginPage::invalid()),
                    Poll::Callback(uri) => match self.attempt.check_callback(&uri) {
                        CallbackOutcome::Approved(grant) => {
                            connection.respond("200 OK", &self.pages.approved);
                            return Ok(grant);
                        }
                        CallbackOutcome::Refused(refusal) => {
                            connection.respond("200 OK", &self.pages.refused);
                            return Err(LoginError::Refused(refusal));
                        }
                        CallbackOutcome::Ignored | CallbackOutcome::Ended => {
                            connection.respond("400 Bad Request", &LoginPage::invalid());
                        }
                    },
                }
            }
            connections = waiting;
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    fn accept(&self, connections: &mut Vec<Connection>) -> Result<(), LoginError> {
        // Bounded, so that a flood of connections cannot keep the loop here.
        for _ in 0..MAX_CONNECTIONS {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if stream.set_nonblocking(true).is_err() {
                        continue;
                    }
                    if connections.len() >= MAX_CONNECTIONS {
                        connections.remove(0);
                    }
                    connections.push(Connection {
                        stream,
                        received: Zeroizing::new(Vec::with_capacity(MAX_REQUEST_BYTES)),
                        opened: Instant::now(),
                    });
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::Interrupted
                            | ErrorKind::ConnectionAborted
                            | ErrorKind::ConnectionReset
                    ) => {}
                Err(e) => return Err(LoginError::Io(e)),
            }
        }
        Ok(())
    }
}

impl LoginPage {
    fn invalid() -> Self {
        Self {
            title: "Not a login response".into(),
            message: "Tasty did not expect this request.".into(),
        }
    }

    fn html(&self) -> String {
        let (title, message) = (escape(&self.title), escape(&self.message));
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title></head>\
             <body><h1>{title}</h1><p>{message}</p></body></html>"
        )
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

struct Connection {
    stream: TcpStream,
    received: Zeroizing<Vec<u8>>,
    opened: Instant,
}

enum Poll {
    Waiting,
    Closed,
    /// Not a request for the callback; the value is the HTTP status line to answer with.
    Invalid(&'static str),
    /// The full URI that was requested.
    Callback(Zeroizing<String>),
}

impl Connection {
    fn poll(&mut self) -> Poll {
        let mut chunk = Zeroizing::new([0u8; 2048]);
        loop {
            match self.stream.read(chunk.as_mut_slice()) {
                Ok(0) => return Poll::Closed,
                Ok(n) => {
                    self.received
                        .extend_from_slice(chunk.get(..n).unwrap_or_default());
                    if let Some(end) = find_head_end(&self.received) {
                        return parse_request(self.received.get(..end).unwrap_or_default());
                    }
                    if self.received.len() + chunk.len() > MAX_REQUEST_BYTES {
                        return Poll::Invalid("431 Request Header Fields Too Large");
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    return if self.opened.elapsed() >= REQUEST_TIMEOUT {
                        Poll::Closed
                    } else {
                        Poll::Waiting
                    };
                }
                Err(_) => return Poll::Closed,
            }
        }
    }

    /// Sends a page and closes. A browser that has gone away is not an error of the login.
    fn respond(mut self, status: &str, page: &LoginPage) {
        let body = page.html();
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
             Content-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\n\
             X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        self.stream
            .set_nonblocking(false)
            .and_then(|()| self.stream.set_write_timeout(Some(WRITE_TIMEOUT)))
            .and_then(|()| self.stream.write_all(response.as_bytes()))
            .and_then(|()| self.stream.shutdown(Shutdown::Write))
            .ok();
    }
}

fn find_head_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Rebuilds the requested URI from the request line and the `Host` header.
fn parse_request(head: &[u8]) -> Poll {
    const BAD: Poll = Poll::Invalid("400 Bad Request");
    let Ok(head) = std::str::from_utf8(head) else {
        return BAD;
    };
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(version), None) = (
        request_line.next(),
        request_line.next(),
        request_line.next(),
        request_line.next(),
    ) else {
        return BAD;
    };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return BAD;
    }
    let mut hosts = lines
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim());
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return BAD;
    };
    if target.split('?').next() != Some(DESKTOP_CALLBACK_PATH) {
        return Poll::Invalid("404 Not Found");
    }
    if method != "GET" {
        return Poll::Invalid("405 Method Not Allowed");
    }
    Poll::Callback(concat_secret(&["http://", host, target]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_text_is_escaped() {
        let page = LoginPage {
            title: "<b>&\"".into(),
            message: "ok".into(),
        };
        assert!(page.html().contains("<h1>&lt;b&gt;&amp;&quot;</h1>"));
    }

    #[test]
    fn wait_ends_when_the_attempt_has_ended() {
        let hub = HubUrl::parse("https://hub.example.test").unwrap();
        let mut login = DesktopLogin::start(&hub).unwrap();
        login.attempt.expire();
        assert!(matches!(login.wait(), Err(LoginError::TimedOut)));
    }
}
