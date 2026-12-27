//! End-to-end integration tests for data fetchers and the CLI using a pure-stdlib local HTTP/1.1 mock server.
//!
//! Covers `HttpClient` retry backoff, `Link`-header pagination, GitHub single-repo fetching (including
//! `/stargazers/history`, paginated `/stargazers` fallback, `/releases`, and `--release-source tags`),
//! GitHub organization multi-repo aggregation with incremental user `location` caching, `crates.io` / `npm` / `PyPI`
//! secondary-axis adapters, CLI end-to-end output persistence, and the compiled binary entrypoint.

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use clap::Parser;
use fy_starchart::cli::{Cli, run_with_client};
use fy_starchart::config::ReleaseSource;
use fy_starchart::date::NaiveDate;
use fy_starchart::error::Error;
use fy_starchart::fetch::crates_io::fetch_crates_downloads;
use fy_starchart::fetch::github::{
    fetch_org_history, fetch_repo_history, fetch_repo_history_with_source,
};
use fy_starchart::fetch::npm::fetch_npm_downloads;
use fy_starchart::fetch::pypi::fetch_pypi_downloads;
use fy_starchart::fetch::{
    DEFAULT_CRATES_API_BASE, DEFAULT_CRATES_REQUEST_DELAY, DEFAULT_GITHUB_API_BASE,
    DEFAULT_NPM_API_BASE, DEFAULT_PYPISTATS_API_BASE, DEFAULT_RETRY_BASE_DELAY, DEFAULT_USER_AGENT,
    HttpClient,
};
use fy_starchart::model::{
    DailyPoint, HistorySnapshot, OrgHistory, SecondaryKind, SecondarySeries,
};

#[derive(Debug, Clone)]
struct MockReply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl MockReply {
    fn json(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.into(),
        }
    }

    fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

#[derive(Debug, Clone)]
struct RecordedRequest {
    target: String,
    headers: BTreeMap<String, String>,
}

type RouteHandler = Box<dyn Fn(&RecordedRequest) -> MockReply + Send + Sync>;

struct MockServer {
    base_url: String,
    addr: std::net::SocketAddr,
    recorded: Arc<Mutex<Vec<RecordedRequest>>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockServer {
    fn start(handler: impl Fn(&RecordedRequest) -> MockReply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://{addr}");
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let handler: Arc<RouteHandler> = Arc::new(Box::new(handler));

        let rec_clone = Arc::clone(&recorded);
        let shut_clone = Arc::clone(&shutdown);
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                if shut_clone.load(Ordering::Acquire) {
                    break;
                }
                let Ok(mut stream) = stream else {
                    continue;
                };
                let Some(req) = read_http_request(&mut stream) else {
                    continue;
                };
                let reply = handler(&req);
                rec_clone.lock().expect("lock recorded").push(req);
                let _ = write_http_reply(&mut stream, &reply);
            }
        });

        Self {
            base_url,
            addr,
            recorded,
            shutdown,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> &str {
        &self.base_url
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.recorded.lock().expect("lock recorded").clone()
    }

    fn test_client(&self) -> HttpClient {
        HttpClient::new(None)
            .with_github_api_base(self.base_url())
            .with_crates_api_base(format!("{}/crates", self.base_url()))
            .with_npm_api_base(format!("{}/npm", self.base_url()))
            .with_pypi_api_base(format!("{}/pypi", self.base_url()))
            .with_retry_base_delay(Duration::ZERO)
            .with_crates_request_delay(Duration::ZERO)
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<RecordedRequest> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).ok()? == 0 {
        return None;
    }
    let mut parts = request_line.split_whitespace();
    let _method = parts.next()?;
    let target = parts.next()?.to_string();

    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    Some(RecordedRequest { target, headers })
}

fn write_http_reply(stream: &mut TcpStream, reply: &MockReply) -> std::io::Result<()> {
    let reason = match reply.status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        403 => "Forbidden",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Status",
    };
    let mut raw = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reply.body.len()
    );
    for (k, v) in &reply.headers {
        raw.push_str(k);
        raw.push_str(": ");
        raw.push_str(v);
        raw.push_str("\r\n");
    }
    raw.push_str("\r\n");
    stream.write_all(raw.as_bytes())?;
    stream.write_all(reply.body.as_bytes())?;
    stream.flush()
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fy_starchart_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn http_client_defaults_user_agent_retry_and_transport_error() {
    let default_client = HttpClient::new(None);
    assert_eq!(default_client.user_agent(), DEFAULT_USER_AGENT);
    assert_eq!(default_client.github_api_base(), DEFAULT_GITHUB_API_BASE);
    assert_eq!(default_client.crates_api_base(), DEFAULT_CRATES_API_BASE);
    assert_eq!(default_client.npm_api_base(), DEFAULT_NPM_API_BASE);
    assert_eq!(default_client.pypi_api_base(), DEFAULT_PYPISTATS_API_BASE);
    assert_eq!(default_client.retry_base_delay(), DEFAULT_RETRY_BASE_DELAY);
    assert_eq!(
        default_client.crates_request_delay(),
        DEFAULT_CRATES_REQUEST_DELAY
    );

    let blank_client = HttpClient::new(Some("   "));
    assert_eq!(blank_client.user_agent(), DEFAULT_USER_AGENT);
    let custom_ua = default_client
        .with_user_agent(Some("my-bot/1.0 (+https://example.com)"))
        .with_user_agent(Some("   "));
    assert_eq!(custom_ua.user_agent(), "my-bot/1.0 (+https://example.com)");

    // Simulate sequential 202 -> 429 -> 503 -> 200 retries recovering on the final attempt
    let queue = Arc::new(Mutex::new(VecDeque::from([
        MockReply::json(202, r#"{"message":"computing"}"#),
        MockReply::json(429, r#"{"message":"rate limited"}"#),
        MockReply::json(503, r#"{"message":"temporarily unavailable"}"#),
        MockReply::json(
            200,
            r#"{"stargazers_count":5,"created_at":"2026-01-01T00:00:00Z"}"#,
        ),
    ])));
    let q_clone = Arc::clone(&queue);
    let server = MockServer::start(move |req| {
        if req.target == "/repos/acme/retry-repo" {
            q_clone
                .lock()
                .expect("lock queue")
                .pop_front()
                .unwrap_or_else(|| MockReply::json(200, "{}"))
        } else if req
            .target
            .starts_with("/repos/acme/retry-repo/stargazers/history")
        {
            MockReply::json(204, "")
        } else if req.target.starts_with("/repos/acme/retry-repo/stargazers")
            || req.target.starts_with("/repos/acme/retry-repo/releases")
        {
            MockReply::json(200, "[]")
        } else {
            MockReply::json(404, "{}")
        }
    });

    let client = server
        .test_client()
        .with_user_agent(Some("retry-agent/0.1"))
        .with_retry_base_delay(Duration::from_millis(1));
    let hist = fetch_repo_history(&client, "acme/retry-repo", Some("tok-123")).expect("recovered");
    assert_eq!(hist.latest_stars(), 5);

    let reqs = server.requests();
    let meta_reqs: Vec<&RecordedRequest> = reqs
        .iter()
        .filter(|r| r.target == "/repos/acme/retry-repo")
        .collect();
    assert_eq!(meta_reqs.len(), 4);
    assert_eq!(
        meta_reqs[0].headers.get("user-agent").map(String::as_str),
        Some("retry-agent/0.1")
    );
    assert_eq!(
        meta_reqs[0]
            .headers
            .get("authorization")
            .map(String::as_str),
        Some("Bearer tok-123")
    );
    assert_eq!(
        meta_reqs[0]
            .headers
            .get("x-github-api-version")
            .map(String::as_str),
        Some("2022-11-28")
    );

    // Connecting to an unreachable port triggers transport retries and ultimately returns Error::Http
    let dead_listener = TcpListener::bind("127.0.0.1:0").expect("bind dead port");
    let dead_port = dead_listener.local_addr().expect("dead addr").port();
    drop(dead_listener);
    let dead_client = HttpClient::new(None)
        .with_github_api_base(format!("http://127.0.0.1:{dead_port}"))
        .with_retry_base_delay(Duration::from_millis(1));
    let err = fetch_repo_history(&dead_client, "acme/unreachable", None).expect_err("must fail");
    assert!(matches!(err, Error::Http { .. }));
}

#[test]
fn github_repo_weekly_history_and_releases_pagination_end_to_end() {
    let base_sunday = NaiveDate::from_ymd(2025, 6, 1).expect("sunday");
    let page1_buckets: String = (0..30_i64)
        .map(|i| {
            let ts = base_sunday.add_days(i * 7).to_unix_days() * 86_400;
            format!(r#"{{"week":{ts},"total":1,"days":[1,0,0,0,0,0,0]}}"#)
        })
        .collect::<Vec<_>>()
        .join(",");
    let page2_ts = base_sunday.add_days(30 * 7).to_unix_days() * 86_400;
    let page2_body = format!(r#"[{{"week":{page2_ts},"total":3,"days":[0,2,1,0,0,0,0]}}]"#);

    let base_url_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let base_for_handler = Arc::clone(&base_url_holder);
    let server = MockServer::start(move |req| {
        let base = base_for_handler.lock().expect("lock base").clone();
        match req.target.as_str() {
            "/repos/org/demo" => MockReply::json(
                200,
                r#"{"stargazers_count":33,"created_at":"2025-05-20T00:00:00Z"}"#,
            ),
            "/repos/org/demo/stargazers/history?per_page=30&page=1" => {
                MockReply::json(200, format!("[{page1_buckets}]"))
            }
            "/repos/org/demo/stargazers/history?per_page=30&page=2" => {
                MockReply::json(200, page2_body.clone())
            }
            "/repos/org/demo/releases?per_page=100" => MockReply::json(
                200,
                r#"[
                    {"tag_name":"v0.2.0","draft":false,"prerelease":false,"published_at":"2026-01-10T00:00:00Z","created_at":"2025-12-01T00:00:00Z"},
                    {"tag_name":"v0.3.0-draft","draft":true,"prerelease":false,"published_at":null,"created_at":"2026-02-01T00:00:00Z"}
                ]"#,
            )
            .with_header(
                "Link",
                format!(
                    r#"<{base}/repos/org/demo/releases?per_page=100&page=1>; rel="prev", <{base}/repos/org/demo/releases?per_page=100&page=2>; rel="next""#
                ),
            ),
            "/repos/org/demo/releases?per_page=100&page=2" => MockReply::json(
                200,
                r#"[
                    {"tag_name":"v0.1.0-rc.1","draft":false,"prerelease":true,"published_at":"2025-06-15T00:00:00Z","created_at":"2025-06-15T00:00:00Z"}
                ]"#,
            )
            .with_header(
                "Link",
                format!(r#"<{base}/repos/org/demo/releases?per_page=100&page=1>; rel="prev""#),
            ),
            _ => MockReply::json(404, r#"{"message":"not found"}"#),
        }
    });
    *base_url_holder.lock().expect("lock base") = server.base_url().to_string();

    let client = server.test_client();
    let hist = fetch_repo_history(&client, "org/demo", Some("token-abc")).expect("fetch repo");
    assert_eq!(hist.repo, "org/demo");
    assert_eq!(hist.latest_stars(), 33);
    assert!(hist.stars.len() >= 31);
    assert_eq!(hist.releases.len(), 2);
    assert_eq!(hist.releases[0].tag, "v0.1.0-rc.1");
    assert!(hist.releases[0].prerelease);
    assert_eq!(hist.releases[1].tag, "v0.2.0");
    assert_eq!(
        hist.releases[1].date,
        NaiveDate::from_ymd(2025, 12, 1).expect("backfilled date")
    );
}

#[test]
fn github_stargazers_fallback_and_tags_release_source() {
    let base_url_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let base_for_handler = Arc::clone(&base_url_holder);
    let server = MockServer::start(move |req| {
        let base = base_for_handler.lock().expect("lock base").clone();
        match req.target.as_str() {
            "/repos/acme/taggy" => MockReply::json(
                200,
                r#"{"stargazers_count":3,"created_at":"2026-01-01T00:00:00Z"}"#,
            ),
            "/repos/acme/taggy/stargazers?per_page=100" => MockReply::json(
                200,
                r#"[
                    {"starred_at":"2026-01-05T10:00:00Z","user":{"login":"alice"}},
                    {"starred_at":"2026-01-05T12:00:00Z","user":{"login":"bob"}}
                ]"#,
            )
            .with_header(
                "Link",
                format!(r#"<{base}/repos/acme/taggy/stargazers?per_page=100&page=2>; rel="next""#),
            ),
            "/repos/acme/taggy/stargazers?per_page=100&page=2" => MockReply::json(
                200,
                r#"[{"starred_at":"2026-01-12T08:00:00Z","user":{"login":"carol"}}]"#,
            ),
            "/repos/acme/taggy/tags?per_page=100" => MockReply::json(
                200,
                r#"[
                    {"name":"latest","commit":{"sha":"sha0"}},
                    {"name":"v0.2.0","commit":{"sha":"sha2"}},
                    {"name":"v0.1.0-alpha.1","commit":{"sha":"sha1"}},
                    {"name":"v0.0.9","commit":{"sha":"sha-missing"}}
                ]"#,
            )
            .with_header(
                "Link",
                format!(r#"<{base}/repos/acme/taggy/tags?per_page=100&page=2>; rel="next""#),
            ),
            "/repos/acme/taggy/tags?per_page=100&page=2" => MockReply::json(200, "[]"),
            "/repos/acme/taggy/commits/sha2" => MockReply::json(
                200,
                r#"{"commit":{"committer":{"date":"2026-01-11T00:00:00Z"},"author":{"date":"2026-01-10T00:00:00Z"}}}"#,
            ),
            "/repos/acme/taggy/commits/sha1" => MockReply::json(
                200,
                r#"{"commit":{"committer":null,"author":{"date":"2026-01-03T00:00:00Z"}}}"#,
            ),
            _ => MockReply::json(404, "{}"),
        }
    });
    *base_url_holder.lock().expect("lock base") = server.base_url().to_string();

    let client = server.test_client();
    let hist = fetch_repo_history_with_source(&client, "acme/taggy", None, ReleaseSource::Tags)
        .expect("fallback + tags");
    assert_eq!(hist.latest_stars(), 3);
    assert_eq!(hist.stars[0].value, 2);
    assert_eq!(hist.stars[1].value, 3);
    assert!(server.requests().iter().any(|r| {
        r.target == "/repos/acme/taggy/stargazers?per_page=100"
            && r.headers.get("accept").map(String::as_str)
                == Some("application/vnd.github.star+json")
    }));
    assert_eq!(hist.releases.len(), 2);
    assert_eq!(hist.releases[0].tag, "v0.1.0-alpha.1");
    assert!(hist.releases[0].prerelease);
    assert_eq!(
        hist.releases[0].date,
        NaiveDate::from_ymd(2026, 1, 3).expect("author date")
    );
    assert_eq!(hist.releases[1].tag, "v0.2.0");
    assert_eq!(
        hist.releases[1].date,
        NaiveDate::from_ymd(2026, 1, 11).expect("committer date")
    );
    // When HTTP 202 stats warm-up retries are exhausted, fall back to paginated /stargazers instead of failing
    let server_202 = MockServer::start(|req| match req.target.as_str() {
        "/repos/acme/warming" => MockReply::json(
            200,
            r#"{"stargazers_count":2,"created_at":"2026-01-01T00:00:00Z"}"#,
        ),
        "/repos/acme/warming/stargazers/history?per_page=30&page=1" => {
            MockReply::json(202, r#"{"message":"still warming"}"#)
        }
        "/repos/acme/warming/stargazers?per_page=100" => MockReply::json(
            200,
            r#"[
                {"starred_at":"2026-01-02T00:00:00Z"},
                {"starred_at":"2026-01-04T00:00:00Z"}
            ]"#,
        ),
        "/repos/acme/warming/releases?per_page=100" => MockReply::json(200, "[]"),
        _ => MockReply::json(404, "{}"),
    });
    let warming =
        fetch_repo_history(&server_202.test_client(), "acme/warming", None).expect("202 fallback");
    assert_eq!(warming.latest_stars(), 2);
    assert_eq!(warming.stars[0].value, 1);
    assert_eq!(warming.stars[1].value, 2);
}

#[test]
fn github_repo_error_and_degradation_paths() {
    let server = MockServer::start(|req| match req.target.as_str() {
        "/repos/acme/empty-stars" => MockReply::json(
            200,
            r#"{"stargazers_count":0,"created_at":"2026-01-01T00:00:00Z"}"#,
        ),
        "/repos/acme/empty-stars/stargazers/history?per_page=30&page=1" => {
            MockReply::json(422, r#"{"message":"unprocessable"}"#)
        }
        "/repos/acme/empty-stars/stargazers?per_page=100" => {
            MockReply::json(403, r#"{"message":"forbidden"}"#)
        }
        "/repos/acme/broken-meta" => MockReply::json(404, "missing\nline2"),
        "/repos/acme/bad-json" => MockReply::json(200, "{not-json"),
        "/repos/acme/weekly-500"
        | "/repos/acme/weekly-bad-json"
        | "/repos/acme/fallback-500"
        | "/repos/acme/fallback-bad-json"
        | "/repos/acme/rel-500"
        | "/repos/acme/rel-bad-json"
        | "/repos/acme/tags-500"
        | "/repos/acme/tags-bad-json"
        | "/repos/acme/commit-500"
        | "/repos/acme/commit-bad-json" => MockReply::json(
            200,
            r#"{"stargazers_count":1,"created_at":"2026-01-01T00:00:00Z"}"#,
        ),
        "/repos/acme/weekly-500/stargazers/history?per_page=30&page=1"
        | "/repos/acme/fallback-500/stargazers?per_page=100"
        | "/repos/acme/rel-500/releases?per_page=100"
        | "/repos/acme/tags-500/tags?per_page=100"
        | "/repos/acme/commit-500/commits/s1" => MockReply::json(503, "down"),
        "/repos/acme/weekly-bad-json/stargazers/history?per_page=30&page=1"
        | "/repos/acme/fallback-bad-json/stargazers?per_page=100"
        | "/repos/acme/rel-bad-json/releases?per_page=100"
        | "/repos/acme/tags-bad-json/tags?per_page=100"
        | "/repos/acme/commit-bad-json/commits/s1" => MockReply::json(200, "not-json"),
        "/repos/acme/rel-500/stargazers/history?per_page=30&page=1"
        | "/repos/acme/rel-bad-json/stargazers/history?per_page=30&page=1"
        | "/repos/acme/tags-500/stargazers/history?per_page=30&page=1"
        | "/repos/acme/tags-bad-json/stargazers/history?per_page=30&page=1"
        | "/repos/acme/commit-500/stargazers/history?per_page=30&page=1"
        | "/repos/acme/commit-bad-json/stargazers/history?per_page=30&page=1" => MockReply::json(
            200,
            r#"[{"week":1767484800,"total":1,"days":[1,0,0,0,0,0,0]}]"#,
        ),
        "/repos/acme/commit-500/tags?per_page=100"
        | "/repos/acme/commit-bad-json/tags?per_page=100" => {
            MockReply::json(200, r#"[{"name":"v1.0.0","commit":{"sha":"s1"}}]"#)
        }
        _ => MockReply::json(404, "{}"),
    });

    let client = server.test_client();
    let empty_hist = fetch_repo_history(&client, "acme/empty-stars", None).expect("empty repo");
    assert_eq!(empty_hist.latest_stars(), 0);
    assert_eq!(empty_hist.releases.len(), 0);

    for bad_repo in ["noslash", "/onlyname", "onlyowner/", "a/b/c"] {
        assert!(matches!(
            fetch_repo_history(&client, bad_repo, None),
            Err(Error::InvalidInput(_))
        ));
    }
    for (repo, src) in [
        ("acme/broken-meta", ReleaseSource::Releases),
        ("acme/weekly-500", ReleaseSource::Releases),
        ("acme/fallback-500", ReleaseSource::Releases),
        ("acme/rel-500", ReleaseSource::Releases),
        ("acme/tags-500", ReleaseSource::Tags),
        ("acme/commit-500", ReleaseSource::Tags),
    ] {
        assert!(
            matches!(
                fetch_repo_history_with_source(&client, repo, None, src),
                Err(Error::Http { .. })
            ),
            "expected HTTP error for {repo}"
        );
    }
    for (repo, src) in [
        ("acme/bad-json", ReleaseSource::Releases),
        ("acme/weekly-bad-json", ReleaseSource::Releases),
        ("acme/fallback-bad-json", ReleaseSource::Releases),
        ("acme/rel-bad-json", ReleaseSource::Releases),
        ("acme/tags-bad-json", ReleaseSource::Tags),
        ("acme/commit-bad-json", ReleaseSource::Tags),
    ] {
        assert!(
            matches!(
                fetch_repo_history_with_source(&client, repo, None, src),
                Err(Error::Json { .. })
            ),
            "expected JSON error for {repo}"
        );
    }
}

fn start_org_mock_server() -> MockServer {
    let week_ts = NaiveDate::from_ymd(2026, 2, 1)
        .expect("sunday")
        .to_unix_days()
        * 86_400;
    let base_url_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let base_for_handler = Arc::clone(&base_url_holder);
    let server = MockServer::start(move |req| {
        let base = base_for_handler.lock().expect("lock base").clone();
        match req.target.as_str() {
            "/orgs/my-org/repos?type=public&per_page=100" => MockReply::json(
                200,
                r#"[
                    {"name":"alpha","full_name":"my-org/alpha","archived":false,"fork":false,"stargazers_count":5},
                    {"name":"beta","full_name":"my-org/beta","archived":false,"fork":false,"stargazers_count":2},
                    {"name":"old-fork","full_name":"my-org/old-fork","archived":false,"fork":true,"stargazers_count":99},
                    {"name":"old-arch","full_name":"my-org/old-arch","archived":true,"fork":false,"stargazers_count":88},
                    {"name":".github","full_name":"my-org/.github","archived":false,"fork":false,"stargazers_count":1}
                ]"#,
            )
            .with_header(
                "Link",
                format!(r#"<{base}/orgs/my-org/repos?type=public&per_page=100&page=2>; rel="next""#),
            ),
            "/orgs/my-org/repos?type=public&per_page=100&page=2" => MockReply::json(200, "[]"),
            "/orgs/bad-json-org/repos?type=public&per_page=100" => MockReply::json(200, "{bad"),
            "/repos/my-org/alpha/stargazers/history?per_page=30&page=1" => MockReply::json(
                200,
                format!(r#"[{{"week":{week_ts},"total":5,"days":[2,0,3,0,0,0,0]}}]"#),
            ),
            "/repos/my-org/alpha/stargazers?per_page=100" => MockReply::json(
                200,
                r#"[
                    {"starred_at":"2026-02-01T00:00:00Z","user":{"login":"alice"}},
                    {"starred_at":"2026-02-03T00:00:00Z","user":{"login":"bob"}}
                ]"#,
            ),
            "/repos/my-org/beta/stargazers?per_page=100" => {
                if req.headers.get("accept").map(String::as_str)
                    == Some("application/vnd.github.star+json")
                {
                    MockReply::json(
                        200,
                        r#"[
                            {"starred_at":"2026-02-05T00:00:00Z"},
                            {"starred_at":"2026-02-06T00:00:00Z"}
                        ]"#,
                    )
                } else {
                    MockReply::json(
                        200,
                        r#"[
                            {"login":"carol"},
                            {"login":"ghost-404"}
                        ]"#,
                    )
                }
            }
            "/users/alice" => MockReply::json(200, r#"{"location":"Beijing, China"}"#),
            "/users/bob" => MockReply::json(200, r#"{"location":"   "}"#),
            "/users/carol" => MockReply::json(200, r#"{"location":"San Francisco, CA"}"#),
            _ => MockReply::json(404, "{}"),
        }
    });
    *base_url_holder.lock().expect("lock base") = server.base_url().to_string();
    server
}

#[test]
fn github_org_history_aggregation_and_incremental_location_cache() {
    let server = start_org_mock_server();
    let client = server.test_client();

    assert!(matches!(
        fetch_org_history(&client, "   ", None, &[], None),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        fetch_org_history(&client, "missing-org", None, &[], None),
        Err(Error::Http { .. })
    ));
    assert!(matches!(
        fetch_org_history(&client, "bad-json-org", None, &[], None),
        Err(Error::Json { .. })
    ));

    // A whitespace-only token is treated as unauthenticated: never fires anonymous /users/* queries, and beta falls back to /stargazers
    let anon = fetch_org_history(
        &client,
        "my-org",
        Some("   "),
        &[".github".to_string()],
        None,
    )
    .expect("blank token treated as unauthenticated");
    assert_eq!(anon.user_locations.len(), 0);
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.target.starts_with("/users/"))
            .count(),
        0
    );
    assert!(anon.stars.len() >= 4);

    let first = fetch_org_history(
        &client,
        "my-org",
        Some("org-token"),
        &[".github".to_string()],
        None,
    )
    .expect("first org fetch");
    assert_eq!(first.repo_count, 2);
    assert_eq!(first.total_stars(), 7);
    assert_eq!(first.region_count(), 2);
    assert_eq!(first.user_locations.get("bob"), Some(&None));

    let user_calls_before = server
        .requests()
        .iter()
        .filter(|r| r.target.starts_with("/users/"))
        .count();
    assert_eq!(user_calls_before, 4);

    // Second incremental fetch reuses cached locations and preserves existing historical star points earlier than the incoming window
    let mut existing_with_early = first.clone();
    let early_day = NaiveDate::from_ymd(2025, 1, 1).expect("early");
    existing_with_early.stars.insert(
        0,
        DailyPoint {
            date: early_day,
            value: 1,
        },
    );
    let second = fetch_org_history(
        &client,
        "my-org",
        Some("org-token"),
        &["my-org/.github".to_string()],
        Some(&existing_with_early),
    )
    .expect("second org fetch");
    assert_eq!(second.countries, first.countries);
    assert_eq!(second.stars[0].date, early_day);
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.target.starts_with("/users/"))
            .count(),
        user_calls_before
    );
}

#[test]
fn github_org_rate_limit_does_not_poison_user_location_cache() {
    let server = MockServer::start(|req| match req.target.as_str() {
        "/orgs/limited/repos?type=public&per_page=100" => MockReply::json(
            200,
            r#"[{"name":"r1","full_name":"limited/r1","archived":false,"fork":false,"stargazers_count":2}]"#,
        ),
        "/repos/limited/r1/stargazers/history?per_page=30&page=1" => MockReply::json(
            200,
            r#"[{"week":1767484800,"total":2,"days":[2,0,0,0,0,0,0]}]"#,
        ),
        "/repos/limited/r1/stargazers?per_page=100" => {
            MockReply::json(200, r#"[{"login":"u1"},{"login":"u2"}]"#)
        }
        "/users/u1" => MockReply::json(403, r#"{"message":"API rate limit exceeded"}"#),
        "/users/u2" => MockReply::json(200, r#"{"location":"Tokyo, Japan"}"#),
        _ => MockReply::json(404, "{}"),
    });
    let hist = fetch_org_history(&server.test_client(), "limited", Some("tok"), &[], None)
        .expect("rate limit degrades gracefully");
    // On HTTP 403 rate limiting, stop remaining /users/* lookups immediately without caching u1 and poisoning the cache
    assert!(!hist.user_locations.contains_key("u1"));
    assert!(!hist.user_locations.contains_key("u2"));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.target == "/users/u2")
            .count(),
        0
    );
}

#[test]
fn crates_io_adapter_workspace_aggregation_and_errors() {
    let server = MockServer::start(|req| match req.target.as_str() {
        "/crates/pkg-a" => MockReply::json(200, r#"{"crate":{"downloads":500}}"#),
        "/crates/pkg-a/downloads" => MockReply::json(
            200,
            r#"{
                "version_downloads":[{"date":"2026-12-20","downloads":60}],
                "meta":{"extra_downloads":[{"date":"2026-12-21","downloads":40}]}
            }"#,
        ),
        "/crates/pkg-b" => MockReply::json(200, r#"{"crate":{"downloads":300}}"#),
        "/crates/pkg-b/downloads" => MockReply::json(
            200,
            r#"{"version_downloads":[{"date":"2026-12-20","downloads":30}],"meta":{"extra_downloads":[]}}"#,
        ),
        "/crates/bad-meta-json" | "/crates/bad-dl-json/downloads" => MockReply::json(200, "{bad"),
        "/crates/bad-dl" | "/crates/bad-dl-json" => {
            MockReply::json(200, r#"{"crate":{"downloads":10}}"#)
        }
        "/crates/bad-dl/downloads" => MockReply::json(500, "err"),
        _ => MockReply::json(404, "{}"),
    });
    let client = server
        .test_client()
        .with_crates_request_delay(Duration::from_millis(1));

    assert!(matches!(
        fetch_crates_downloads(&client, &[], None, None),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        fetch_crates_downloads(&client, &[" ".into(), String::new()], None, None),
        Err(Error::InvalidInput(_))
    ));
    let series = fetch_crates_downloads(
        &client,
        &["pkg-a".into(), "  ".into(), "pkg-b".into()],
        Some("Workspace".into()),
        Some("工作区".into()),
    )
    .expect("crates aggregation");
    assert_eq!(series.kind, SecondaryKind::Crates);
    assert_eq!(series.badge_label(false), "Workspace");
    assert_eq!(series.badge_label(true), "工作区");
    assert_eq!(series.points[0].value, 760);
    assert_eq!(series.points[1].value, 800);

    for name in ["missing-crate", "bad-dl"] {
        assert!(matches!(
            fetch_crates_downloads(&client, &[name.into()], None, None),
            Err(Error::Http { .. })
        ));
    }
    for name in ["bad-meta-json", "bad-dl-json"] {
        assert!(matches!(
            fetch_crates_downloads(&client, &[name.into()], None, None),
            Err(Error::Json { .. })
        ));
    }
}

#[test]
fn npm_secondary_adapter_chunking_and_errors() {
    let today = NaiveDate::today_utc();
    let npm_start = today.add_days(-600);
    let server = MockServer::start(move |req| match req.target.as_str() {
        path if path.starts_with("/npm/") && path.ends_with("/multi-chunk") => {
            if path.contains(&npm_start.to_string()) {
                MockReply::json(
                    200,
                    format!(
                        r#"{{"downloads":[{{"day":"{}","downloads":0}},{{"day":"{}","downloads":120}}]}}"#,
                        npm_start,
                        npm_start.add_days(1)
                    ),
                )
            } else {
                MockReply::json(
                    200,
                    format!(r#"{{"downloads":[{{"day":"{today}","downloads":80}}]}}"#),
                )
            }
        }
        path if path.starts_with("/npm/") && path.ends_with("/late-publish") => {
            if path.contains(&npm_start.to_string()) {
                MockReply::json(404, r#"{"error":"not found for range"}"#)
            } else {
                MockReply::json(
                    200,
                    format!(r#"{{"downloads":[{{"day":"{today}","downloads":77}}]}}"#),
                )
            }
        }
        path if path.starts_with("/npm/") && path.ends_with("/zero-pkg") => {
            MockReply::json(200, r#"{"downloads":[]}"#)
        }
        path if path.starts_with("/npm/") && path.ends_with("/bad-json") => {
            MockReply::json(200, "{bad")
        }
        path if path.starts_with("/npm/") && path.ends_with("/err-npm") => {
            MockReply::json(503, "down")
        }
        _ => MockReply::json(404, "{}"),
    });
    let client = server.test_client();

    assert!(matches!(
        fetch_npm_downloads(&client, &[], npm_start, None, None),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        fetch_npm_downloads(&client, &["  ".into()], npm_start, None, None),
        Err(Error::InvalidInput(_))
    ));
    // When an earlier range chunk returns 404, continue fetching subsequent chunks so later downloads are not lost
    let late_pub = fetch_npm_downloads(&client, &["late-publish".into()], npm_start, None, None)
        .expect("npm early 404 continues");
    assert_eq!(late_pub.latest_value(), 77);
    let npm_series = fetch_npm_downloads(
        &client,
        &["  ".into(), "multi-chunk".into()],
        npm_start,
        None,
        None,
    )
    .expect("npm chunked");
    assert_eq!(npm_series.points.len(), 2);
    assert_eq!(npm_series.points[0].value, 120);
    assert_eq!(npm_series.points[1].value, 200);
    assert_eq!(
        fetch_npm_downloads(&client, &["zero-pkg".into()], today, None, None)
            .expect("zero")
            .latest_value(),
        0
    );
    assert!(matches!(
        fetch_npm_downloads(&client, &["missing-npm".into()], today, None, None),
        Err(Error::Http { .. })
    ));
    assert!(matches!(
        fetch_npm_downloads(&client, &["err-npm".into()], today, None, None),
        Err(Error::Http { .. })
    ));
    assert!(matches!(
        fetch_npm_downloads(&client, &["bad-json".into()], today, None, None),
        Err(Error::Json { .. })
    ));
}

#[test]
fn pypi_secondary_adapter_baseline_stitching_and_errors() {
    let server = MockServer::start(|req| match req.target.as_str() {
        "/pypi/my-pkg/overall?mirrors=false" => MockReply::json(
            200,
            r#"{"data":[{"date":"2026-12-20","downloads":25},{"date":"2026-12-21","downloads":35}]}"#,
        ),
        "/pypi/empty-pkg/overall?mirrors=false" => MockReply::json(200, r#"{"data":[]}"#),
        "/pypi/bad-json/overall?mirrors=false" => MockReply::json(200, "{bad"),
        _ => MockReply::json(404, "{}"),
    });
    let client = server.test_client();

    assert!(matches!(
        fetch_pypi_downloads(&client, &[], None, None, None),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        fetch_pypi_downloads(&client, &["  ".into()], None, None, None),
        Err(Error::InvalidInput(_))
    ));
    let prev_pypi = SecondarySeries {
        kind: SecondaryKind::Pypi,
        label_en: None,
        label_zh: None,
        packages: vec![],
        points: vec![DailyPoint {
            date: NaiveDate::from_ymd(2026, 10, 1).expect("d1"),
            value: 1_000,
        }],
    };
    let pypi_series = fetch_pypi_downloads(
        &client,
        &["My-Pkg".into(), " ".into()],
        Some(&prev_pypi),
        None,
        None,
    )
    .expect("pypi with baseline");
    assert_eq!(pypi_series.points[0].value, 1_025);
    assert_eq!(pypi_series.points[1].value, 1_060);
    // Preserve existing PyPI baseline instead of resetting to zero on empty increments
    assert_eq!(
        fetch_pypi_downloads(&client, &["empty-pkg".into()], Some(&prev_pypi), None, None)
            .expect("empty preserves baseline")
            .latest_value(),
        1_000
    );
    assert_eq!(
        fetch_pypi_downloads(&client, &["empty-pkg".into()], None, None, None)
            .expect("empty without baseline")
            .latest_value(),
        0
    );
    assert!(matches!(
        fetch_pypi_downloads(&client, &["missing-pkg".into()], None, None, None),
        Err(Error::Http { .. })
    ));
    assert!(matches!(
        fetch_pypi_downloads(&client, &["bad-json".into()], None, None, None),
        Err(Error::Json { .. })
    ));
}

fn start_cli_mock_server() -> MockServer {
    let week_ts = NaiveDate::from_ymd(2026, 3, 1)
        .expect("sunday")
        .to_unix_days()
        * 86_400;
    MockServer::start(move |req| match req.target.as_str() {
        "/repos/acme/app" => MockReply::json(
            200,
            r#"{"stargazers_count":12,"created_at":"2026-02-20T00:00:00Z"}"#,
        ),
        "/repos/acme/app/stargazers/history?per_page=30&page=1" => MockReply::json(
            200,
            format!(r#"[{{"week":{week_ts},"total":12,"days":[4,0,8,0,0,0,0]}}]"#),
        ),
        "/repos/acme/app/releases?per_page=100" => MockReply::json(
            200,
            r#"[{"tag_name":"v1.0.0","draft":false,"prerelease":false,"published_at":"2026-03-05T00:00:00Z","created_at":"2026-03-05T00:00:00Z"}]"#,
        ),
        "/repos/acme/app/tags?per_page=100" => {
            MockReply::json(200, r#"[{"name":"v1.0.0","commit":{"sha":"abc"}}]"#)
        }
        "/repos/acme/app/commits/abc" => MockReply::json(
            200,
            r#"{"commit":{"committer":{"date":"2026-03-05T00:00:00Z"},"author":null}}"#,
        ),
        "/crates/acme-crate" => MockReply::json(200, r#"{"crate":{"downloads":400}}"#),
        "/crates/acme-crate/downloads" => MockReply::json(
            200,
            r#"{"version_downloads":[{"date":"2026-03-05","downloads":50}]}"#,
        ),
        path if path.starts_with("/npm/") => MockReply::json(
            200,
            r#"{"downloads":[{"day":"2026-03-05","downloads":90}]}"#,
        ),
        "/pypi/acme-py/overall?mirrors=false" => {
            MockReply::json(200, r#"{"data":[{"date":"2026-03-05","downloads":70}]}"#)
        }
        "/orgs/acme/repos?type=public&per_page=100" => MockReply::json(
            200,
            r#"[{"name":"app","full_name":"acme/app","archived":false,"fork":false,"stargazers_count":12}]"#,
        ),
        "/repos/acme/app/stargazers?per_page=100" => MockReply::json(
            200,
            r#"[{"starred_at":"2026-03-01T00:00:00Z","user":{"login":"dev1"}}]"#,
        ),
        "/users/dev1" => MockReply::json(200, r#"{"location":"Tokyo, Japan"}"#),
        _ => MockReply::json(404, "{}"),
    })
}

#[test]
fn cli_end_to_end_repo_registry_secondary_modes() {
    let dir = temp_test_dir("cli_repo_e2e");
    let server = start_cli_mock_server();
    let client = server.test_client();
    let repo_hist = dir.join("data/history.json");
    let repo_out = dir.join("charts");

    let cli_crates = Cli::try_parse_from([
        "fy-starchart",
        "repo",
        "--repo",
        "acme/app",
        "--token",
        "tok",
        "--history",
        repo_hist.to_str().expect("path"),
        "--output-dir",
        repo_out.to_str().expect("path"),
        "--secondary",
        "crates",
        "--packages",
        "acme-crate",
        "--release-source",
        "tags",
        "--header-style",
        "badges",
        "--langs",
        "en,en,zh-CN",
        "--themes",
        "dark,dark,light",
        "--dark-primary",
        "#f59e0b",
        "--light-primary",
        "#d97706",
        "--dark-secondary",
        "#3fb950",
        "--light-secondary",
        "#2e7d32",
        "--user-agent",
        "e2e-cli/1.0",
    ])
    .expect("parse repo crates");
    run_with_client(cli_crates, &client).expect("run repo crates");
    assert!(repo_out.join("star-chart.en.dark.svg").exists());

    for (sec, extra) in [
        ("npm", vec!["--packages", "acme-js"]),
        ("pypi", vec!["--packages", "acme-py"]),
        ("none", vec![]),
    ] {
        let mut argv = vec![
            "fy-starchart",
            "repo",
            "--repo",
            "acme/app",
            "--history",
            repo_hist.to_str().expect("path"),
            "--output-dir",
            repo_out.to_str().expect("path"),
            "--secondary",
            sec,
            "--release-source",
            "releases",
            "--header-style",
            "legend",
            "--langs",
            "en",
            "--themes",
            "light",
        ];
        argv.extend(extra);
        let cli = Cli::try_parse_from(argv).expect("parse secondary");
        run_with_client(cli, &client).expect("run secondary");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_end_to_end_repo_custom_series_mode() {
    let dir = temp_test_dir("cli_repo_custom");
    let server = start_cli_mock_server();
    let client = server.test_client();
    let repo_hist = dir.join("data/history.json");
    let repo_out = dir.join("charts");

    let cli_missing = Cli::try_parse_from([
        "fy-starchart",
        "repo",
        "--repo",
        "acme/app",
        "--history",
        repo_hist.to_str().expect("path"),
        "--output-dir",
        repo_out.to_str().expect("path"),
        "--secondary",
        "custom",
    ])
    .expect("parse custom missing");
    assert!(matches!(
        run_with_client(cli_missing, &client),
        Err(Error::InvalidInput(_))
    ));

    let csv_path = dir.join("custom.csv");
    std::fs::write(&csv_path, "date,value\n2026-03-01,10\n2026-03-05,50\n").expect("write csv");
    let cli_ok = Cli::try_parse_from([
        "fy-starchart",
        "repo",
        "--repo",
        "acme/app",
        "--history",
        repo_hist.to_str().expect("path"),
        "--output-dir",
        repo_out.to_str().expect("path"),
        "--secondary",
        "custom",
        "--custom-file",
        csv_path.to_str().expect("path"),
        "--secondary-label-en",
        "Downloads",
        "--secondary-label-zh",
        "下载",
    ])
    .expect("parse custom ok");
    run_with_client(cli_ok, &client).expect("run custom ok");
    assert!(repo_out.join("star-chart.en.dark.svg").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_end_to_end_org_and_offline_render() {
    let dir = temp_test_dir("cli_org_e2e");
    let server = start_cli_mock_server();
    let client = server.test_client();

    let org_hist = dir.join("data/org-history.json");
    let org_out = dir.join("org-charts");
    let cfg_path = dir.join("org.toml");
    std::fs::write(
        &cfg_path,
        format!(
            "org = \"acme\"\nhistory = \"{}\"\noutput_dir = \"{}\"\nexclude_repos = [\".github\"]\nthemes = [\"dark\"]\nlangs = [\"zh-CN\"]\n",
            org_hist.to_str().expect("path").replace('\\', "/"),
            org_out.to_str().expect("path").replace('\\', "/")
        ),
    )
    .expect("write org toml");

    let cli_org_cfg = Cli::try_parse_from([
        "fy-starchart",
        "org",
        "--token",
        "tok",
        "--config",
        cfg_path.to_str().expect("path"),
    ])
    .expect("parse org cfg");
    run_with_client(cli_org_cfg, &client).expect("run org cfg");
    assert!(org_out.join("org-overview.zh-CN.dark.svg").exists());

    let cli_org_inc = Cli::try_parse_from([
        "fy-starchart",
        "org",
        "--org",
        "acme",
        "--token",
        "tok",
        "--exclude-repos",
        ".github",
        "--history",
        org_hist.to_str().expect("path"),
        "--output-dir",
        org_out.to_str().expect("path"),
    ])
    .expect("parse org inc");
    run_with_client(cli_org_inc, &client).expect("run org inc");

    let org_render_out = dir.join("org-rerender");
    let cli_render_org = Cli::try_parse_from([
        "fy-starchart",
        "render",
        "--input",
        org_hist.to_str().expect("path"),
        "--output-dir",
        org_render_out.to_str().expect("path"),
    ])
    .expect("parse render org");
    run_with_client(cli_render_org, &client).expect("render org");
    assert!(org_render_out.join("org-overview.en.dark.svg").exists());

    match HistorySnapshot::load(&org_hist).expect("load org snap") {
        HistorySnapshot::Org(OrgHistory {
            org,
            repo_count,
            countries,
            ..
        }) => {
            assert_eq!(org, "acme");
            assert_eq!(repo_count, 1);
            assert_eq!(countries[0].code, "JP");
        }
        HistorySnapshot::Repo(_) => panic!("expected org snapshot"),
        _ => panic!("unexpected snapshot variant"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_rejects_mismatched_snapshot_schemas_and_missing_targets() {
    let dir = temp_test_dir("cli_schema_guards");
    let server = start_cli_mock_server();
    let client = server.test_client();

    let org_hist = dir.join("org.json");
    let repo_hist = dir.join("repo.json");
    let cli_org = Cli::try_parse_from([
        "fy-starchart",
        "org",
        "--org",
        "acme",
        "--history",
        org_hist.to_str().expect("path"),
        "--output-dir",
        dir.join("o").to_str().expect("path"),
    ])
    .expect("parse org");
    run_with_client(cli_org, &client).expect("run org");

    let cli_repo = Cli::try_parse_from([
        "fy-starchart",
        "repo",
        "--repo",
        "acme/app",
        "--history",
        repo_hist.to_str().expect("path"),
        "--output-dir",
        dir.join("r").to_str().expect("path"),
    ])
    .expect("parse repo");
    run_with_client(cli_repo, &client).expect("run repo");

    for argv in [
        vec![
            "fy-starchart",
            "repo",
            "--repo",
            "acme/app",
            "--history",
            org_hist.to_str().expect("path"),
        ],
        vec![
            "fy-starchart",
            "org",
            "--org",
            "acme",
            "--history",
            repo_hist.to_str().expect("path"),
        ],
        vec!["fy-starchart", "repo"],
        vec!["fy-starchart", "org"],
    ] {
        let cli = Cli::try_parse_from(argv).expect("parse err case");
        assert!(matches!(
            run_with_client(cli, &client),
            Err(Error::InvalidInput(_))
        ));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn binary_entrypoint_success_and_failure_exit_codes() {
    let bin = env!("CARGO_BIN_EXE_fy-starchart");
    let dir = temp_test_dir("bin_smoke");
    let demo_out = dir.join("demo");

    let ok_out = Command::new(bin)
        .args([
            "demo",
            "--no-animate",
            "--output-dir",
            demo_out.to_str().expect("path"),
        ])
        .output()
        .expect("spawn demo");
    assert!(
        ok_out.status.success(),
        "demo stderr: {}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    assert!(demo_out.join("repo-single.en.dark.svg").exists());

    let missing_file = dir.join("does-not-exist.json");
    let err_out = Command::new(bin)
        .args(["render", "--input", missing_file.to_str().expect("path")])
        .output()
        .expect("spawn render err");
    assert!(!err_out.status.success());
    let stderr = String::from_utf8_lossy(&err_out.stderr);
    assert!(stderr.contains("error:"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_animate_override_and_nested_init_parent_dirs() {
    let dir = temp_test_dir("cli_anim_init");
    let client = HttpClient::new(None);

    // init automatically creates missing nested parent directories
    let nested_cfg = dir.join("nested/cfg/fy-starchart.toml");
    let init_cli = Cli::try_parse_from([
        "fy-starchart",
        "init",
        "--output",
        nested_cfg.to_str().expect("path"),
    ])
    .expect("parse nested init");
    run_with_client(init_cli, &client).expect("nested init creates parent dirs");
    assert!(nested_cfg.exists());

    // --animate explicitly overrides no_animate = true from the config file
    let snap_path = dir.join("org.json");
    HistorySnapshot::Org(fy_starchart::model::sample_org_history())
        .save(&snap_path)
        .expect("save org snap");
    let static_cfg = dir.join("static.toml");
    std::fs::write(&static_cfg, "no_animate = true\n").expect("write static cfg");
    let anim_out = dir.join("animated-override");
    let cli_anim = Cli::try_parse_from([
        "fy-starchart",
        "render",
        "--input",
        snap_path.to_str().expect("path"),
        "--config",
        static_cfg.to_str().expect("path"),
        "--animate",
        "--langs",
        "en,en",
        "--themes",
        "dark,dark",
        "--output-dir",
        anim_out.to_str().expect("path"),
    ])
    .expect("parse animate override");
    run_with_client(cli_anim, &client).expect("render animate override");
    let anim_svg = std::fs::read_to_string(anim_out.join("org-overview.en.dark.svg")).unwrap();
    assert!(anim_svg.contains("<style>"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn github_stargazers_fallback_403_returns_error_and_preserves_existing_snapshot() {
    let dir = temp_test_dir("fallback_403_guard");
    let snap_path = dir.join("data/history.toml");
    let existing_snap = HistorySnapshot::Repo(fy_starchart::model::RepoHistory {
        repo: "acme/rate-limited".into(),
        updated_at: NaiveDate::from_ymd(2026, 2, 1).unwrap(),
        stars: vec![
            DailyPoint {
                date: NaiveDate::from_ymd(2026, 1, 1).unwrap(),
                value: 20,
            },
            DailyPoint {
                date: NaiveDate::from_ymd(2026, 2, 1).unwrap(),
                value: 100,
            },
        ],
        releases: vec![],
        secondary: None,
    });
    existing_snap.save(&snap_path).unwrap();
    let original_bytes = std::fs::read(&snap_path).unwrap();

    // Cover both page-1 and page-2 HTTP 403 rate-limit failures
    for fail_on_page2 in [false, true] {
        let base_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let base_ref = Arc::clone(&base_holder);
        let server = MockServer::start(move |req| {
            let base = base_ref.lock().unwrap().clone();
            match req.target.as_str() {
                "/repos/acme/rate-limited" => MockReply::json(
                    200,
                    r#"{"stargazers_count":150,"created_at":"2025-12-01T00:00:00Z"}"#,
                ),
                "/repos/acme/rate-limited/stargazers/history?per_page=30&page=1" => {
                    MockReply::json(404, "{}")
                }
                "/repos/acme/rate-limited/stargazers?per_page=100" if !fail_on_page2 => {
                    MockReply::json(403, r#"{"message":"API rate limit exceeded"}"#)
                }
                "/repos/acme/rate-limited/stargazers?per_page=100" => MockReply::json(
                    200,
                    r#"[{"starred_at":"2026-01-01T00:00:00Z","user":{"login":"u1"}}]"#,
                )
                .with_header(
                    "Link",
                    format!(
                        r#"<{base}/repos/acme/rate-limited/stargazers?per_page=100&page=2>; rel="next""#
                    ),
                ),
                "/repos/acme/rate-limited/stargazers?per_page=100&page=2" => {
                    MockReply::json(403, r#"{"message":"API rate limit exceeded"}"#)
                }
                _ => MockReply::json(404, "{}"),
            }
        });
        *base_holder.lock().unwrap() = server.base_url().to_string();

        let cli = Cli::try_parse_from([
            "fy-starchart",
            "repo",
            "--repo",
            "acme/rate-limited",
            "--history",
            snap_path.to_str().unwrap(),
            "--output-dir",
            dir.join("charts").to_str().unwrap(),
        ])
        .unwrap();
        let err = run_with_client(cli, &server.test_client()).expect_err("403 must fail");
        assert!(matches!(err, Error::Http { .. }));
        // Existing snapshot remains byte-for-byte untouched
        assert_eq!(std::fs::read(&snap_path).unwrap(), original_bytes);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_switching_crates_to_pypi_does_not_contaminate_pypi_baseline() {
    let dir = temp_test_dir("cross_source_pypi_guard");
    let server = start_cli_mock_server();
    let client = server.test_client();
    let hist_path = dir.join("data/history.toml");
    let out_dir = dir.join("charts");

    // 1. Fetch crates.io first (cumulative 400)
    let cli_crates = Cli::try_parse_from([
        "fy-starchart",
        "repo",
        "--repo",
        "acme/app",
        "--history",
        hist_path.to_str().unwrap(),
        "--output-dir",
        out_dir.to_str().unwrap(),
        "--secondary",
        "crates",
        "--packages",
        "acme-crate",
    ])
    .unwrap();
    run_with_client(cli_crates, &client).unwrap();

    // 2. Switch secondary axis to PyPI (70 downloads); crates.io's 400 must not leak into PyPI baseline
    let cli_pypi = Cli::try_parse_from([
        "fy-starchart",
        "repo",
        "--repo",
        "acme/app",
        "--history",
        hist_path.to_str().unwrap(),
        "--output-dir",
        out_dir.to_str().unwrap(),
        "--secondary",
        "pypi",
        "--packages",
        "acme-py",
    ])
    .unwrap();
    run_with_client(cli_pypi, &client).unwrap();

    let loaded = HistorySnapshot::load(&hist_path).unwrap();
    match loaded {
        HistorySnapshot::Repo(r) => {
            let sec = r.secondary.expect("pypi secondary");
            assert_eq!(sec.kind, SecondaryKind::Pypi);
            assert_eq!(sec.packages, vec!["acme-py".to_string()]);
            assert_eq!(sec.latest_value(), 70);
        }
        _ => panic!("expected repo snapshot"),
    }

    // Direct library call passing a crates series must also never contaminate the PyPI baseline
    let crates_sec = SecondarySeries {
        kind: SecondaryKind::Crates,
        label_en: None,
        label_zh: None,
        packages: vec!["acme-crate".into()],
        points: vec![DailyPoint {
            date: NaiveDate::from_ymd(2026, 1, 1).unwrap(),
            value: 500_000,
        }],
    };
    let pypi_direct =
        fetch_pypi_downloads(&client, &["acme-py".into()], Some(&crates_sec), None, None).unwrap();
    assert_eq!(pypi_direct.latest_value(), 70);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn github_cross_origin_next_link_rejected_and_unquoted_rel_next_accepted() {
    let base_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let base_ref = Arc::clone(&base_holder);
    let server = MockServer::start(move |req| {
        let base = base_ref.lock().unwrap().clone();
        match req.target.as_str() {
            "/repos/acme/evil-link" | "/repos/acme/unquoted-link" => MockReply::json(
                200,
                r#"{"stargazers_count":1,"created_at":"2026-01-01T00:00:00Z"}"#,
            ),
            "/repos/acme/evil-link/stargazers/history?per_page=30&page=1"
            | "/repos/acme/unquoted-link/stargazers/history?per_page=30&page=1" => {
                MockReply::json(204, "")
            }
            "/repos/acme/evil-link/stargazers?per_page=100" => {
                MockReply::json(200, r#"[{"starred_at":"2026-01-02T00:00:00Z"}]"#)
                    .with_header("Link", r#"<http://127.0.0.1:1/steal-token>; rel="next""#)
            }
            "/repos/acme/unquoted-link/stargazers?per_page=100" => {
                MockReply::json(200, r#"[{"starred_at":"2026-01-02T00:00:00Z"}]"#).with_header(
                    "Link",
                    format!(
                        "<{base}/repos/acme/unquoted-link/stargazers?per_page=100&page=2>; REL=NEXT"
                    ),
                )
            }
            "/repos/acme/unquoted-link/stargazers?per_page=100&page=2" => {
                MockReply::json(200, "[]")
            }
            "/repos/acme/unquoted-link/releases?per_page=100" => MockReply::json(200, "[]"),
            _ => MockReply::json(404, "{}"),
        }
    });
    *base_holder.lock().unwrap() = server.base_url().to_string();
    let client = server.test_client();

    let err = fetch_repo_history(&client, "acme/evil-link", Some("secret-token"))
        .expect_err("cross-origin next link must be blocked");
    assert!(matches!(err, Error::Http { .. }));
    assert!(err.to_string().contains("cross-origin"));

    let ok = fetch_repo_history(&client, "acme/unquoted-link", Some("tok")).unwrap();
    assert_eq!(ok.latest_stars(), 1);
}

#[test]
fn http_client_honors_retry_after_and_adapters_dedup_packages() {
    let attempts = Arc::new(Mutex::new(0_usize));
    let att_ref = Arc::clone(&attempts);
    let server = MockServer::start(move |req| match req.target.as_str() {
        "/crates/my-crate" => {
            let mut n = att_ref.lock().unwrap();
            *n += 1;
            if *n == 1 {
                MockReply::json(429, "slow down").with_header("Retry-After", "0")
            } else {
                MockReply::json(200, r#"{"crate":{"downloads":120}}"#)
            }
        }
        "/crates/my-crate/downloads" => MockReply::json(
            200,
            r#"{"version_downloads":[{"date":"2026-12-20","downloads":20}]}"#,
        ),
        path if path.starts_with("/npm/") && path.ends_with("/@scope/pkg") => MockReply::json(
            200,
            r#"{"downloads":[{"day":"2026-12-20","downloads":45}]}"#,
        ),
        "/pypi/my-pkg/overall?mirrors=false" => {
            MockReply::json(200, r#"{"data":[{"date":"2026-12-20","downloads":30}]}"#)
        }
        _ => MockReply::json(404, "{}"),
    });
    let client = server
        .test_client()
        .with_retry_base_delay(Duration::from_millis(1));

    // crates.io: my-crate and MY_CRATE deduplicate equivalently and are fetched only once
    let crates_res =
        fetch_crates_downloads(&client, &["my-crate".into(), "MY_CRATE".into()], None, None)
            .unwrap();
    assert_eq!(crates_res.latest_value(), 120);
    assert_eq!(crates_res.packages, vec!["my-crate".to_string()]);

    // npm: @scope/pkg and @SCOPE/pkg deduplicate while supporting scoped paths
    let today = NaiveDate::today_utc();
    let npm_res = fetch_npm_downloads(
        &client,
        &["@scope/pkg".into(), "@SCOPE/pkg".into()],
        today,
        None,
        None,
    )
    .unwrap();
    assert_eq!(npm_res.latest_value(), 45);
    assert_eq!(npm_res.packages, vec!["@scope/pkg".to_string()]);

    // PyPI: PEP 503 canonical deduplication (My_Pkg / my.pkg / my-pkg are equivalent)
    let pypi_res = fetch_pypi_downloads(
        &client,
        &["My_Pkg".into(), "my.pkg".into(), "my-pkg".into()],
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(pypi_res.latest_value(), 30);
    assert_eq!(pypi_res.packages, vec!["my-pkg".to_string()]);
}

#[test]
fn github_org_single_pass_fallback_identity_guard_and_geo_preservation() {
    let server = MockServer::start(|req| match req.target.as_str() {
        "/orgs/singlepass/repos?type=public&per_page=100" => MockReply::json(
            200,
            r#"[{"name":"r1","full_name":"singlepass/r1","archived":false,"fork":false,"stargazers_count":2}]"#,
        ),
        "/repos/singlepass/r1/stargazers?per_page=100" => MockReply::json(
            200,
            r#"[
                {"starred_at":"2026-02-01T00:00:00Z","user":{"login":"alice"}},
                {"starred_at":"2026-02-02T00:00:00Z","user":{"login":"bob"}}
            ]"#,
        ),
        "/users/alice" => MockReply::json(200, r#"{"location":"Beijing, China"}"#),
        "/users/bob" => MockReply::json(200, r#"{"location":"Chicago, IL"}"#),
        _ => MockReply::json(404, "{}"),
    });
    let client = server.test_client();

    let first = fetch_org_history(&client, "singlepass", Some("tok"), &[], None).unwrap();
    assert_eq!(first.region_count(), 2);
    // Verify /stargazers is requested only in a single pass (no duplicate second pass for logins)
    let stargazer_reqs = server
        .requests()
        .iter()
        .filter(|r| r.target == "/repos/singlepass/r1/stargazers?per_page=100")
        .count();
    assert_eq!(stargazer_reqs, 1);

    // Unauthenticated re-run preserves existing country distribution instead of clearing it
    let no_tok = fetch_org_history(&client, "singlepass", None, &[], Some(&first)).unwrap();
    assert_eq!(no_tok.countries, first.countries);

    // Mismatched existing snapshot organization fails immediately
    assert!(matches!(
        fetch_org_history(&client, "other-org", Some("tok"), &[], Some(&first)),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn cli_fail_fast_rejects_invalid_inputs_before_network() {
    let dir = temp_test_dir("cli_fail_fast");
    let server = MockServer::start(|_| MockReply::json(500, "should not be called"));
    let client = server.test_client();

    let wrong_repo_snap = dir.join("wrong-repo.toml");
    HistorySnapshot::Repo(fy_starchart::model::RepoHistory {
        repo: "other/repo".into(),
        updated_at: NaiveDate::from_ymd(2026, 1, 1).unwrap(),
        stars: vec![],
        releases: vec![],
        secondary: None,
    })
    .save(&wrong_repo_snap)
    .unwrap();

    for argv in [
        vec![
            "fy-starchart",
            "repo",
            "--repo",
            "acme/app",
            "--history",
            wrong_repo_snap.to_str().unwrap(),
        ],
        vec![
            "fy-starchart",
            "repo",
            "--repo",
            "acme/app",
            "--secondary",
            "crates",
        ],
        vec![
            "fy-starchart",
            "repo",
            "--repo",
            "acme/app",
            "--secondary",
            "custom",
        ],
        vec![
            "fy-starchart",
            "repo",
            "--repo",
            "acme/app",
            "--file-prefix",
            "../../evil",
        ],
    ] {
        let cli = Cli::try_parse_from(argv).unwrap();
        assert!(matches!(
            run_with_client(cli, &client),
            Err(Error::InvalidInput(_))
        ));
    }
    assert_eq!(
        server.requests().len(),
        0,
        "fail-fast validations must trigger zero network calls"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_migrates_legacy_json_to_toml_and_honors_release_date_published() {
    let dir = temp_test_dir("cli_migrate_and_reldate");
    let server = MockServer::start(|req| match req.target.as_str() {
        "/repos/acme/app" => MockReply::json(
            200,
            r#"{"stargazers_count":20,"created_at":"2026-02-01T00:00:00Z"}"#,
        ),
        "/repos/acme/app/stargazers/history?per_page=30&page=1" => {
            let ts = NaiveDate::from_ymd(2026, 3, 1).unwrap().to_unix_days() * 86_400;
            MockReply::json(
                200,
                format!(r#"[{{"week":{ts},"days":[10,0,10,0,0,0,0]}}]"#),
            )
        }
        "/repos/acme/app/releases?per_page=100" => MockReply::json(
            200,
            r#"[{"tag_name":"v1.0.0","draft":false,"prerelease":false,"published_at":"2026-03-10T00:00:00Z","created_at":"2026-01-15T00:00:00Z"}]"#,
        ),
        _ => MockReply::json(404, "{}"),
    });
    let client = server.test_client();

    let legacy_json = dir.join("data/history.json");
    let target_toml = dir.join("data/history.toml");
    let early_day = NaiveDate::from_ymd(2025, 6, 1).unwrap();
    HistorySnapshot::Repo(fy_starchart::model::RepoHistory {
        repo: "acme/app".into(),
        updated_at: early_day,
        stars: vec![DailyPoint {
            date: early_day,
            value: 3,
        }],
        releases: vec![],
        secondary: None,
    })
    .save(&legacy_json)
    .unwrap();
    assert!(!target_toml.exists());

    let migrate_cli = Cli::try_parse_from([
        "fy-starchart",
        "repo",
        "--repo",
        "acme/app",
        "--history",
        target_toml.to_str().unwrap(),
        "--output-dir",
        dir.join("charts").to_str().unwrap(),
        "--release-date",
        "published",
    ])
    .unwrap();
    run_with_client(migrate_cli, &client).unwrap();

    assert!(target_toml.exists());
    match HistorySnapshot::load(&target_toml).unwrap() {
        HistorySnapshot::Repo(r) => {
            assert_eq!(
                r.stars[0],
                DailyPoint {
                    date: early_day,
                    value: 3
                }
            );
            assert_eq!(
                r.releases[0].date,
                NaiveDate::from_ymd(2026, 3, 10).unwrap()
            );
        }
        _ => panic!("expected repo snapshot"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}
