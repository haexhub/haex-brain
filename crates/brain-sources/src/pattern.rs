//! Address patterns of permitted sources (FR-113), in the notation of the vault's web
//! permissions: `*.` at the start of the host permits every subdomain, not the domain itself, and
//! `/*` at the end of the path permits the path and everything below it. Without a wildcard an
//! entry is one locator, compared after normalisation.

use brain_core::ids::normalize_locator;
use reqwest::Url;

#[cfg(test)]
#[path = "pattern_tests.rs"]
mod pattern_tests;

/// Why an entry is no address pattern. Such an entry permits nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PatternError {
    #[error("the address is blank")]
    Blank,
    #[error("the address cannot be read")]
    Unreadable,
    #[error("`*` may only stand as `*.` at the start of the host")]
    MisplacedWildcard,
    #[error("a wildcard would cover sites of different owners")]
    PublicSuffix,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressPattern {
    Exact(String),
    Wildcard(Wildcard),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wildcard {
    /// The pattern without its wildcards.
    base: Url,
    subdomains: bool,
    below: bool,
}

impl AddressPattern {
    pub fn parse(entry: &str) -> Result<Self, PatternError> {
        let normalized = normalize_locator(entry);
        if normalized.is_empty() {
            return Err(PatternError::Blank);
        }
        let entry = entry.trim();
        let Some((scheme, rest)) = web_address(entry) else {
            return Ok(Self::Exact(normalized));
        };
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(authority_end);
        let (user, server) = match authority.rsplit_once('@') {
            Some((user, server)) => (Some(user), server),
            None => (None, authority),
        };
        let (subdomains, host) = match server.strip_prefix("*.") {
            Some(host) => (true, host),
            None => (false, server),
        };
        if host.contains('*') {
            return Err(PatternError::MisplacedWildcard);
        }
        let below = !tail.contains(['?', '#']) && tail.ends_with("/*");
        if !subdomains && !below {
            return Ok(Self::Exact(normalized));
        }
        if user.is_some() {
            return Err(PatternError::Unreadable);
        }
        let tail = if below { &tail[..tail.len() - 1] } else { tail };
        let base =
            plain_url(&format!("{scheme}://{host}{tail}")).ok_or(PatternError::Unreadable)?;
        if subdomains {
            let domain = base.domain().ok_or(PatternError::PublicSuffix)?;
            // The list knows no registrable domain for a public suffix, private ones included.
            if domain.ends_with('.') || psl::domain_str(domain).is_none() {
                return Err(PatternError::PublicSuffix);
            }
        }
        Ok(Self::Wildcard(Wildcard {
            base,
            subdomains,
            below,
        }))
    }

    pub fn matches(&self, locator: &str) -> bool {
        match self {
            Self::Exact(exact) => normalize_locator(locator) == *exact,
            Self::Wildcard(wildcard) => wildcard.matches(locator.trim()),
        }
    }
}

impl Wildcard {
    fn matches(&self, locator: &str) -> bool {
        let Some(url) = web_address(locator).and_then(|_| plain_url(locator)) else {
            return false;
        };
        let base = &self.base;
        if url.scheme() != base.scheme()
            || url.port_or_known_default() != base.port_or_known_default()
        {
            return false;
        }
        let (Some(host), Some(permitted)) = (url.host_str(), base.host_str()) else {
            return false;
        };
        let host_matches = if self.subdomains {
            host.strip_suffix(permitted)
                .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.'))
        } else {
            host == permitted
        };
        host_matches
            && if self.below {
                // Only the slash before the `*` goes; further ones are segments of the path.
                let permitted = base.path().strip_suffix('/').unwrap_or(base.path());
                url.path()
                    .strip_prefix(permitted)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            } else {
                url.path().trim_end_matches('/') == base.path().trim_end_matches('/')
                    && url.query() == base.query()
            }
    }
}

fn web_address(address: &str) -> Option<(&str, &str)> {
    address.split_once("://").filter(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })
}

/// `address` as the fetch reads it, or `None` when it could name something else than it shows:
/// with user information, dot segments, backslashes, encoded slashes, spaces or control
/// characters. A wildcard never covers such an address.
fn plain_url(address: &str) -> Option<Url> {
    if address.contains(|c: char| c == '\\' || c.is_whitespace() || c.is_control()) {
        return None;
    }
    let path = address.split(['?', '#']).next()?.to_ascii_lowercase();
    let dotted = path
        .split('/')
        .map(|segment| segment.replace("%2e", "."))
        .any(|segment| segment == "." || segment == "..");
    if dotted || path.contains("%2f") || path.contains("%5c") {
        return None;
    }
    let url = Url::parse(address).ok()?;
    (url.username().is_empty() && url.password().is_none()).then_some(url)
}
