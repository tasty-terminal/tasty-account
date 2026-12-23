//! The address of a Hub.

use std::fmt;
use std::str::FromStr;

use url::{Host, Url};

/// Address of a Hub, such as `https://hub.example.test`.
///
/// Only HTTPS is accepted. Plain HTTP is accepted for a loopback address, for development.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HubUrl {
    base: String,
    loopback_http: bool,
}

/// Why an address is not usable as a Hub address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HubUrlError {
    /// It is not an absolute URL with a host.
    Malformed,
    /// It uses neither HTTPS nor HTTP to a loopback address.
    NotSecure,
    /// It contains a user name, a password, a query or a fragment.
    ExtraParts,
}

impl fmt::Display for HubUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "the Hub address is not a valid URL",
            Self::NotSecure => "the Hub address must use HTTPS",
            Self::ExtraParts => {
                "the Hub address must not contain credentials, a query or a fragment"
            }
        })
    }
}

impl std::error::Error for HubUrlError {}

impl HubUrl {
    /// Checks and normalizes an address. A trailing `/` is dropped.
    pub fn parse(address: &str) -> Result<Self, HubUrlError> {
        let url = Url::parse(address).map_err(|_| HubUrlError::Malformed)?;
        let loopback = match url.host().ok_or(HubUrlError::Malformed)? {
            Host::Ipv4(ip) => ip.is_loopback(),
            Host::Ipv6(ip) => ip.is_loopback(),
            // The client resolves this name to loopback addresses only.
            Host::Domain(name) => name == "localhost",
        };
        let loopback_http = match url.scheme() {
            "https" => false,
            "http" if loopback => true,
            _ => return Err(HubUrlError::NotSecure),
        };
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(HubUrlError::ExtraParts);
        }
        Ok(Self {
            base: url.as_str().trim_end_matches('/').to_owned(),
            loopback_http,
        })
    }

    /// The address without a trailing `/`. Use it to keep the values of different Hubs apart.
    pub fn as_str(&self) -> &str {
        &self.base
    }

    pub(crate) fn is_loopback_http(&self) -> bool {
        self.loopback_http
    }

    pub(crate) fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

impl FromStr for HubUrl {
    type Err = HubUrlError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for HubUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_https_and_loopback_http() {
        for (input, base) in [
            ("https://hub.example.test", "https://hub.example.test"),
            ("https://HUB.example.test/", "https://hub.example.test"),
            ("https://example.test/hub/", "https://example.test/hub"),
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080"),
            ("http://[::1]:8080", "http://[::1]:8080"),
            ("http://localhost:8080", "http://localhost:8080"),
        ] {
            assert_eq!(HubUrl::parse(input).unwrap().as_str(), base);
        }
    }

    #[test]
    fn refuses_other_addresses() {
        for (input, error) in [
            ("hub.example.test", HubUrlError::Malformed),
            ("http://hub.example.test", HubUrlError::NotSecure),
            ("http://127.0.0.1.example.test", HubUrlError::NotSecure),
            ("http://192.168.0.2", HubUrlError::NotSecure),
            ("ftp://127.0.0.1", HubUrlError::NotSecure),
            ("https://user@hub.example.test", HubUrlError::ExtraParts),
            ("https://hub.example.test?a=1", HubUrlError::ExtraParts),
            ("https://hub.example.test#a", HubUrlError::ExtraParts),
        ] {
            assert_eq!(HubUrl::parse(input), Err(error), "{input}");
        }
    }
}
