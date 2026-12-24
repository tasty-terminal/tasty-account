//! One method for each request of the Hub API.

use std::io::Read as _;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant, SystemTime};

use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::{
    ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, IF_MATCH, RETRY_AFTER,
};
use serde::Deserialize;
use zeroize::Zeroizing;

use crate::api::{
    self, KeyStateChange, KeyStateCommit, SettingsOverview, SlotContent, SlotId, SlotSave,
};
use crate::error::{
    ApiError, ApiProblem, InvalidInput, OAuthError, OAuthErrorCode, SetupError, TokenError,
    Transient, TransientKind,
};
use crate::hub_url::HubUrl;
use crate::login::{AppClient, LoginGrant};
use crate::secret::{AccessToken, RefreshToken};
use crate::token::{DeviceName, TokenSet};
use crate::wire::{concat_secret, encode_form, parse_object};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SMALL_TIMEOUT: Duration = Duration::from_secs(30);
/// For a slot of up to about 5.6 MB of Base64.
const SLOT_TIMEOUT: Duration = Duration::from_secs(120);
/// For three slots in one request.
const KEY_STATE_TIMEOUT: Duration = Duration::from_secs(300);

const SMALL_RESPONSE: usize = 256 * 1024;
/// The Base64 of the largest payload and room for the other fields.
const SLOT_RESPONSE: usize = api::MAX_PAYLOAD_BYTES.div_ceil(3) * 4 + 64 * 1024;

/// Sends requests to one Hub. Holds no tokens; see [`Session`](crate::Session) for that.
///
/// Redirects are not followed, so a token never reaches another address. Cloning is cheap and
/// shares the connections.
#[derive(Debug, Clone)]
pub struct HubClient {
    hub: HubUrl,
    http: Client,
}

struct Reply {
    status: u16,
    body: Zeroizing<Vec<u8>>,
}

impl HubClient {
    /// Builds a client for a Hub.
    pub fn new(hub: HubUrl) -> Result<Self, SetupError> {
        let mut builder = Client::builder()
            .user_agent(concat!("tasty-account-hub/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .connect_timeout(CONNECT_TIMEOUT);
        builder = if hub.is_loopback_http() {
            // Port 0 stands for the port of the URL.
            let loopback: [SocketAddr; 2] = [
                (Ipv4Addr::LOCALHOST, 0).into(),
                (Ipv6Addr::LOCALHOST, 0).into(),
            ];
            builder.no_proxy().resolve_to_addrs("localhost", &loopback)
        } else {
            builder.https_only(true)
        };
        let http = builder
            .build()
            .map_err(|e| SetupError::Http(e.to_string()))?;
        Ok(Self { hub, http })
    }

    /// The Hub this client talks to.
    pub fn hub(&self) -> &HubUrl {
        &self.hub
    }

    /// Exchanges the code of an approved login for tokens.
    ///
    /// The grant has to come from a login at the Hub of this client; otherwise nothing is sent.
    /// Pass a device name only if the user agreed to show it on the Hub. If the Hub refuses the name
    /// ([`OAuthErrorCode::InvalidRequest`]), the code is not used up: the same grant can be sent
    /// with another name until the code expires.
    pub fn exchange_code(
        &self,
        grant: &LoginGrant,
        device_name: Option<&DeviceName>,
    ) -> Result<TokenSet, TokenError> {
        if grant.hub != self.hub {
            return Err(TokenError::WrongHub);
        }
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", grant.code.as_str()),
            ("redirect_uri", grant.redirect_uri.as_str()),
            ("client_id", grant.app.client_id()),
            ("code_verifier", grant.verifier.as_str()),
        ];
        if let Some(name) = device_name {
            form.push(("device_name", name.as_str()));
        }
        self.token_request(&form)
    }

    /// Obtains a new token pair. The refresh token that was sent is used up.
    ///
    /// Refresh one at a time and store the new pair before using it; [`Session`](crate::Session)
    /// does both. If the response is lost, the same refresh token returns the same pair for 60
    /// seconds. Later than that, the Hub takes it for a leak and ends the login.
    pub fn refresh(
        &self,
        app: AppClient,
        refresh_token: &RefreshToken,
    ) -> Result<TokenSet, TokenError> {
        self.token_request(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.expose()),
            ("client_id", app.client_id()),
        ])
    }

    /// Disconnects the app from the account. Either token of the login can be passed.
    ///
    /// On logout, delete the tokens from the device even if this fails, and tell the user that the
    /// connection may remain in the list of connected apps on the Hub.
    pub fn revoke(&self, app: AppClient, token: &str) -> Result<(), TokenError> {
        self.form(
            "/api/v1/app-auth/revoke",
            &[("token", token), ("client_id", app.client_id())],
        )
        .map(drop)
    }

    fn token_request(&self, form: &[(&str, &str)]) -> Result<TokenSet, TokenError> {
        let body = self.form("/api/v1/app-auth/token", form)?;
        TokenSet::from_body(&body).ok_or(TokenError::Transient(Transient::unreadable(200)))
    }

    fn form(&self, path: &str, form: &[(&str, &str)]) -> Result<Zeroizing<Vec<u8>>, TokenError> {
        // The HTTP client takes over the buffer without copying it.
        let body = std::mem::take(&mut *encode_form(form));
        let request = self
            .http
            .post(self.hub.endpoint(path))
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body);
        let reply = send(request, SMALL_TIMEOUT, SMALL_RESPONSE).map_err(TokenError::Transient)?;
        match reply.status {
            200 => Ok(reply.body),
            400 => Err(match parse_oauth_error(&reply.body) {
                Some(error) => TokenError::OAuth(error),
                None => TokenError::Transient(Transient::unreadable(400)),
            }),
            status => Err(TokenError::Transient(Transient::unreadable(status))),
        }
    }

    /// Reads the key state and the summaries of the three slots.
    pub fn overview(&self, token: &AccessToken) -> Result<SettingsOverview, ApiError> {
        let request = self.http.get(self.hub.endpoint("/api/v1/me/settings"));
        let body = self.call(request, token, SMALL_TIMEOUT, SMALL_RESPONSE)?;
        api::parse_overview(&body).ok_or_else(unreadable)
    }

    /// Reads one slot.
    pub fn read_slot(&self, token: &AccessToken, slot: SlotId) -> Result<SlotContent, ApiError> {
        let request = self.http.get(self.slot_url(slot));
        let body = self.call(request, token, SLOT_TIMEOUT, SLOT_RESPONSE)?;
        api::parse_slot(&body, slot).ok_or_else(unreadable)
    }

    /// Saves one slot and returns its new generation.
    ///
    /// The client cannot tell whose token it gets. The caller has to pass one of the account the
    /// save was made for; [`Session`](crate::Session) checks this.
    pub fn save_slot(&self, token: &AccessToken, save: &SlotSave) -> Result<u64, ApiError> {
        let request = self
            .http
            .put(self.slot_url(save.slot))
            .header(IF_MATCH, if_match(save.expected_generation))
            .header(CONTENT_TYPE, "application/json")
            .body(save.body()?);
        let body = self.call(request, token, SLOT_TIMEOUT, SMALL_RESPONSE)?;
        api::parse_generation(&body, save.expected_generation).ok_or_else(unreadable)
    }

    /// Empties one slot and returns its new generation.
    pub fn clear_slot(
        &self,
        token: &AccessToken,
        slot: SlotId,
        expected_generation: u64,
    ) -> Result<u64, ApiError> {
        api::check_successor(expected_generation)?;
        let request = self
            .http
            .delete(self.slot_url(slot))
            .header(IF_MATCH, if_match(expected_generation));
        let body = self.call(request, token, SMALL_TIMEOUT, SMALL_RESPONSE)?;
        api::parse_generation(&body, expected_generation).ok_or_else(unreadable)
    }

    /// Replaces the key state and all three slots at once. On an error nothing is changed in part.
    ///
    /// As with [`save_slot`](Self::save_slot), the token has to be one of the account the change was
    /// made for.
    pub fn replace_key_state(
        &self,
        token: &AccessToken,
        change: &KeyStateChange,
    ) -> Result<KeyStateCommit, ApiError> {
        let request = self
            .http
            .put(self.hub.endpoint("/api/v1/me/settings/key-state"))
            .header(CONTENT_TYPE, "application/json")
            .body(change.body()?);
        let body = self.call(request, token, KEY_STATE_TIMEOUT, SMALL_RESPONSE)?;
        api::parse_commit(&body, change).ok_or_else(unreadable)
    }

    fn slot_url(&self, slot: SlotId) -> String {
        self.hub
            .endpoint(&format!("/api/v1/me/settings/slots/{slot}"))
    }

    fn call(
        &self,
        request: RequestBuilder,
        token: &AccessToken,
        timeout: Duration,
        limit: usize,
    ) -> Result<Zeroizing<Vec<u8>>, ApiError> {
        let value = concat_secret(&["Bearer ", token.expose()]);
        let mut value = HeaderValue::from_str(&value)
            .map_err(|_| ApiError::Input(InvalidInput::AccessToken))?;
        value.set_sensitive(true);
        let request = request
            .header(AUTHORIZATION, value)
            .header(ACCEPT, "application/json, application/problem+json");
        let reply = send(request, timeout, limit)?;
        match reply.status {
            200 => Ok(reply.body),
            // The API defines no other success.
            status @ 201..=299 => Err(Transient::unreadable(status).into()),
            status => Err(ApiError::Refused(ApiProblem::from_body(
                status,
                &reply.body,
            ))),
        }
    }
}

fn unreadable() -> ApiError {
    Transient::unreadable(200).into()
}

fn if_match(generation: u64) -> String {
    format!("\"{generation}\"")
}

/// 3xx, 429 and 5xx. Their bodies are not read, so that a broken one cannot hide the status or the
/// requested wait.
fn decided_by_headers(status: u16, headers: &HeaderMap) -> Option<Transient> {
    let kind = match status {
        // The API defines no redirects. The answer may come from a proxy.
        300..=399 => return Some(Transient::unreadable(status)),
        429 => TransientKind::RateLimited,
        500..=599 => TransientKind::Server,
        _ => return None,
    };
    Some(Transient {
        status: Some(status),
        retry_after: retry_after(headers),
        ..Transient::new(kind)
    })
}

fn parse_oauth_error(body: &[u8]) -> Option<OAuthError> {
    #[derive(Deserialize)]
    struct Wire {
        error: String,
        error_description: Option<String>,
    }
    let wire: Wire = parse_object(body)?;
    Some(OAuthError {
        code: OAuthErrorCode::from(wire.error),
        description: wire.error_description,
    })
}

fn send(request: RequestBuilder, timeout: Duration, limit: usize) -> Result<Reply, Transient> {
    let lost = || Transient::new(TransientKind::ResponseLost);
    let deadline = Instant::now() + timeout;
    let mut response = request.timeout(timeout).send().map_err(|e| {
        if e.is_connect() || e.is_builder() {
            Transient::new(TransientKind::NotConnected)
        } else {
            lost()
        }
    })?;
    let status = response.status().as_u16();
    if let Some(transient) = decided_by_headers(status, response.headers()) {
        return Err(transient);
    }
    // Reserved up front and never outgrown: a token response that moved to a larger buffer would
    // leave a copy behind.
    let mut body = Zeroizing::new(Vec::with_capacity(limit));
    let mut chunk = Zeroizing::new([0u8; 8 * 1024]);
    loop {
        let read = match response.read(chunk.as_mut_slice()) {
            Ok(0) => break,
            Ok(n) => chunk.get(..n).unwrap_or_default(),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(lost()),
        };
        if read.len() > limit - body.len() {
            return Err(Transient::unreadable(status));
        }
        body.extend_from_slice(read);
        if Instant::now() >= deadline {
            return Err(lost());
        }
    }
    Ok(Reply { status, body })
}

/// Seconds or an HTTP date (RFC 9110 10.2.3).
fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let text = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = text.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let date = httpdate::parse_http_date(text).ok()?;
    Some(
        date.duration_since(SystemTime::now())
            .unwrap_or(Duration::ZERO),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_takes_seconds_and_dates() {
        let parse = |text: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(RETRY_AFTER, HeaderValue::from_str(text).unwrap());
            retry_after(&headers)
        };
        assert_eq!(parse("30"), Some(Duration::from_secs(30)));
        assert_eq!(parse("Wed, 21 Oct 2015 07:28:00 GMT"), Some(Duration::ZERO));
        let later = httpdate::fmt_http_date(SystemTime::now() + Duration::from_secs(100));
        let wait = parse(&later).unwrap();
        assert!(wait > Duration::from_secs(90) && wait <= Duration::from_secs(100));
        assert_eq!(parse("soon"), None);
        assert_eq!(retry_after(&HeaderMap::new()), None);
    }
}
