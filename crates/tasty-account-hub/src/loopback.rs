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
/// A page has this long to go out, however slowly the browser reads.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 32;

/// A page of this crate, for when the app sends none.
#[derive(Clone, Copy)]
struct Page {
    title: &'static str,
    message: &'static str,
}

const APPROVED: Page = Page {
    title: "Return to Tasty",
    message: "Tasty shows whether the login worked. You can close this window.",
};
const REFUSED: Page = Page {
    title: "Login not completed",
    message: "Tasty was not connected. You can close this window.",
};
const INVALID: Page = Page {
    title: "Not a login response",
    message: "Tasty did not expect this request.",
};

impl Page {
    fn html(self) -> String {
        let Self { title, message } = self;
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title></head>\
             <body><h1>{title}</h1><p>{message}</p></body></html>"
        )
    }
}

/// The browser that brought the answer of the Hub and still waits for a page.
///
/// Send the page when the result is known: after an approval that is when the code is exchanged and
/// the tokens are stored. If the handle is dropped instead, the browser gets a short English page.
/// After an approval that page does not say whether the login worked.
///
/// Sending and dropping block the thread for at most 2 seconds. Neither reports whether the page
/// arrived: the browser may have gone away, and that changes nothing about the login.
pub struct PendingPage {
    /// `None` after a page was sent.
    stream: Option<TcpStream>,
    fallback: Page,
}

impl PendingPage {
    fn new(connection: Connection, fallback: Page) -> Self {
        Self {
            stream: Some(connection.stream),
            fallback,
        }
    }

    /// Sends a complete HTML document and closes the connection.
    ///
    /// The document is sent as it is, so the app has to escape the texts it puts in. The browser
    /// applies inline styles, but runs no scripts and loads nothing from elsewhere.
    pub fn send(mut self, html: &str) {
        if let Some(stream) = self.stream.take() {
            respond(stream, "200 OK", html);
        }
    }
}

impl Drop for PendingPage {
    fn drop(&mut self) {
        if let Some(stream) = self.stream.take() {
            respond(stream, "200 OK", &self.fallback.html());
        }
    }
}

impl fmt::Debug for PendingPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingPage").finish_non_exhaustive()
    }
}

/// Why a desktop login gave no code.
#[derive(Debug)]
#[non_exhaustive]
pub enum LoginError {
    /// The Hub answered with an error, for example because the user declined.
    Refused {
        /// The error.
        refusal: AuthorizationRefusal,
        /// The browser that waits for a page.
        page: PendingPage,
    },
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
            Self::Refused { refusal, .. } => {
                write!(f, "the Hub refused the login: {}", refusal.error)
            }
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
/// 4. The app exchanges the code, stores the tokens and tells the browser the result through
///    [`PendingPage::send`].
///
/// Cancel the previous login before starting a new one.
#[derive(Debug)]
pub struct DesktopLogin {
    listener: TcpListener,
    attempt: LoginAttempt,
    cancelled: Arc<AtomicBool>,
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
        })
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
    /// The browser that brought the callback gets no answer yet: it waits for the [`PendingPage`]
    /// that comes with the code, or with [`LoginError::Refused`]. A cancellation has no effect any
    /// more then.
    ///
    /// Requests that do not answer this login get an error page and do not end the wait.
    pub fn wait(mut self) -> Result<(LoginGrant, PendingPage), LoginError> {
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
                    Poll::Invalid(status) => {
                        respond(connection.stream, status, &INVALID.html());
                    }
                    Poll::Callback(uri) => match self.attempt.check_callback(&uri) {
                        CallbackOutcome::Approved(grant) => {
                            return Ok((grant, PendingPage::new(connection, APPROVED)));
                        }
                        CallbackOutcome::Refused(refusal) => {
                            let page = PendingPage::new(connection, REFUSED);
                            return Err(LoginError::Refused { refusal, page });
                        }
                        CallbackOutcome::Ignored | CallbackOutcome::Ended => {
                            respond(connection.stream, "400 Bad Request", &INVALID.html());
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
}

/// Sends a page on a non-blocking socket and closes. A browser that has gone away is not an error of the login.
fn respond(mut stream: TcpStream, status: &str, html: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; \
         frame-ancestors 'none'; form-action 'none'; base-uri 'none'\r\n\
         X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        html.len()
    );
    let deadline = Instant::now() + WRITE_TIMEOUT;
    write_until(&mut stream, head.as_bytes(), deadline)
        .and_then(|()| write_until(&mut stream, html.as_bytes(), deadline))
        .and_then(|()| stream.shutdown(Shutdown::Write))
        .and_then(|()| discard_input(&mut stream, deadline))
        .ok();
}

/// Writes everything to a non-blocking socket or fails at `deadline`. A write timeout of the socket
/// would not do: on macOS it starts again within one write whenever the browser reads a little.
fn write_until(stream: &mut TcpStream, mut bytes: &[u8], deadline: Instant) -> std::io::Result<()> {
    while !bytes.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        match stream.write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => bytes = bytes.get(n..).unwrap_or_default(),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(left.min(POLL_INTERVAL));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Reads away what has arrived, without waiting for more. Closing a socket with unread input resets
/// the connection, and the browser could lose the end of the page.
fn discard_input(stream: &mut TcpStream, deadline: Instant) -> std::io::Result<()> {
    let mut chunk = Zeroizing::new([0u8; 2048]);
    while Instant::now() < deadline {
        match stream.read(chunk.as_mut_slice()) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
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
    fn wait_ends_when_the_attempt_has_ended() {
        let hub = HubUrl::parse("https://hub.example.test").unwrap();
        let mut login = DesktopLogin::start(&hub).unwrap();
        login.attempt.expire();
        assert!(matches!(login.wait(), Err(LoginError::TimedOut)));
    }
}
