//! `npm` registry downloads adapter: fetches chunked daily download ranges and accumulates a cumulative curve.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};

const NPM_API_BASE: &str = "https://api.npmjs.org/downloads/range";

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

/// Fetches the cumulative download curve for one or more `npm` packages from `start_date` through today in chunked ranges.
///
/// # Errors
///
/// Returns [`Error`] if the package list is empty, a network request fails, or response JSON parsing fails.
pub fn fetch_npm_downloads(
    client: &HttpClient,
    packages: &[String],
    start_date: NaiveDate,
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    if packages.is_empty() {
        return Err(Error::InvalidInput(
            "at least one package name is required for npm secondary axis".into(),
        ));
    }

    let today = NaiveDate::today_utc();
    // The npm API provides data starting 2015-01-10 and caps single requests at ~18 months (chunk by 500 days)
    let floor_date = NaiveDate::from_ymd(2015, 1, 10)?;
    let effective_start = start_date.max(floor_date).min(today);

    let mut daily_totals: BTreeMap<NaiveDate, u64> = BTreeMap::new();

    for pkg in packages {
        let trimmed = pkg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cursor = effective_start;
        while cursor <= today {
            let chunk_end = cursor.add_days(499).min(today);
            let url = format!("{NPM_API_BASE}/{cursor}:{chunk_end}/{trimmed}");
            let resp = client.get_raw(&url, &[("Accept", "application/json")], 3)?;
            if resp.status == 404 {
                break;
            }
            if resp.status != 200 {
                return Err(Error::http(url, format!("HTTP {}", resp.status)));
            }
            let parsed: NpmRangeResponse = serde_json::from_str(&resp.body)
                .map_err(|e| Error::json(format!("npm downloads for {trimmed}"), e))?;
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
        points,
    })
}
