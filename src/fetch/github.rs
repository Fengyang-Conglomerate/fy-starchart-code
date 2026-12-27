//! GitHub data fetch adapter: single-repo `/stargazers/history` (with 202 retries and paginated `/stargazers` fallback),
//! `/releases` and `/tags` endpoints, and org-wide cumulative star and public stargazer location aggregation.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::config::ReleaseSource;
use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::{HttpClient, parse_next_link};
use crate::geo::aggregate_locations;
use crate::layout::release::{SemVer, sort_releases};
use crate::model::{DailyPoint, OrgHistory, ReleaseEvent, RepoHistory};
use crate::refined::{parse_repo_id, parse_trimmed_name, split_repo_id};

const MAX_TAG_DATE_LOOKUPS: usize = 60;
const MAX_NEW_USER_LOCATION_LOOKUPS: usize = 200;

#[derive(Debug, Deserialize)]
struct RepoMeta {
    stargazers_count: u64,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct WeeklyStarBucket {
    week: i64,
    #[allow(dead_code)]
    total: u64,
    days: [u64; 7],
}

#[derive(Debug, Deserialize)]
struct StargazerTimestamp {
    starred_at: String,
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

/// Expands weekly star buckets from `/stargazers/history` into a date-ascending cumulative [`DailyPoint`] series.
///
/// Per the API contract, `week` is the Unix timestamp (seconds) for Sunday 00:00 UTC, and `days` holds daily new stars from Sunday through Saturday.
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
        // Record points only on the first non-zero day or when the value changes, then close at `today` for a crisp step line.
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

    // Align with the repository's authoritative `stargazers_count` (accounting for unstars or pre-window history).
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

/// Fetches star history and published GitHub Releases for a single repository.
///
/// # Errors
///
/// Returns [`Error`] if the repository name is invalid, a network request fails, or the GitHub API returns an error status.
pub fn fetch_repo_history(
    client: &HttpClient,
    repo: &str,
    token: Option<&str>,
) -> Result<RepoHistory> {
    fetch_repo_history_with_source(client, repo, token, ReleaseSource::Releases)
}

/// Fetches star history and release events for a single repository from the specified release source (Releases or Git Tags).
///
/// # Errors
///
/// Returns [`Error`] if the repository name is invalid, a network request fails, or the GitHub API returns an error status.
pub fn fetch_repo_history_with_source(
    client: &HttpClient,
    repo: &str,
    token: Option<&str>,
    release_source: ReleaseSource,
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
        _ => fetch_stargazers_fallback(
            client,
            owner,
            name,
            token,
            today,
            meta.stargazers_count,
            created_at,
        )?,
    };

    let releases = match release_source {
        ReleaseSource::Releases => fetch_releases(client, owner, name, token)?,
        ReleaseSource::Tags => fetch_releases_from_tags(client, owner, name, token)?,
    };

    Ok(RepoHistory {
        repo: repo_id.into_inner(),
        updated_at: today,
        stars,
        releases,
        secondary: None,
    })
}

/// Resolves the effective date of a GitHub Release by parsing both `published_at` and `created_at` and taking the earlier date.
///
/// Normal releases share the same date; when a Release is backfilled for a historical Git tag, GitHub sets `created_at`
/// to the original tag/commit timestamp, so taking the earlier value accurately restores its timeline position.
#[must_use]
pub fn resolve_release_date(published_at: Option<&str>, created_at: &str) -> Option<NaiveDate> {
    let published = published_at.and_then(|s| NaiveDate::parse_iso_prefix(s).ok());
    let created = NaiveDate::parse_iso_prefix(created_at).ok();
    match (published, created) {
        (Some(p), Some(c)) => Some(p.min(c)),
        (Some(p), None) => Some(p),
        (None, Some(c)) => Some(c),
        (None, None) => None,
    }
}

/// Filters `(tag_name, commit_sha)` pairs to `SemVer`-compatible tags, truncated to `limit`.
#[must_use]
pub fn filter_semver_tags(tags: &[(String, String)], limit: usize) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    for (name, sha) in tags {
        if out.len() >= limit {
            break;
        }
        if let Some(ver) = SemVer::parse_loose(name) {
            out.push((name.clone(), sha.clone(), ver.prerelease));
        }
    }
    out
}

/// Fetches cumulative star history and offline geographic distribution across public repositories of a GitHub organization, incrementally reusing cached user locations.
///
/// # Errors
///
/// Returns [`Error`] if a network request fails, the organization does not exist, or permissions are insufficient.
pub fn fetch_org_history(
    client: &HttpClient,
    org: &str,
    token: Option<&str>,
    exclude_repos: &[String],
    existing: Option<&OrgHistory>,
) -> Result<OrgHistory> {
    let org_name = parse_trimmed_name("organization name", org)?;
    let auth_token = token.map(str::trim).filter(|s| !s.is_empty());
    let today = NaiveDate::today_utc();
    let repos = fetch_org_public_repos(client, org_name.as_inner(), auth_token, exclude_repos)?;

    let mut per_repo_series: Vec<Vec<DailyPoint>> = Vec::with_capacity(repos.len());
    let mut cached_locations: BTreeMap<String, Option<String>> = existing
        .map(|h| h.user_locations.clone())
        .unwrap_or_default();
    let mut all_stargazer_logins: BTreeSet<String> = BTreeSet::new();

    for repo in &repos {
        let Ok(repo_id) = parse_repo_id(&repo.full_name) else {
            continue;
        };
        let (owner, name) = split_repo_id(repo_id.as_view());
        let series = match fetch_star_history_weekly(client, owner, name, auth_token)? {
            Some(buckets) if !buckets.is_empty() => {
                expand_weekly_history(&buckets, today, Some(repo.stargazers_count), None)
            }
            _ if repo.stargazers_count > 0 => fetch_stargazers_fallback(
                client,
                owner,
                name,
                auth_token,
                today,
                repo.stargazers_count,
                None,
            )
            .unwrap_or_else(|_| {
                vec![DailyPoint {
                    date: today,
                    value: repo.stargazers_count,
                }]
            }),
            _ => vec![DailyPoint {
                date: today,
                value: 0,
            }],
        };
        per_repo_series.push(series);

        // Only fetch stargazer lists for org geographic distribution when a non-empty auth token is provided (skip gracefully on error).
        if auth_token.is_some()
            && repo.stargazers_count > 0
            && let Ok(logins) = fetch_repo_stargazer_logins(client, owner, name, auth_token)
        {
            all_stargazer_logins.extend(logins);
        }
    }

    // Incrementally fetch public profiles for uncached stargazers:
    // only cache HTTP 200 results; abort remaining lookups immediately on rate limit without caching failures.
    let mut lookups = 0_usize;
    for login in &all_stargazer_logins {
        if cached_locations.contains_key(login) {
            continue;
        }
        if lookups >= MAX_NEW_USER_LOCATION_LOOKUPS {
            break;
        }
        lookups += 1;
        match fetch_user_location(client, login, auth_token) {
            UserLocationOutcome::Found(loc) => {
                cached_locations.insert(login.clone(), loc);
            }
            UserLocationOutcome::RateLimited => break,
            UserLocationOutcome::TransientError => {}
        }
    }

    let fresh_stars = aggregate_cumulative_series(&per_repo_series, today);
    let stars = merge_org_stars(existing.map(|h| h.stars.as_slice()), fresh_stars);
    let active_locations: Vec<&str> = all_stargazer_logins
        .iter()
        .filter_map(|login| cached_locations.get(login).and_then(|v| v.as_deref()))
        .collect();
    let countries = aggregate_locations(active_locations);

    Ok(OrgHistory {
        org: org_name.into_inner(),
        updated_at: today,
        repo_count: repos.len(),
        stars,
        countries,
        user_locations: cached_locations,
    })
}

/// Merges an organization's existing archived star history with a freshly aggregated series, preserving points earlier than the fresh window.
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

/// Aggregates multiple cumulative time series into a single monotonic series by summing each repository's latest value on or before every date.
#[must_use]
pub fn aggregate_cumulative_series(
    series_list: &[Vec<DailyPoint>],
    today: NaiveDate,
) -> Vec<DailyPoint> {
    let mut all_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    for series in series_list {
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
        for series in series_list {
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
    if let Some(last_date) = series_list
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

/// Fetches `GET /repos/{owner}/{repo}/stargazers/history` (paginating via `Link: rel="next"` with page-number fallback).
///
/// Returns `Ok(None)` when the endpoint is unavailable (`404`/`422`/`204`) or still returns `202 Accepted` after retries,
/// allowing the caller to fall back cleanly to paginated `/stargazers`.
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

    while let Some(url) = next_url.take() {
        if page > 100 {
            break;
        }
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
        if let Some(link_next) = resp.link.as_deref().and_then(parse_next_link) {
            next_url = Some(link_next);
        } else if count >= 30 {
            page += 1;
            next_url = Some(format!(
                "{}/repos/{owner}/{name}/stargazers/history?per_page=30&page={page}",
                client.github_api_base()
            ));
        }
    }
    Ok(Some(all_buckets))
}

/// Paginated `/stargazers` (`application/vnd.github.star+json`) fallback used when `/stargazers/history` is unavailable.
fn fetch_stargazers_fallback(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
    today: NaiveDate,
    authoritative_total: u64,
    created_at: Option<NaiveDate>,
) -> Result<Vec<DailyPoint>> {
    let mut daily_gains: BTreeMap<NaiveDate, u64> = BTreeMap::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/stargazers?per_page=100",
        client.github_api_base()
    ));
    let mut pages = 0_usize;

    while let Some(url) = next_url.take() {
        if pages >= 400 {
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github.star+json")?;
        if resp.status == 403 || resp.status == 404 {
            break;
        }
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
                *daily_gains.entry(d).or_insert(0) += 1;
            }
        }
        next_url = resp.link.as_deref().and_then(parse_next_link);
    }

    if daily_gains.is_empty() {
        return Ok(expand_weekly_history(
            &[],
            today,
            Some(authoritative_total),
            created_at,
        ));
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
    Ok(out)
}

fn fetch_releases(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
) -> Result<Vec<ReleaseEvent>> {
    let mut releases = Vec::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/releases?per_page=100",
        client.github_api_base()
    ));

    while let Some(url) = next_url.take() {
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
            if let Some(date) = resolve_release_date(r.published_at.as_deref(), &r.created_at) {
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
        if pages >= 3 {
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

    while let Some(url) = next_url.take() {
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
) -> Result<Vec<String>> {
    let mut logins = Vec::new();
    let mut next_url = Some(format!(
        "{}/repos/{owner}/{name}/stargazers?per_page=100",
        client.github_api_base()
    ));
    let mut pages = 0_usize;

    while let Some(url) = next_url.take() {
        if pages >= 100 {
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github+json")?;
        if resp.status != 200 {
            break;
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
    Ok(logins)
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
        // Deleted or nonexistent users have no public location.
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
