//! `crates.io` downloads adapter supporting single- and multi-crate workspace aggregation, canonical deduplication, polite `<= 1 req/s` throttling, and 90-day cumulative backfilling.

use std::collections::{BTreeMap, BTreeSet};
use std::thread;

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};
use crate::refined::parse_unscoped_package_name;

#[derive(Debug, Deserialize)]
struct CrateMetaEnvelope {
    #[serde(rename = "crate")]
    krate: CrateMeta,
}

#[derive(Debug, Deserialize)]
struct CrateMeta {
    downloads: u64,
}

#[derive(Debug, Deserialize)]
struct CrateDownloadsEnvelope {
    version_downloads: Vec<VersionDownload>,
    #[serde(default)]
    meta: CrateDownloadsMeta,
}

#[derive(Debug, Deserialize, Default)]
struct CrateDownloadsMeta {
    #[serde(default)]
    extra_downloads: Vec<ExtraDownload>,
}

#[derive(Debug, Deserialize)]
struct VersionDownload {
    date: String,
    downloads: u64,
}

#[derive(Debug, Deserialize)]
struct ExtraDownload {
    date: String,
    downloads: u64,
}

/// Normalizes a `crates.io` crate name for deduplication (case-insensitive, `-` and `_` equivalent).
#[must_use]
pub(crate) fn normalize_crate_key(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

/// Validates and deduplicates crate names using canonical `crates.io` equivalence, returning `(fetch_names, sorted_normalized_packages)`.
pub(crate) fn validate_and_dedup_crates(crates: &[String]) -> Result<(Vec<String>, Vec<String>)> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut fetch_names = Vec::new();
    for raw in crates {
        if raw.trim().is_empty() {
            continue;
        }
        let validated = parse_unscoped_package_name(raw)?;
        let canonical = normalize_crate_key(validated.as_inner());
        if seen.insert(canonical) {
            fetch_names.push(validated.into_inner());
        }
    }
    if fetch_names.is_empty() {
        return Err(Error::InvalidInput(
            "at least one crate name is required for crates.io secondary axis".into(),
        ));
    }
    let normalized_packages: Vec<String> = seen.into_iter().collect();
    Ok((fetch_names, normalized_packages))
}

/// Reconstructs a cumulative daily curve from all-time total downloads and recent 90-day daily deltas.
#[must_use]
pub fn reconstruct_cumulative_from_total(
    daily_deltas: &BTreeMap<NaiveDate, u64>,
    total_downloads: u64,
    today: NaiveDate,
) -> Vec<DailyPoint> {
    if daily_deltas.is_empty() {
        return vec![DailyPoint {
            date: today,
            value: total_downloads,
        }];
    }
    let window_sum: u64 = daily_deltas.values().copied().sum();
    let baseline = total_downloads.saturating_sub(window_sum);
    let mut running = baseline;
    let mut points = Vec::with_capacity(daily_deltas.len());
    for (&date, &delta) in daily_deltas {
        running = running.saturating_add(delta);
        points.push(DailyPoint {
            date,
            value: running,
        });
    }
    if let Some(last) = points.last_mut() {
        last.value = last.value.max(total_downloads);
    }
    points
}

/// Fetches the cumulative download series for one or more crates (supporting multi-crate Rust workspaces).
///
/// Validates package names with white-box predicates, deduplicates `-`/`_` case-equivalent names, and sleeps `1.1s` between requests to honor `crates.io`'s crawler policy (`<= 1 req/s`).
///
/// # Errors
///
/// Returns [`Error`] if the crate list is empty, contains invalid names, or a network/non-`200` HTTP error occurs.
pub fn fetch_crates_downloads(
    client: &HttpClient,
    crates: &[String],
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    let (valid_crates, normalized_packages) = validate_and_dedup_crates(crates)?;

    let today = NaiveDate::today_utc();
    let mut total_downloads = 0_u64;
    let mut aggregated_daily: BTreeMap<NaiveDate, u64> = BTreeMap::new();

    for (idx, name) in valid_crates.into_iter().enumerate() {
        let delay = client.crates_request_delay();
        if idx > 0 && !delay.is_zero() {
            thread::sleep(delay);
        }
        let meta_url = format!("{}/{name}", client.crates_api_base());
        let meta_resp = client.get_raw(&meta_url, &[("Accept", "application/json")], 3)?;
        if meta_resp.status != 200 {
            return Err(Error::http(meta_url, format!("HTTP {}", meta_resp.status)));
        }
        let meta_env: CrateMetaEnvelope = serde_json::from_str(&meta_resp.body)
            .map_err(|e| Error::json(format!("crates.io meta for {name}"), e))?;
        total_downloads = total_downloads.saturating_add(meta_env.krate.downloads);

        if !delay.is_zero() {
            thread::sleep(delay);
        }

        let dl_url = format!("{}/{name}/downloads", client.crates_api_base());
        let dl_resp = client.get_raw(&dl_url, &[("Accept", "application/json")], 3)?;
        if dl_resp.status != 200 {
            return Err(Error::http(dl_url, format!("HTTP {}", dl_resp.status)));
        }
        let dl_env: CrateDownloadsEnvelope = serde_json::from_str(&dl_resp.body)
            .map_err(|e| Error::json(format!("crates.io downloads for {name}"), e))?;

        for row in dl_env.version_downloads {
            if let Ok(d) = NaiveDate::parse_iso_prefix(&row.date) {
                *aggregated_daily.entry(d).or_insert(0) += row.downloads;
            }
        }
        for row in dl_env.meta.extra_downloads {
            if let Ok(d) = NaiveDate::parse_iso_prefix(&row.date) {
                *aggregated_daily.entry(d).or_insert(0) += row.downloads;
            }
        }
    }

    let points = reconstruct_cumulative_from_total(&aggregated_daily, total_downloads, today);
    Ok(SecondarySeries {
        kind: SecondaryKind::Crates,
        label_en,
        label_zh,
        packages: normalized_packages,
        points,
    })
}
