//! `npm` registry downloads adapter supporting scoped `@scope/pkg` packages, deduplication, chunked fetching, and explicit errors when all chunks return `404`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};
use crate::refined::parse_package_name;

#[derive(Debug, Deserialize)]
struct NpmRangeResponse {
    #[serde(default)]
    downloads: Vec<NpmDay>,
}

#[derive(Debug, Deserialize)]
struct NpmDay {
    day: String,
    downloads: u64,
}

/// Validates and deduplicates npm package names (supporting `@scope/pkg`), returning `(fetch_names, sorted_normalized_packages)`.
pub(crate) fn validate_and_dedup_npm(packages: &[String]) -> Result<(Vec<String>, Vec<String>)> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut fetch_names = Vec::new();
    for raw in packages {
        if raw.trim().is_empty() {
            continue;
        }
        let validated = parse_package_name(raw)?;
        let canonical = validated.as_inner().to_ascii_lowercase();
        if seen.insert(canonical) {
            fetch_names.push(validated.into_inner());
        }
    }
    if fetch_names.is_empty() {
        return Err(Error::InvalidInput(
            "at least one package name is required for npm secondary axis".into(),
        ));
    }
    let normalized_packages: Vec<String> = seen.into_iter().collect();
    Ok((fetch_names, normalized_packages))
}

/// Fetches cumulative downloads for one or more npm packages in chunks from `start_date` to today.
///
/// # Errors
///
/// Returns [`Error`] if the package list is empty or invalid, every chunk returns `404` (package not found), or a network/parsing error occurs.
pub fn fetch_npm_downloads(
    client: &HttpClient,
    packages: &[String],
    start_date: NaiveDate,
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    let (valid_packages, normalized_packages) = validate_and_dedup_npm(packages)?;

    let today = NaiveDate::today_utc();
    // npm API provides data from 2015-01-10 onward with an ~18-month cap per request (use 500-day chunks)
    let floor_date = NaiveDate::from_ymd(2015, 1, 10)?;
    let effective_start = start_date.max(floor_date).min(today);

    let mut daily_totals: BTreeMap<NaiveDate, u64> = BTreeMap::new();

    for pkg_name in valid_packages {
        let mut cursor = effective_start;
        let mut saw_200 = false;
        let mut last_url = String::new();
        while cursor <= today {
            let chunk_end = cursor.add_days(499).min(today);
            let url = format!("{}/{cursor}:{chunk_end}/{pkg_name}", client.npm_api_base());
            last_url.clone_from(&url);
            let resp = client.get_raw(&url, &[("Accept", "application/json")], 3)?;
            if resp.status == 404 {
                // Early chunks predating the package's publication may return 404; advance to subsequent chunks instead of aborting
                if chunk_end >= today {
                    break;
                }
                cursor = chunk_end.add_days(1);
                continue;
            }
            if resp.status != 200 {
                return Err(Error::http(url, format!("HTTP {}", resp.status)));
            }
            saw_200 = true;
            let parsed: NpmRangeResponse = serde_json::from_str(&resp.body)
                .map_err(|e| Error::json(format!("npm downloads for {pkg_name}"), e))?;
            for item in parsed.downloads {
                if let Ok(d) = NaiveDate::parse_iso_prefix(&item.day) {
                    *daily_totals.entry(d).or_insert(0) += item.downloads;
                }
            }
            if chunk_end >= today {
                break;
            }
            cursor = chunk_end.add_days(1);
        }
        if !saw_200 {
            return Err(Error::http(
                last_url,
                format!("HTTP 404 (npm package '{pkg_name}' not found across requested ranges)"),
            ));
        }
    }

    let mut running = 0_u64;
    let mut points = Vec::new();
    for (date, gain) in daily_totals {
        running = running.saturating_add(gain);
        if running > 0 || !points.is_empty() {
            points.push(DailyPoint {
                date,
                value: running,
            });
        }
    }
    if points.is_empty() {
        points.push(DailyPoint {
            date: today,
            value: 0,
        });
    }

    Ok(SecondarySeries {
        kind: SecondaryKind::Npm,
        label_en,
        label_zh,
        packages: normalized_packages,
        points,
    })
}
