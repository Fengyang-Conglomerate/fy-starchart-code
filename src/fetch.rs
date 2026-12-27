//! External data fetching layer: unified HTTP client, exponential backoff with `Retry-After`, same-origin verification, and multi-ecosystem adapters.

pub mod crates_io;
pub mod custom;
pub mod github;
pub mod npm;
pub mod pypi;

use std::thread;
use std::time::Duration;

use crate::error::{Error, Result};

/// Default HTTP `User-Agent` (compliant with GitHub and crates.io guidelines).
pub const DEFAULT_USER_AGENT: &str = concat!(
    "fy-starchart/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Fengyang-Conglomerate/fy-starchart-code)"
);

/// Default GitHub REST API base URL.
pub const DEFAULT_GITHUB_API_BASE: &str = "https://api.github.com";
/// Default `crates.io` API base URL.
pub const DEFAULT_CRATES_API_BASE: &str = "https://crates.io/api/v1/crates";
/// Default `npm` registry downloads API base URL.
pub const DEFAULT_NPM_API_BASE: &str = "https://api.npmjs.org/downloads/range";
/// Default `PyPI` (`pypistats.org`) API base URL.
pub const DEFAULT_PYPISTATS_API_BASE: &str = "https://pypistats.org/api/packages";
/// Default base backoff delay for retries (`1s`).
pub const DEFAULT_RETRY_BASE_DELAY: Duration = Duration::from_secs(1);
/// Default polite delay between `crates.io` requests (`1.1s`, honoring `<= 1 req/s`).
pub const DEFAULT_CRATES_REQUEST_DELAY: Duration = Duration::from_millis(1100);

/// Upper cap for a single `Retry-After` sleep (60 seconds) to prevent anomalous headers from stalling the process.
const MAX_RETRY_AFTER_SECS: u64 = 60;

/// Raw response from a single HTTP GET request.
#[derive(Debug, Clone)]
pub(crate) struct HttpResponse {
    pub(crate) status: u16,
    pub(crate) body: String,
    pub(crate) link: Option<String>,
}

/// Lightweight synchronous HTTP client wrapper (built on `ureq` + `rustls`) supporting 202 / 429 / 5xx retries and configurable API base URLs.
#[derive(Debug, Clone)]
pub struct HttpClient {
    agent: ureq::Agent,
    user_agent: String,
    github_api_base: String,
    crates_api_base: String,
    npm_api_base: String,
    pypi_api_base: String,
    retry_base_delay: Duration,
    crates_request_delay: Duration,
}

impl HttpClient {
    /// Constructs an HTTP client with timeouts and an optional custom `User-Agent`.
    #[must_use]
    pub fn new(user_agent: Option<&str>) -> Self {
        let config = ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let ua = user_agent
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_USER_AGENT)
            .to_string();
        Self {
            agent,
            user_agent: ua,
            github_api_base: DEFAULT_GITHUB_API_BASE.to_string(),
            crates_api_base: DEFAULT_CRATES_API_BASE.to_string(),
            npm_api_base: DEFAULT_NPM_API_BASE.to_string(),
            pypi_api_base: DEFAULT_PYPISTATS_API_BASE.to_string(),
            retry_base_delay: DEFAULT_RETRY_BASE_DELAY,
            crates_request_delay: DEFAULT_CRATES_REQUEST_DELAY,
        }
    }

    /// Overrides the client `User-Agent` (leaving it unchanged when empty/blank) while preserving configured API bases and backoff settings.
    #[must_use]
    pub fn with_user_agent(mut self, user_agent: Option<&str>) -> Self {
        if let Some(ua) = user_agent.map(str::trim).filter(|s| !s.is_empty()) {
            self.user_agent = ua.to_string();
        }
        self
    }

    /// Overrides the GitHub REST API base URL (for GitHub Enterprise Server or local mock servers).
    #[must_use]
    pub fn with_github_api_base(mut self, base: impl Into<String>) -> Self {
        self.github_api_base = base.into().trim_end_matches('/').to_string();
        self
    }

    /// Overrides the `crates.io` API base URL.
    #[must_use]
    pub fn with_crates_api_base(mut self, base: impl Into<String>) -> Self {
        self.crates_api_base = base.into().trim_end_matches('/').to_string();
        self
    }

    /// Overrides the `npm` downloads API base URL.
    #[must_use]
    pub fn with_npm_api_base(mut self, base: impl Into<String>) -> Self {
        self.npm_api_base = base.into().trim_end_matches('/').to_string();
        self
    }

    /// Overrides the `PyPI` (`pypistats.org`) API base URL.
    #[must_use]
    pub fn with_pypi_api_base(mut self, base: impl Into<String>) -> Self {
        self.pypi_api_base = base.into().trim_end_matches('/').to_string();
        self
    }

    /// Overrides the base exponential backoff delay (set to `Duration::ZERO` in offline mock tests to skip sleeping).
    #[must_use]
    pub const fn with_retry_base_delay(mut self, delay: Duration) -> Self {
        self.retry_base_delay = delay;
        self
    }

    /// Overrides the polite delay between consecutive `crates.io` requests.
    #[must_use]
    pub const fn with_crates_request_delay(mut self, delay: Duration) -> Self {
        self.crates_request_delay = delay;
        self
    }

    /// Returns the active `User-Agent`.
    #[must_use]
    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    /// Returns the configured GitHub REST API base URL.
    #[must_use]
    pub fn github_api_base(&self) -> &str {
        &self.github_api_base
    }

    /// Returns the configured `crates.io` API base URL.
    #[must_use]
    pub fn crates_api_base(&self) -> &str {
        &self.crates_api_base
    }

    /// Returns the configured `npm` API base URL.
    #[must_use]
    pub fn npm_api_base(&self) -> &str {
        &self.npm_api_base
    }

    /// Returns the configured `PyPI` API base URL.
    #[must_use]
    pub fn pypi_api_base(&self) -> &str {
        &self.pypi_api_base
    }

    /// Returns the configured base retry backoff delay.
    #[must_use]
    pub const fn retry_base_delay(&self) -> Duration {
        self.retry_base_delay
    }

    /// Returns the configured delay between `crates.io` requests.
    #[must_use]
    pub const fn crates_request_delay(&self) -> Duration {
        self.crates_request_delay
    }

    /// Executes a GET request with exponential backoff starting at `1x` for `202 Accepted` (GitHub stats warm-up), `429`, and `5xx` responses (preferring `Retry-After` when present).
    pub(crate) fn get_raw(
        &self,
        url: &str,
        extra_headers: &[(&str, &str)],
        max_retries: usize,
    ) -> Result<HttpResponse> {
        let mut attempt = 0_usize;
        loop {
            let mut req = self.agent.get(url).header("User-Agent", &self.user_agent);
            for &(k, v) in extra_headers {
                req = req.header(k, v);
            }
            let call_res = req.call();
            match call_res {
                Ok(mut resp) => {
                    let status = resp.status().as_u16();
                    let link = resp
                        .headers()
                        .get("link")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    let retry_after = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(parse_retry_after);
                    let body = resp.body_mut().read_to_string().map_err(|e| {
                        Error::http(url, format!("failed reading response body: {e}"))
                    })?;

                    let retryable = status == 202 || status == 429 || (500..=599).contains(&status);
                    if retryable && attempt < max_retries {
                        let factor = (1_u32 << attempt.min(4)).min(16);
                        attempt += 1;
                        if !self.retry_base_delay.is_zero() {
                            let exp_backoff = self.retry_base_delay.saturating_mul(factor);
                            let wait = retry_after.unwrap_or(exp_backoff);
                            if !wait.is_zero() {
                                thread::sleep(wait);
                            }
                        }
                        continue;
                    }
                    return Ok(HttpResponse { status, body, link });
                }
                Err(err) => {
                    if attempt < max_retries {
                        let factor = (1_u32 << attempt.min(3)).min(8);
                        attempt += 1;
                        let backoff = self.retry_base_delay.saturating_mul(factor);
                        if !backoff.is_zero() {
                            thread::sleep(backoff);
                        }
                        continue;
                    }
                    return Err(Error::http(url, err.to_string()));
                }
            }
        }
    }
}

/// Parses an integer-seconds HTTP `Retry-After` header value, clamping it to a safe upper bound.
#[must_use]
pub(crate) fn parse_retry_after(header_val: &str) -> Option<Duration> {
    let secs: u64 = header_val.trim().parse().ok()?;
    Some(Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS)))
}

/// Parses the next-page URL from an HTTP `Link` header (RFC 8288 compliant, supporting unquoted, case-insensitive, and multi-token `rel="prev next"` values).
#[must_use]
pub(crate) fn parse_next_link(link_header: &str) -> Option<String> {
    for part in link_header.split(',') {
        let mut pieces = part.split(';').map(str::trim);
        let url_part = pieces.next()?;
        let is_next = pieces.any(|param| {
            let Some((key, val)) = param.split_once('=') else {
                return false;
            };
            if !key.trim().eq_ignore_ascii_case("rel") {
                return false;
            }
            let val = val.trim();
            let unquoted = val
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(val);
            unquoted
                .split_ascii_whitespace()
                .any(|tok| tok.eq_ignore_ascii_case("next"))
        });
        if is_next {
            let trimmed = url_part.strip_prefix('<')?.strip_suffix('>')?;
            return Some(trimmed.to_string());
        }
    }
    None
}

/// Verifies whether `candidate` shares the exact same origin (`scheme` and normalized `host:port`, rejecting userinfo spoofing) as `base`.
#[must_use]
pub(crate) fn is_same_origin(base: &str, candidate: &str) -> bool {
    let Some(base_origin) = parse_http_origin(base) else {
        return false;
    };
    let Some(cand_origin) = parse_http_origin(candidate) else {
        return false;
    };
    base_origin == cand_origin
}

fn parse_http_origin(url: &str) -> Option<(String, String, u16)> {
    let trimmed = url.trim();
    let (scheme_raw, rest) = trimmed.split_once("://")?;
    let scheme = scheme_raw.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80_u16,
        "https" => 443_u16,
        _ => return None,
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('\\')
        || authority
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return None;
    }

    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let (ipv6, tail) = after_bracket.split_once(']')?;
        if ipv6.is_empty() {
            return None;
        }
        let port = if tail.is_empty() {
            default_port
        } else {
            tail.strip_prefix(':')?.parse::<u16>().ok()?
        };
        (format!("[{}]", ipv6.to_ascii_lowercase()), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if h.is_empty() || h.contains(':') {
            return None;
        }
        (h.to_ascii_lowercase(), p.parse::<u16>().ok()?)
    } else {
        (authority.to_ascii_lowercase(), default_port)
    };

    Some((scheme, host, port))
}
