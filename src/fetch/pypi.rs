//! `PyPI` (`pypistats.org`) downloads adapter: fetches trailing 180-day daily totals and stitches them onto prior snapshots for long-term accumulation.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};

const PYPISTATS_API_BASE: &str = "https://pypistats.org/api/packages";

#[derive(Debug, Deserialize)]
struct PypiOverallResponse {
    #[serde(default)]
    data: Vec<PypiDayRow>,
}

#[derive(Debug, Deserialize)]
struct PypiDayRow {
    date: String,
    downloads: u64,
}

/// Fetches trailing 180-day downloads for one or more `PyPI` packages and continues accumulating from an existing snapshot baseline.
///
/// # Errors
///
/// Returns [`Error`] if the package list is empty, a network request fails, or response JSON parsing fails.
pub fn fetch_pypi_downloads(
    client: &HttpClient,
    packages: &[String],
    existing: Option<&SecondarySeries>,
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    if packages.is_empty() {
        return Err(Error::InvalidInput(
            "at least one package name is required for PyPI secondary axis".into(),
        ));
    }

    let today = NaiveDate::today_utc();
    let mut daily_deltas: BTreeMap<NaiveDate, u64> = BTreeMap::new();

    for pkg in packages {
        let trimmed = pkg.trim().to_lowercase();
        if trimmed.is_empty() {
            continue;
        }
        let url = format!("{PYPISTATS_API_BASE}/{trimmed}/overall?mirrors=false");
        let resp = client.get_raw(&url, &[("Accept", "application/json")], 3)?;
        if resp.status != 200 {
            return Err(Error::http(url, format!("HTTP {}", resp.status)));
        }
        let parsed: PypiOverallResponse = serde_json::from_str(&resp.body)
            .map_err(|e| Error::json(format!("pypistats for {trimmed}"), e))?;
        for row in parsed.data {
            if let Ok(d) = NaiveDate::parse_iso_prefix(&row.date) {
                *daily_deltas.entry(d).or_insert(0) += row.downloads;
            }
        }
    }

    // If an existing snapshot is available, continue from the last archived point before the 180-day window so older history is never lost
    let first_new_date = daily_deltas.keys().next().copied();
    let base_before_window = existing.zip(first_new_date).map_or(0, |(s, first)| {
        s.points
            .iter()
            .rev()
            .find(|p| p.date < first)
            .map_or(0, |p| p.value)
    });

    let mut running = base_before_window;
    let mut points = Vec::new();
    for (date, gain) in daily_deltas {
        running = running.saturating_add(gain);
        points.push(DailyPoint {
            date,
            value: running,
        });
    }
    if points.is_empty() {
        points.push(DailyPoint {
            date: today,
            value: base_before_window,
        });
    }

    Ok(SecondarySeries {
        kind: SecondaryKind::Pypi,
        label_en,
        label_zh,
        points,
    })
}
