//! GitHub data adapter: single-repo `/stargazers/history` (with `202` retry and paginated `/stargazers` fallback),
//! `/releases` listing, and organization multi-repo cumulative stars with incremental stargazer location aggregation.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::config::ReleaseSource;
use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::{HttpClient, parse_next_link};
use crate::geo::aggregate_locations;
use crate::layout::release::SemVer;
use crate::model::{DailyPoint, OrgHistory, ReleaseEvent, RepoHistory};

const GITHUB_API_BASE: &str = "https://api.github.com";
const MAX_TAG_DATE_LOOKUPS: usize = 60;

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
    user: Option<StargazerUserStub>,
}

#[derive(Debug, Deserialize)]
struct StargazerUserStub {
    login: String,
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

/// Expands weekly gain buckets from `/stargazers/history` into an ascending cumulative [`DailyPoint`] series.
///
/// Per the GitHub API contract, `week` is the Sunday 00:00 UTC Unix timestamp in seconds and `days` holds daily star gains from Sunday through Saturday.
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
        // Record only the initial point and value changes, then close with `today` for a crisp step line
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

    // Align the final value with the authoritative `stargazers_count` (accounts for unstars or pre-window history)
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
/// Returns [`Error`] if the repository identifier is malformed, a network request fails, or GitHub returns an error status.
pub fn fetch_repo_history(
    client: &HttpClient,
    repo: &str,
    token: Option<&str>,
) -> Result<RepoHistory> {
    fetch_repo_history_with_source(client, repo, token, ReleaseSource::Releases)
}

/// Fetches star history and release events from the configured source (GitHub Releases or opt-in Git Tags).
///
/// # Errors
///
/// Returns [`Error`] if the repository identifier is malformed, a network request fails, or GitHub returns an error status.
pub fn fetch_repo_history_with_source(
    client: &HttpClient,
    repo: &str,
    token: Option<&str>,
    release_source: ReleaseSource,
) -> Result<RepoHistory> {
    let (owner, name) = split_owner_repo(repo)?;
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
        repo: format!("{owner}/{name}"),
        updated_at: today,
        stars,
        releases,
        secondary: None,
    })
}

/// Resolves the effective release date by taking the earlier of `published_at` and `created_at`.
///
/// For live releases both timestamps fall on the same day; for retroactively created GitHub Releases
/// attached to historical tags, GitHub sets `created_at` to the original tag/commit timestamp, so
/// taking the minimum restores accurate timeline placement.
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

/// Filters raw `(tag_name, commit_sha)` pairs to loose `SemVer` tags up to `limit`.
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

/// Fetches cumulative star history and offline geographic distribution across public repositories of a GitHub organization, incrementally reusing cached user `location` entries.
///
/// # Errors
///
/// Returns [`Error`] on invalid input, network failure, missing organization, or insufficient permissions.
pub fn fetch_org_history(
    client: &HttpClient,
    org: &str,
    token: Option<&str>,
    exclude_repos: &[String],
    existing: Option<&OrgHistory>,
) -> Result<OrgHistory> {
    let org_trimmed = org.trim();
    if org_trimmed.is_empty() {
        return Err(Error::InvalidInput(
            "organization name cannot be empty".into(),
        ));
    }
    let today = NaiveDate::today_utc();
    let repos = fetch_org_public_repos(client, org_trimmed, token, exclude_repos)?;

    let mut per_repo_series: Vec<Vec<DailyPoint>> = Vec::with_capacity(repos.len());
    let mut cached_locations: BTreeMap<String, Option<String>> = existing
        .map(|h| h.user_locations.clone())
        .unwrap_or_default();
    let mut all_stargazer_logins: BTreeSet<String> = BTreeSet::new();

    for repo in &repos {
        let Some((owner, name)) = repo.full_name.split_once('/') else {
            continue;
        };
        let series = match fetch_star_history_weekly(client, owner, name, token)? {
            Some(buckets) if !buckets.is_empty() => {
                expand_weekly_history(&buckets, today, Some(repo.stargazers_count), None)
            }
            _ => vec![DailyPoint {
                date: today,
                value: repo.stargazers_count,
            }],
        };
        per_repo_series.push(series);

        // Fetch repo stargazer logins for org geo distribution only when a token is provided (skip gracefully if denied)
        if token.is_some()
            && repo.stargazers_count > 0
            && let Ok(logins) = fetch_repo_stargazer_logins(client, owner, name, token)
        {
            all_stargazer_logins.extend(logins);
        }
    }

    // Incrementally fetch public profiles for stargazers whose `location` is not yet cached
    for login in &all_stargazer_logins {
        if !cached_locations.contains_key(login) {
            let loc = fetch_user_location(client, login, token).unwrap_or(None);
            cached_locations.insert(login.clone(), loc);
        }
    }

    let stars = aggregate_cumulative_series(&per_repo_series, today);
    let active_locations: Vec<&str> = all_stargazer_logins
        .iter()
        .filter_map(|login| cached_locations.get(login).and_then(|v| v.as_deref()))
        .collect();
    let countries = aggregate_locations(active_locations);

    Ok(OrgHistory {
        org: org_trimmed.to_string(),
        updated_at: today,
        repo_count: repos.len(),
        stars,
        countries,
        user_locations: cached_locations,
    })
}

/// Aggregates multiple cumulative daily series into a single global cumulative series by summing each repo's latest value on or before each date.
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

fn split_owner_repo(repo: &str) -> Result<(&str, &str)> {
    let trimmed = repo.trim().trim_matches('/');
    let Some((owner, name)) = trimmed.split_once('/') else {
        return Err(Error::InvalidInput(format!(
            "repository must be in 'owner/repo' format, got '{repo}'"
        )));
    };
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return Err(Error::InvalidInput(format!(
            "repository must be in 'owner/repo' format, got '{repo}'"
        )));
    }
    Ok((owner, name))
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
    let url = format!("{GITHUB_API_BASE}/repos/{owner}/{name}");
    let resp = call_github(client, &url, token, "application/vnd.github+json")?;
    if resp.status != 200 {
        return Err(Error::http(
            url,
            format!("HTTP {} ({})", resp.status, snippet(&resp.body)),
        ));
    }
    serde_json::from_str(&resp.body).map_err(|e| Error::json("GitHub repo metadata", e))
}

/// Fetches `GET /repos/{owner}/{repo}/stargazers/history` (up to 30 weeks per page, walking backward by page).
fn fetch_star_history_weekly(
    client: &HttpClient,
    owner: &str,
    name: &str,
    token: Option<&str>,
) -> Result<Option<WeeklyBuckets>> {
    let mut all_buckets = Vec::new();
    for page in 1..=100_u32 {
        let url = format!(
            "{GITHUB_API_BASE}/repos/{owner}/{name}/stargazers/history?per_page=30&page={page}"
        );
        let resp = call_github(client, &url, token, "application/vnd.github+json")?;
        if resp.status == 404 || resp.status == 422 || resp.status == 204 {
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
        if count < 30 {
            break;
        }
    }
    Ok(Some(all_buckets))
}

/// Fallback paginated `/stargazers` (`application/vnd.github.star+json`) fetcher used when `/stargazers/history` is unavailable.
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
        "{GITHUB_API_BASE}/repos/{owner}/{name}/stargazers?per_page=100"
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
        "{GITHUB_API_BASE}/repos/{owner}/{name}/releases?per_page=100"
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

    releases.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.tag.cmp(&b.tag)));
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
        "{GITHUB_API_BASE}/repos/{owner}/{name}/tags?per_page=100"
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

    releases.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.tag.cmp(&b.tag)));
    Ok(releases)
}

fn fetch_commit_date(
    client: &HttpClient,
    owner: &str,
    name: &str,
    sha: &str,
    token: Option<&str>,
) -> Result<Option<NaiveDate>> {
    let url = format!("{GITHUB_API_BASE}/repos/{owner}/{name}/commits/{sha}");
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
        "{GITHUB_API_BASE}/orgs/{org}/repos?type=public&per_page=100"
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
        "{GITHUB_API_BASE}/repos/{owner}/{name}/stargazers?per_page=100"
    ));
    let mut pages = 0_usize;

    while let Some(url) = next_url.take() {
        if pages >= 100 {
            break;
        }
        pages += 1;
        let resp = call_github(client, &url, token, "application/vnd.github.star+json")?;
        if resp.status != 200 {
            break;
        }
        let items: Vec<StargazerTimestamp> = serde_json::from_str(&resp.body)
            .map_err(|e| Error::json("GitHub org stargazer logins", e))?;
        if items.is_empty() {
            break;
        }
        for item in items {
            if let Some(u) = item.user {
                logins.push(u.login);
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
) -> Result<Option<String>> {
    let url = format!("{GITHUB_API_BASE}/users/{login}");
    let resp = call_github(client, &url, token, "application/vnd.github+json")?;
    if resp.status != 200 {
        return Ok(None);
    }
    let profile: GithubUserProfile =
        serde_json::from_str(&resp.body).map_err(|e| Error::json("GitHub user profile", e))?;
    Ok(profile.location.filter(|s| !s.trim().is_empty()))
}

fn snippet(body: &str) -> String {
    let clean: String = body.chars().take(160).collect();
    clean.replace(['\n', '\r'], " ")
}
