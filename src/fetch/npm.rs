//! `npm` Registry downloads adapter: fetches daily counts in date chunks and accumulates them into a cumulative download curve.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};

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

/// Fetches the cumulative download curve for one or more npm packages from `start_date` to today in date chunks.
///
/// # Errors
///
/// Returns [`Error`] if the package list is empty, a network request fails, or response parsing fails.
pub fn fetch_npm_downloads(
    client: &HttpClient,
    packages: &[String],
    start_date: NaiveDate,
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    let valid_packages: Vec<&str> = packages
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if valid_packages.is_empty() {
        return Err(Error::InvalidInput(
            "at least one package name is required for npm secondary axis".into(),
        ));
    }

    let today = NaiveDate::today_utc();
    // The npm API serves data starting 2015-01-10 with a ~18-month max window (chunked into 500-day spans).
    let floor_date = NaiveDate::from_ymd(2015, 1, 10)?;
    let effective_start = start_date.max(floor_date).min(today);

    let mut daily_totals: BTreeMap<NaiveDate, u64> = BTreeMap::new();

    for trimmed in valid_packages {
        let mut cursor = effective_start;
        while cursor <= today {
            let chunk_end = cursor.add_days(499).min(today);
            let url = format!("{}/{cursor}:{chunk_end}/{trimmed}", client.npm_api_base());
            let resp = client.get_raw(&url, &[("Accept", "application/json")], 3)?;
            if resp.status == 404 {
                // Chunks predating package publication may return 404; advance to subsequent chunks rather than aborting.
                if chunk_end >= today {
                    break;
                }
                cursor = chunk_end.add_days(1);
                continue;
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
