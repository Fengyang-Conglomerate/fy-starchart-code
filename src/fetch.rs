//! External data-source fetch layer: shared HTTP client, retry backoff, and adapters for GitHub, `crates.io`, `npm`, `PyPI`, and custom local time-series files.

pub mod crates_io;
pub mod custom;
pub mod github;
pub mod npm;
pub mod pypi;

use std::thread;
use std::time::Duration;

use crate::error::{Error, Result};

/// Default HTTP `User-Agent` (compliant with GitHub and `crates.io` API policies).
pub const DEFAULT_USER_AGENT: &str = concat!(
    "fy-starchart/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Fengyang-Conglomerate/fy-starchart-code)"
);

/// Raw response from a single HTTP GET request.
#[derive(Debug, Clone)]
pub(crate) struct HttpResponse {
    pub(crate) status: u16,
    pub(crate) body: String,
    pub(crate) link: Option<String>,
}

/// Lightweight synchronous HTTP client backed by `ureq` + `rustls`, with exponential backoff retries on `202`, `429`, and `5xx`.
#[derive(Debug, Clone)]
pub struct HttpClient {
    agent: ureq::Agent,
    user_agent: String,
}

impl HttpClient {
    /// Constructs an HTTP client with a global timeout and optional custom `User-Agent`.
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
        }
    }

    /// Performs an HTTP GET request with bounded exponential backoff retries on `202 Accepted` (GitHub stats warmup), `429`, and `5xx`.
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
                    let body = resp.body_mut().read_to_string().map_err(|e| {
                        Error::http(url, format!("failed reading response body: {e}"))
                    })?;

                    let retryable = status == 202 || status == 429 || (500..=599).contains(&status);
                    if retryable && attempt < max_retries {
                        attempt += 1;
                        let backoff_secs = (1_u64 << attempt.min(4)).min(16);
                        thread::sleep(Duration::from_secs(backoff_secs));
                        continue;
                    }
                    return Ok(HttpResponse { status, body, link });
                }
                Err(err) => {
                    if attempt < max_retries {
                        attempt += 1;
                        let backoff_secs = (1_u64 << attempt.min(3)).min(8);
                        thread::sleep(Duration::from_secs(backoff_secs));
                        continue;
                    }
                    return Err(Error::http(url, err.to_string()));
                }
            }
        }
    }
}

/// Parses the `rel="next"` pagination URL from an HTTP `Link` response header.
#[must_use]
pub(crate) fn parse_next_link(link_header: &str) -> Option<String> {
    for part in link_header.split(',') {
        let mut pieces = part.split(';').map(str::trim);
        let url_part = pieces.next()?;
        let is_next = pieces.any(|p| p == r#"rel="next""#);
        if is_next {
            let trimmed = url_part.strip_prefix('<')?.strip_suffix('>')?;
            return Some(trimmed.to_string());
        }
    }
    None
}
