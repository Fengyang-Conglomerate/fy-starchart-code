//! `PyPI` (`pypistats.org`) downloads adapter with PEP 503 package name normalization, 180-day daily fetching, and same-provider/same-package baseline continuation.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};
use crate::refined::parse_unscoped_package_name;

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

/// Normalizes a `PyPI` package name per PEP 503 (lowercased with consecutive `[-_.]` runs collapsed to a single `'-'`).
#[must_use]
pub(crate) fn normalize_pypi_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_dash = false;
    for ch in name.chars() {
        if matches!(ch, '-' | '_' | '.') {
            if !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        } else {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        }
    }
    out
}

/// Validates and deduplicates `PyPI` package names per PEP 503, returning a sorted list of unique normalized names.
pub(crate) fn validate_and_dedup_pypi(packages: &[String]) -> Result<Vec<String>> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for raw in packages {
        if raw.trim().is_empty() {
            continue;
        }
        let validated = parse_unscoped_package_name(raw)?;
        seen.insert(normalize_pypi_name(validated.as_inner()));
    }
    if seen.is_empty() {
        return Err(Error::InvalidInput(
            "at least one package name is required for PyPI secondary axis".into(),
        ));
    }
    Ok(seen.into_iter().collect())
}

/// Fetches recent 180-day downloads for one or more `PyPI` packages and continues cumulatively from a compatible existing archive baseline.
///
/// Strictly verifies `existing.kind == SecondaryKind::Pypi` and matching package lists to prevent cross-provider baseline contamination (`crates`/`npm`);
/// preserves the existing baseline when remote returns an empty increment instead of resetting to zero.
///
/// # Errors
///
/// Returns [`Error`] if the package list is empty or invalid, or a network/parsing error occurs.
pub fn fetch_pypi_downloads(
    client: &HttpClient,
    packages: &[String],
    existing: Option<&SecondarySeries>,
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    let normalized_packages = validate_and_dedup_pypi(packages)?;

    let today = NaiveDate::today_utc();
    let mut daily_deltas: BTreeMap<NaiveDate, u64> = BTreeMap::new();

    for pkg in &normalized_packages {
        let url = format!("{}/{pkg}/overall?mirrors=false", client.pypi_api_base());
        let resp = client.get_raw(&url, &[("Accept", "application/json")], 3)?;
        if resp.status != 200 {
            return Err(Error::http(url, format!("HTTP {}", resp.status)));
        }
        let parsed: PypiOverallResponse = serde_json::from_str(&resp.body)
            .map_err(|e| Error::json(format!("pypistats for {pkg}"), e))?;
        for row in parsed.data {
            if let Ok(d) = NaiveDate::parse_iso_prefix(&row.date) {
                *daily_deltas.entry(d).or_insert(0) += row.downloads;
            }
        }
    }

    // Prevent cross-provider contamination: reuse baseline only when existing series is PyPI with a matching (or unset) package list
    let compatible_existing = existing.filter(|s| {
        s.kind == SecondaryKind::Pypi
            && (s.packages.is_empty() || s.packages == normalized_packages)
    });

    if daily_deltas.is_empty() {
        let points = if let Some(prev) = compatible_existing
            && !prev.points.is_empty()
        {
            let mut preserved = prev.points.clone();
            if preserved.last().is_some_and(|p| p.date < today) {
                let last_val = preserved.last().map_or(0, |p| p.value);
                preserved.push(DailyPoint {
                    date: today,
                    value: last_val,
                });
            }
            preserved
        } else {
            vec![DailyPoint {
                date: today,
                value: 0,
            }]
        };
        return Ok(SecondarySeries {
            kind: SecondaryKind::Pypi,
            label_en,
            label_zh,
            packages: normalized_packages,
            points,
        });
    }

    // Continue cumulatively from the last archived point before the 180-day window so earlier history is never lost
    let first_new_date = daily_deltas.keys().next().copied();
    let base_before_window = compatible_existing
        .zip(first_new_date)
        .map_or(0, |(s, first)| {
            s.points
                .iter()
                .rev()
                .find(|p| p.date < first)
                .map_or(0, |p| p.value)
        });

    let mut running = base_before_window;
    let mut points = Vec::with_capacity(daily_deltas.len());
    for (date, gain) in daily_deltas {
        running = running.saturating_add(gain);
        points.push(DailyPoint {
            date,
            value: running,
        });
    }

    Ok(SecondarySeries {
        kind: SecondaryKind::Pypi,
        label_en,
        label_zh,
        packages: normalized_packages,
        points,
    })
}
