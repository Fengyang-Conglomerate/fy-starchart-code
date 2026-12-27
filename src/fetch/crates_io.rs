//! `crates.io` downloads adapter: supports single-crate and multi-crate workspace aggregation, strict `<= 1 req/s` polite rate limiting, and 90-day cumulative back-calculation.

use std::collections::BTreeMap;
use std::thread;

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};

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

/// Reconstructs a daily cumulative curve from the all-time total download count and recent 90-day daily deltas.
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

/// Fetches the cumulative download curve for one or more crates (supporting multi-crate Rust workspaces).
///
/// Sleeps `1.1s` between requests by default to strictly comply with the `crates.io` crawler policy (`<= 1 req/s`).
///
/// # Errors
///
/// Returns [`Error`] if the crate list is empty, a network error occurs, or `crates.io` returns a non-`200` status code.
pub fn fetch_crates_downloads(
    client: &HttpClient,
    crates: &[String],
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    let valid_crates: Vec<&str> = crates
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if valid_crates.is_empty() {
        return Err(Error::InvalidInput(
            "at least one crate name is required for crates.io secondary axis".into(),
        ));
    }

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
        points,
    })
}
