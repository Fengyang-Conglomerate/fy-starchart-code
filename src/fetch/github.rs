//! GitHub data fetching adapter: single-repo `/stargazers/history` (with HTTP 202 retries and paginated `/stargazers` fallback),
//! `/releases` / `/tags` listings, and multi-repo organization cumulative star & public stargazer location aggregation.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::config::{ReleaseDateStrategy, ReleaseSource};
use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::{HttpClient, is_same_origin, parse_next_link};
use crate::geo::aggregate_locations;
use crate::layout::release::{SemVer, sort_releases};
use crate::model::{DailyPoint, OrgHistory, ReleaseEvent, RepoHistory, normalize_daily_series};
use crate::refined::{parse_org_name, parse_repo_id, split_repo_id};

const MAX_TAG_DATE_LOOKUPS: usize = 60;
const MAX_TAG_PAGES: usize = 10;
const MAX_RELEASE_PAGES: usize = 50;
const MAX_ORG_REPO_PAGES: usize = 50;
const MAX_NEW_USER_LOCATION_LOOKUPS: usize = 200;

#[derive(Debug, Deserialize)]
struct RepoMeta {
    stargazers_count: u64,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct WeeklyStarBucket {
    week: i64,
    days: [u64; 7],
}

#[derive(Debug, Deserialize)]
struct StargazerTimestamp {
    starred_at: String,
    #[serde(default)]
    user: Option<StargazerUserStub>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum StargazerLoginItem {
    Direct { login: String },
    Wrapped { user: Option<StargazerUserStub> },
}

#[derive(Debug, Deserialize)]
struct StargazerUserStub {
    login: String,
}

enum UserLocationOutcome {
    Found(Option<String>),
    RateLimited,
    TransientError,
}

#[derive(Debug, Deserialize)]
struct GithubUserProfile {
    location: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct GithubTag {
    name: String,
    commit: GithubTagCommit,
}

#[derive(Debug, Deserialize)]
struct GithubTagCommit {
    sha: String,
}

#[derive(Debug, Deserialize)]
struct GithubCommitDetail {
    commit: GithubCommitMeta,
}

#[derive(Debug, Deserialize)]
struct GithubCommitMeta {
    committer: Option<GithubCommitPerson>,
    author: Option<GithubCommitPerson>,
}

#[derive(Debug, Deserialize)]
struct GithubCommitPerson {
    date: String,
}

#[derive(Debug, Deserialize)]
struct OrgRepoItem {
    name: String,
    full_name: String,
    archived: bool,
    fork: bool,
    stargazers_count: u64,
}

type WeeklyBuckets = Vec<(i64, [u64; 7])>;

struct FallbackStargazersResult {
    points: Vec<DailyPoint>,
    logins: Vec<String>,
    complete: bool,
}

/// Expands weekly buckets from `/stargazers/history` into an ascending cumulative [`DailyPoint`] series.
///
/// Per API contract, `week` is the Unix timestamp (seconds) for Sunday 00:00 UTC and `days` holds daily star gains from Sunday through Saturday.
#[must_use]
pub fn expand_weekly_history(
    buckets: &[(i64, [u64; 7])],
    today: NaiveDate,
    authoritative_total: Option<u64>,
    created_at: Option<NaiveDate>,
) -> Vec<DailyPoint> {
    let mut daily_gains: BTreeMap<NaiveDate, u64> = BTreeMap::new();
    for &(week_ts, days) in buckets {
        let week_start = NaiveDate::from_unix_timestamp(week_ts);
        for (offset, &count) in days.iter().enumerate() {
            let date = week_start.add_days(i64::try_from(offset).unwrap_or(0));
            if date <= today {
                *daily_gains.entry(date).or_insert(0) += count;
            }
        }
    }

    let mut cumulative: Vec<DailyPoint> = Vec::new();
    let mut running = 0_u64;
    let mut seen_nonzero = false;

    for (date, gain) in daily_gains {
        running = running.saturating_add(gain);
        if !seen_nonzero && running == 0 {
            continue;
        }
        seen_nonzero = true;
        // Record only the first point and value-changing transitions, then extend to today for a clean step line
        if cumulative.last().is_none_or(|last| last.value != running) {
            cumulative.push(DailyPoint {
                date,
                value: running,
            });
        }
    }

    if cumulative.is_empty() {
        let total = authoritative_total.unwrap_or(0);
        let start = created_at.unwrap_or(today).min(today);
        if start < today {
            return vec![
                DailyPoint {
                    date: start,
                    value: 0,
                },
                DailyPoint {
                    date: today,
                    value: total,
                },
            ];
        }
        return vec![DailyPoint {
            date: today,
            value: total,
        }];
    }

    // Align with authoritative `stargazers_count` (accounting for unstars or pre-window baseline)
    let final_total = authoritative_total.unwrap_or(running);
    if cumulative.last().is_some_and(|p| p.date < today) {
        cumulative.push(DailyPoint {
            date: today,
            value: final_total,
        });
    } else if let Some(last) = cumulative.last_mut() {
        last.value = final_total;
    }

    cumulative
}

/// Fetches a repository's star history and published GitHub Releases (defaulting to `ReleaseDateStrategy::Earliest`).
///
/// # Errors
///
/// Returns [`Error`] if the repository ID is invalid, a network error occurs, or the GitHub API returns an error status.
pub fn fetch_repo_history(
    client: &HttpClient,
    repo: &str,
    token: Option<&str>,
) -> Result<RepoHistory> {
    fetch_repo_history_with_options(
        client,
        repo,
        token,
        ReleaseSource::Releases,
        ReleaseDateStrategy::Earliest,
    )
}

/// Fetches a repository's star history and releases using the specified release source (published Releases or opt-in Git Tags).
///
/// # Errors
///
/// Returns [`Error`] if the repository ID is invalid, a network error occurs, or the GitHub API returns an error status.
pub fn fetch_repo_history_with_source(
    client: &HttpClient,
    repo: &str,
    token: Option<&str>,
    release_source: ReleaseSource,
) -> Result<RepoHistory> {
    fetch_repo_history_with_options(
        client,
        repo,
        token,
        release_source,
        ReleaseDateStrategy::Earliest,
    )
}

/// Fetches a repository's star history and releases using the specified release source and date strategy.
///
/// # Errors
///
/// Returns [`Error`] if the repository ID is invalid, a network or cross-origin pagination error occurs, or the GitHub API returns an error status (including `403` rate limits).
pub fn fetch_repo_history_with_options(
    client: &HttpClient,
    repo: &str,
    token: Option<&str>,
    release_source: ReleaseSource,
    release_date: ReleaseDateStrategy,
) -> Result<RepoHistory> {
    let repo_id = parse_repo_id(repo)?;
    let (owner, name) = split_repo_id(repo_id.as_view());
    let today = NaiveDate::today_utc();

    let meta = fetch_repo_meta(client, owner, name, token)?;
    let created_at = NaiveDate::parse_iso_prefix(&meta.created_at).ok();

    let stars = match fetch_star_history_weekly(client, owner, name, token)? {
        Some(buckets) if !buckets.is_empty() => {
            expand_weekly_history(&buckets, today, Some(meta.stargazers_count), created_at)
        }
        _ => {
            fetch_stargazers_fallback_with_logins(
                client,
                owner,
                name,
                token,
                today,
                meta.stargazers_count,
                created_at,
            )?
            .points
        }
    };

    let releases = match release_source {
        ReleaseSource::Releases => fetch_releases(client, owner, name, token, release_date)?,
        ReleaseSource::Tags => fetch_releases_from_tags(client, owner, name, token)?,
    };

    let updated_at = stars.last().map_or(today, |p| today.max(p.date));

    Ok(RepoHistory {
        repo: repo_id.into_inner(),
        updated_at,
        stars,
        releases,
        secondary: None,
    })
}

/// Resolves a GitHub Release date using the default `ReleaseDateStrategy::Earliest`:
/// parses both `published_at` and `created_at` and takes the earlier date so backfilled historical releases stay aligned.
#[must_use]
pub fn resolve_release_date(published_at: Option<&str>, created_at: &str) -> Option<NaiveDate> {
    resolve_release_date_with_strategy(published_at, created_at, ReleaseDateStrategy::Earliest)
}

/// Resolves a GitHub Release date using the specified strategy:
/// - `ReleaseDateStrategy::Earliest`: `min(published_at, created_at)` (accurately places backfilled historical releases);
/// - `ReleaseDateStrategy::Published`: prefers `published_at` with fallback to `created_at` (suited for `release-drafter` workflows).
#[must_use]
pub fn resolve_release_date_with_strategy(
    published_at: Option<&str>,
    created_at: &str,
    strategy: ReleaseDateStrategy,
) -> Option<NaiveDate> {
    let published = published_at.and_then(|s| NaiveDate::parse_iso_prefix(s).ok());
    let created = NaiveDate::parse_iso_prefix(created_at).ok();
    match strategy {
        ReleaseDateStrategy::Earliest => match (published, created) {
            (Some(p), Some(c)) => Some(p.min(c)),
            (Some(p), None) => Some(p),
            (None, Some(c)) => Some(c),
            (None, None) => None,
        },
        ReleaseDateStrategy::Published => published.or(created),
    }
}

/// Parses all `SemVer` tags from raw `(tag_name, commit_sha)` pairs and applies stratified priority (latest, earliest, major/minor) before truncating to `limit`.
///
/// Prevents GitHub `/tags` alphabetical ordering from truncating multi-digit latest tags (such as `v0.10.0`) or initial releases (such as `v0.1.0`).
#[must_use]
pub fn filter_semver_tags(tags: &[(String, String)], limit: usize) -> Vec<(String, String, bool)> {
    if limit == 0 {
        return Vec::new();
    }

    let mut seen_names: BTreeSet<&str> = BTreeSet::new();
    let mut parsed: Vec<(&str, &str, SemVer)> = Vec::new();
    for (name, sha) in tags {
        if let Some(ver) = SemVer::parse_loose(name)
            && seen_names.insert(name.as_str())
        {
            parsed.push((name.as_str(), sha.as_str(), ver));
        }
    }
    if parsed.is_empty() {
        return Vec::new();
    }

    // Sort by ascending numeric SemVer to identify oldest, newest, and major/minor milestones
    parsed.sort_by(|a, b| {
        a.2.sort_key()
            .cmp(&b.2.sort_key())
            .then_with(|| a.0.cmp(b.0))
    });

    let total = parsed.len();
    let mut max_major: Option<u64> = None;
    let mut max_minor_for_major: BTreeMap<u64, u64> = BTreeMap::new();
    let mut prioritized: Vec<(u8, &str, &str, SemVer)> = Vec::with_capacity(total);

    for (idx, &(name, sha, ver)) in parsed.iter().enumerate() {
        let is_oldest = idx == 0;
        let is_newest = idx + 1 == total;
        let priority: u8 = if is_newest || is_oldest {
            0
        } else if ver.prerelease {
            4
        } else if max_major.is_none_or(|m| ver.major > m) {
            1
        } else if max_minor_for_major
            .get(&ver.major)
            .is_none_or(|&m| ver.minor > m)
        {
            2
        } else {
            3
        };

        if !ver.prerelease {
            max_major = Some(max_major.map_or(ver.major, |m| m.max(ver.major)));
            max_minor_for_major
                .entry(ver.major)
                .and_modify(|m| *m = (*m).max(ver.minor))
                .or_insert(ver.minor);
        }

        prioritized.push((priority, name, sha, ver));
    }

    // Sort by ascending priority (0 highest), preferring newer SemVer within each tier
    prioritized.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.3.sort_key().cmp(&a.3.sort_key()))
            .then_with(|| a.1.cmp(b.1))
    });
    prioritized.truncate(limit);

    // Emit final results deterministically in descending SemVer order
    prioritized.sort_by(|a, b| {
        b.3.sort_key()
            .cmp(&a.3.sort_key())
            .then_with(|| a.1.cmp(b.1))
    });

    prioritized
        .into_iter()
        .map(|(_, name, sha, ver)| (name.to_string(), sha.to_string(), ver.prerelease))
        .collect()
}

/// Fetches cumulative star history and offline geographic distribution across an organization's public repositories (incrementally reusing cached user locations).
///
/// - Verifies that any existing snapshot belongs to the same organization (case-insensitive);
/// - Collects both star timestamps and `user.login` in a single pass when falling back to paginated `/stargazers`, avoiding double API quota usage;
/// - Preserves existing `countries` when unauthenticated or when stargazer/profile fetching is incomplete.
///
/// # Errors
///
/// Returns [`Error`] if the organization name is invalid, snapshot ownership mismatches, a network/cross-origin error occurs, or the organization does not exist.
#[allow(clippy::too_many_lines)]
pub fn fetch_org_history(
    client: &HttpClient,
    org: &str,
    token: Option<&str>,
    exclude_repos: &[String],
    existing: Option<&OrgHistory>,
) -> Result<OrgHistory> {
    let org_name = parse_org_name(org)?;
    if let Some(prev) = existing
        && !prev.org.is_empty()
        && !prev.org.eq_ignore_ascii_case(org_name.as_inner())
    {
        return Err(Error::InvalidInput(format!(
            "snapshot belongs to organization '{}', cannot merge data from '{}'",
            prev.org,
            org_name.as_inner()
        )));
    }

    let auth_token = token.map(str::trim).filter(|s| !s.is_empty());
    let today = NaiveDate::today_utc();
    let repos = fetch_org_public_repos(client, org_name.as_inner(), auth_token, exclude_repos)?;

    let mut per_repo_series: Vec<Vec<DailyPoint>> = Vec::with_capacity(repos.len());
    let mut cached_locations: BTreeMap<String, Option<String>> = existing
        .map(|h| h.user_locations.clone())
        .unwrap_or_default();
    let mut all_stargazer_logins: BTreeSet<String> = BTreeSet::new();
    let mut geo_complete = auth_token.is_some();

    for repo in &repos {
        let Ok(repo_id) = parse_repo_id(&repo.full_name) else {
            continue;
        };
        let (owner, name) = split_repo_id(repo_id.as_view());
        let mut collected_logins_from_fallback = false;

        let series = match fetch_star_history_weekly(client, owner, name, auth_token)? {
            Some(buckets) if !buckets.is_empty() => {
                expand_weekly_history(&buckets, today, Some(repo.stargazers_count), None)
            }
            _ if repo.stargazers_count > 0 => {
                if let Ok(fb) = fetch_stargazers_fallback_with_logins(
                    client,
                    owner,
                    name,
                    auth_token,
                    today,
                    repo.stargazers_count,
                    None,
                ) {
                    if auth_token.is_some() && !fb.logins.is_empty() {
                        collected_logins_from_fallback = true;
                        all_stargazer_logins.extend(fb.logins);
                        if !fb.complete {
                            geo_complete = false;
                        }
                    }
                    fb.points
                } else {
                    geo_complete = false;
                    vec![DailyPoint {
                        date: today,
                        value: repo.stargazers_count,
                    }]
                }
            }
            _ => vec![DailyPoint {
                date: today,
                value: 0,
            }],
        };
        per_repo_series.push(series);

        // Fetch stargazer logins only when authenticated and not already collected in a single pass via fallback
        if auth_token.is_some() && repo.stargazers_count > 0 && !collected_logins_from_fallback {
            match fetch_repo_stargazer_logins(client, owner, name, auth_token) {
                Ok((logins, complete)) => {
                    all_stargazer_logins.extend(logins);
                    if !complete {
                        geo_complete = false;
                    }
                }
                Err(_) => {
                    geo_complete = false;
                }
            }
        }
    }

    // Incrementally fetch public `location` profiles for uncached stargazers:
    // cache only HTTP 200 / 404 outcomes, halt immediately on rate limits, and never poison cache with transient failures
    let mut lookups = 0_usize;
    let mut location_lookup_interrupted = false;
    for login in &all_stargazer_logins {
        if cached_locations.contains_key(login) {
            continue;
        }
        if lookups >= MAX_NEW_USER_LOCATION_LOOKUPS {
            location_lookup_interrupted = true;
            break;
        }
        lookups += 1;
        match fetch_user_location(client, login, auth_token) {
            UserLocationOutcome::Found(loc) => {
                cached_locations.insert(login.clone(), loc);
            }
            UserLocationOutcome::RateLimited => {
                location_lookup_interrupted = true;
                break;
            }
            UserLocationOutcome::TransientError => {
                location_lookup_interrupted = true;
            }
        }
    }

    let fresh_stars = aggregate_cumulative_series(&per_repo_series, today);
    let stars = merge_org_stars(existing.map(|h| h.stars.as_slice()), fresh_stars);
    let updated_at = stars.last().map_or(today, |p| today.max(p.date));

    let countries = if geo_complete {
        let active_locations: Vec<&str> = all_stargazer_logins
            .iter()
            .filter_map(|login| cached_locations.get(login).and_then(|v| v.as_deref()))
            .collect();
        let computed = aggregate_locations(active_locations);
        if computed.is_empty()
            && location_lookup_interrupted
            && let Some(prev) = existing
            && !prev.countries.is_empty()
        {
            prev.countries.clone()
        } else {
            computed
        }
    } else {
        // Preserve existing country statistics when unauthenticated or stargazer fetching was incomplete
        existing.map(|h| h.countries.clone()).unwrap_or_default()
    };

    Ok(OrgHistory {
        org: org_name.into_inner(),
        updated_at,
        repo_count: repos.len(),
        stars,
        countries,
        user_locations: cached_locations,
    })
}

/// Merges existing organization archived star history with freshly aggregated points (retaining points earlier than the fresh window).
fn merge_org_stars(existing: Option<&[DailyPoint]>, fresh: Vec<DailyPoint>) -> Vec<DailyPoint> {
    let Some(prev) = existing.filter(|s| !s.is_empty()) else {
        return fresh;
    };
    let Some(first_fresh) = fresh.first().map(|p| p.date) else {
        return prev.to_vec();
    };
    let mut merged: Vec<DailyPoint> = prev
        .iter()
        .copied()
        .filter(|p| p.date < first_fresh)
        .collect();
    merged.extend(fresh);
    merged
}

/// Aggregates multiple cumulative series into a single global cumulative series (normalizing sorting and duplicate dates upfront, summing each repo's latest value on or before each date).
#[must_use]
pub fn aggregate_cumulative_series(
    series_list: &[Vec<DailyPoint>],
    today: NaiveDate,
) -> Vec<DailyPoint> {
    let normalized_list: Vec<Vec<DailyPoint>> = series_list
        .iter()
        .map(|s| normalize_daily_series(s))
        .collect();

    let mut all_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    for series in &normalized_list {
        for pt in series {
            all_dates.insert(pt.date);
        }
    }
    if all_dates.is_empty() {
        return vec![DailyPoint {
            date: today,
            value: 0,
        }];
    }

    let mut out = Vec::with_capacity(all_dates.len());
    for date in all_dates {
        let mut total = 0_u64;
        for series in &normalized_list {
            let v = match series.binary_search_by_key(&date, |p| p.date) {
                Ok(idx) => series[idx].value,
                Err(0) => 0,
                Err(idx) => series[idx - 1].value,
            };
            total = total.saturating_add(v);
        }
        if out
            .last()
            .is_none_or(|last: &DailyPoint| last.value != total)
        {
            out.push(DailyPoint { date, value: total });
        }
    }
    if let Some(last_date) = normalized_list
        .iter()
        .filter_map(|s| s.last().map(|p| p.date))
        .max()
        && out.last().is_some_and(|p| p.date < last_date)
    {
        let last_val = out.last().map_or(0, |p| p.value);
        out.push(DailyPoint {
            date: last_date,
            value: last_val,
        });
    }
    out
}

fn github_headers<'a>(token: Option<&'a str>, accept: &'a str) -> Vec<(&'a str, String)> {
    let mut headers = vec![
        ("Accept", accept.to_string()),
        ("X-GitHub-Api-Version", "2022-11-28".to_string()),
    ];
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        headers.push(("Authorization", format!("Bearer {tok}")));
    }
    headers
}

fn call_github(
    client: &HttpClient,
    url: &str,
    token: Option<&str>,
    accept: &str,
) -> Result<crate::fetch::HttpResponse> {
    // Strict same-origin guard: refuse sending GitHub Authorization tokens to any origin different from `github_api_base`
    if !is_same_origin(client.github_api_base(), url) {
        return Err(Error::http(
            url,
            format!(
                "refusing cross-origin GitHub API request (expected origin matching '{}')",
                client.github_api_base()
            ),
        ));
    }
    let owned = github_headers(token, accept);
    let borrowed: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    client.get_raw(url, &borrowed, 4)
}

fn fetch_repo_meta(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
) -> Result<RepoMeta> {
    let url = format!("{}/repos/{owner}/{name}", client.github_api_base());
    let resp = call_github(client, &url, token, "application/vnd.github+json")?;
    if resp.status != 200 {
        return Err(Error::http(
            url,
            format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
        ));
    }
    serde_json::from_str(&resp.body).map_err(|e| Error::json("GitHub repo metadata", e))
}

/// Fetches `GET /repos/{owner}/{repo}/stargazers/history` (incrementing the iteration counter unconditionally to avoid infinite loops; supports `Link: rel="next"` and `?page=`).
///
/// Returns `Ok(None)` when the endpoint is unavailable (`404`/`422`/`204`) or still returns `202 Accepted` after retries, allowing callers to fall back to paginated `/stargazers`.
fn fetch_star_history_weekly(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
) -> Result<Option<WeeklyBuckets>> {
    let mut all_buckets = Vec::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/stargazers/history?per_page=30&page=1",
        client.github_api_base()
    ));
    let mut page = 1_u32;
    let mut iterations = 0_usize;

    while let Some(url) = next_url.take() {
        if iterations >= 100 {
            break;
        }
        iterations += 1;
        let resp = call_github(client, &url, token, "application/vnd.github+json")?;
        if matches!(resp.status, 202 | 204 | 404 | 422) {
            return Ok(None);
        }
        if resp.status != 200 {
            return Err(Error::http(
                url,
                format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
            ));
        }
        let items: Vec<WeeklyStarBucket> = serde_json::from_str(&resp.body)
            .map_err(|e| Error::json("GitHub stargazers/history", e))?;
        let count = items.len();
        for b in items {
            all_buckets.push((b.week, b.days));
        }
        if count == 0 {
            break;
        }
        page += 1;
        if let Some(link_next) = resp.link.as_deref().and_then(parse_next_link) {
            next_url = Some(link_next);
        } else if count >= 30 {
            next_url = Some(format!(
                "{}/repos/{owner}/{name}/stargazers/history?per_page=30&page={page}",
                client.github_api_base()
            ));
        }
    }
    Ok(Some(all_buckets))
}

/// Paginated `/stargazers` (`application/vnd.github.star+json`) fallback when `/stargazers/history` is unavailable.
///
/// Returns `Err(Error::Http)` on HTTP `403` (including rate-limit exhaustion) or any non-`200` status so partial fetches never overwrite snapshots;
/// also extracts `user.login` in a single pass for org geographic stats and clamps sample dates to `<= today`.
fn fetch_stargazers_fallback_with_logins(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
    today: NaiveDate,
    authoritative_total: u64,
    created_at: Option<NaiveDate>,
) -> Result<FallbackStargazersResult> {
    if authoritative_total == 0 {
        return Ok(FallbackStargazersResult {
            points: expand_weekly_history(&[], today, Some(0), created_at),
            logins: Vec::new(),
            complete: true,
        });
    }

    let mut daily_gains: BTreeMap<NaiveDate, u64> = BTreeMap::new();
    let mut logins: Vec<String> = Vec::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/stargazers?per_page=100",
        client.github_api_base()
    ));
    let mut pages = 0_usize;
    let mut truncated = false;

    while let Some(url) = next_url.take() {
        if pages >= 400 {
            truncated = true;
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github.star+json")?;
        if resp.status != 200 {
            return Err(Error::http(
                url,
                format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
            ));
        }
        let items: Vec<StargazerTimestamp> = serde_json::from_str(&resp.body)
            .map_err(|e| Error::json("GitHub stargazers fallback", e))?;
        if items.is_empty() {
            break;
        }
        for item in items {
            if let Ok(d) = NaiveDate::parse_iso_prefix(&item.starred_at) {
                let clamped = d.min(today);
                *daily_gains.entry(clamped).or_insert(0) += 1;
            }
            if let Some(user) = item.user {
                logins.push(user.login);
            }
        }
        next_url = resp.link.as_deref().and_then(parse_next_link);
    }

    if daily_gains.is_empty() {
        return Ok(FallbackStargazersResult {
            points: expand_weekly_history(&[], today, Some(authoritative_total), created_at),
            logins,
            complete: !truncated,
        });
    }

    let mut out = Vec::new();
    let mut running = 0_u64;
    for (date, gain) in daily_gains {
        running = running.saturating_add(gain);
        out.push(DailyPoint {
            date,
            value: running,
        });
    }
    if out.last().is_some_and(|p| p.date < today) {
        out.push(DailyPoint {
            date: today,
            value: authoritative_total,
        });
    } else if let Some(last) = out.last_mut() {
        last.value = authoritative_total;
    }
    Ok(FallbackStargazersResult {
        points: out,
        logins,
        complete: !truncated,
    })
}

fn fetch_releases(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
    release_date: ReleaseDateStrategy,
) -> Result<Vec<ReleaseEvent>> {
    let mut releases = Vec::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/releases?per_page=100",
        client.github_api_base()
    ));
    let mut pages = 0_usize;

    while let Some(url) = next_url.take() {
        if pages >= MAX_RELEASE_PAGES {
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github+json")?;
        if resp.status == 404 {
            break;
        }
        if resp.status != 200 {
            return Err(Error::http(
                url,
                format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
            ));
        }
        let items: Vec<GithubRelease> =
            serde_json::from_str(&resp.body).map_err(|e| Error::json("GitHub releases", e))?;
        if items.is_empty() {
            break;
        }
        for r in items {
            if r.draft {
                continue;
            }
            if let Some(date) = resolve_release_date_with_strategy(
                r.published_at.as_deref(),
                &r.created_at,
                release_date,
            ) {
                releases.push(ReleaseEvent {
                    tag: r.tag_name,
                    date,
                    prerelease: r.prerelease,
                });
            }
        }
        next_url = resp.link.as_deref().and_then(parse_next_link);
    }

    sort_releases(&mut releases);
    Ok(releases)
}

fn fetch_releases_from_tags(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
) -> Result<Vec<ReleaseEvent>> {
    let mut raw_tags: Vec<(String, String)> = Vec::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/tags?per_page=100",
        client.github_api_base()
    ));
    let mut pages = 0_usize;

    while let Some(url) = next_url.take() {
        if pages >= MAX_TAG_PAGES {
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github+json")?;
        if resp.status == 404 {
            break;
        }
        if resp.status != 200 {
            return Err(Error::http(
                url,
                format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
            ));
        }
        let items: Vec<GithubTag> =
            serde_json::from_str(&resp.body).map_err(|e| Error::json("GitHub tags", e))?;
        if items.is_empty() {
            break;
        }
        for item in items {
            raw_tags.push((item.name, item.commit.sha));
        }
        next_url = resp.link.as_deref().and_then(parse_next_link);
    }

    let selected = filter_semver_tags(&raw_tags, MAX_TAG_DATE_LOOKUPS);
    let mut releases = Vec::with_capacity(selected.len());
    for (tag, sha, prerelease) in selected {
        if let Some(date) = fetch_commit_date(client, owner, name, &sha, token)? {
            releases.push(ReleaseEvent {
                tag,
                date,
                prerelease,
            });
        }
    }

    sort_releases(&mut releases);
    Ok(releases)
}

fn fetch_commit_date(
    client: &HttpClient,
    owner: &str,
    name: &str,
    sha: &str,
    token: Option<&str>,
) -> Result<Option<NaiveDate>> {
    let url = format!(
        "{}/repos/{owner}/{name}/commits/{sha}",
        client.github_api_base()
    );
    let resp = call_github(client, &url, token, "application/vnd.github+json")?;
    if resp.status == 404 || resp.status == 422 {
        return Ok(None);
    }
    if resp.status != 200 {
        return Err(Error::http(
            url,
            format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
        ));
    }
    let detail: GithubCommitDetail =
        serde_json::from_str(&resp.body).map_err(|e| Error::json("GitHub commit detail", e))?;
    let raw = detail
        .commit
        .committer
        .as_ref()
        .map(|p| p.date.as_str())
        .or_else(|| detail.commit.author.as_ref().map(|p| p.date.as_str()));
    Ok(raw.and_then(|s| NaiveDate::parse_iso_prefix(s).ok()))
}

fn fetch_org_public_repos(
    client: &HttpClient,
    org: &str,
    token: Option<&str>,
    exclude_repos: &[String],
) -> Result<Vec<OrgRepoItem>> {
    let mut repos = Vec::new();
    let mut next_url = Some(format!(
        "{}/orgs/{org}/repos?type=public&per_page=100",
        client.github_api_base()
    ));
    let mut pages = 0_usize;

    while let Some(url) = next_url.take() {
        if pages >= MAX_ORG_REPO_PAGES {
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github+json")?;
        if resp.status != 200 {
            return Err(Error::http(
                url,
                format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
            ));
        }
        let items: Vec<OrgRepoItem> =
            serde_json::from_str(&resp.body).map_err(|e| Error::json("GitHub org repos", e))?;
        if items.is_empty() {
            break;
        }
        for repo in items {
            if repo.fork || repo.archived {
                continue;
            }
            if exclude_repos.iter().any(|ex| {
                ex.eq_ignore_ascii_case(&repo.name) || ex.eq_ignore_ascii_case(&repo.full_name)
            }) {
                continue;
            }
            repos.push(repo);
        }
        next_url = resp.link.as_deref().and_then(parse_next_link);
    }
    Ok(repos)
}

fn fetch_repo_stargazer_logins(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
) -> Result<(Vec<String>, bool)> {
    let mut logins = Vec::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/stargazers?per_page=100",
        client.github_api_base()
    ));
    let mut pages = 0_usize;
    let mut complete = true;

    while let Some(url) = next_url.take() {
        if pages >= 100 {
            complete = false;
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github+json")?;
        if resp.status != 200 {
            return Err(Error::http(
                url,
                format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
            ));
        }
        let items: Vec<StargazerLoginItem> = serde_json::from_str(&resp.body)
            .map_err(|e| Error::json("GitHub org stargazer logins", e))?;
        if items.is_empty() {
            break;
        }
        for item in items {
            match item {
                StargazerLoginItem::Direct { login } => logins.push(login),
                StargazerLoginItem::Wrapped { user: Some(u) } => logins.push(u.login),
                StargazerLoginItem::Wrapped { user: None } => {}
            }
        }
        next_url = resp.link.as_deref().and_then(parse_next_link);
    }
    Ok((logins, complete))
}

fn fetch_user_location(
    client: &HttpClient,
    login: &str,
    token: Option<&str>,
) -> UserLocationOutcome {
    let url = format!("{}/users/{login}", client.github_api_base());
    let Ok(resp) = call_github(client, &url, token, "application/vnd.github+json") else {
        return UserLocationOutcome::TransientError;
    };
    if matches!(resp.status, 403 | 429) {
        return UserLocationOutcome::RateLimited;
    }
    if resp.status == 404 {
        // Deleted or non-existent users have no public location
        return UserLocationOutcome::Found(None);
    }
    if resp.status != 200 {
        return UserLocationOutcome::TransientError;
    }
    match serde_json::from_str::<GithubUserProfile>(&resp.body) {
        Ok(profile) => {
            UserLocationOutcome::Found(profile.location.filter(|s| !s.trim().is_empty()))
        }
        Err(_) => UserLocationOutcome::TransientError,
    }
}

fn snippet(body: &str) -> String {
    let clean: String = body.chars().take(160).collect();
    clean.replace(['\n', '\r'], " ")
}
