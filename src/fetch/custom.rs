//! Custom local time-series adapter supporting standard JSON and CSV (`date,value`) for arbitrary ecosystems.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::model::{DailyPoint, SecondaryKind, SecondarySeries};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum CustomJsonPayload {
    Array(Vec<DailyPoint>),
    Wrapped { points: Vec<DailyPoint> },
}

/// Loads custom secondary-axis time-series data from a local JSON or CSV file.
///
/// Supported input formats:
/// - JSON array: `[{"date": "2026-01-01", "value": 120}, ...]`
/// - JSON object: `{"points": [{"date": "2026-01-01", "value": 120}, ...]}`
/// - CSV text (with optional `date,value` header and accurate 1-based line numbers on errors): `2026-01-01,120`
///
/// # Errors
///
/// Returns [`Error`] if reading the file fails, the format is invalid, or no data points are present.
pub fn load_custom_series(
    path: &Path,
    label_en: Option<String>,
    label_zh: Option<String>,
) -> Result<SecondarySeries> {
    let raw = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    let without_bom = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let trimmed = without_bom.trim();
    if trimmed.is_empty() {
        return Err(Error::InvalidInput(format!(
            "custom series file is empty: {}",
            path.display()
        )));
    }

    let points = if trimmed.starts_with('[') || trimmed.starts_with('{') {
        let payload: CustomJsonPayload = serde_json::from_str(trimmed)
            .map_err(|e| Error::json(format!("custom series {}", path.display()), e))?;
        match payload {
            CustomJsonPayload::Array(pts) | CustomJsonPayload::Wrapped { points: pts } => pts,
        }
    } else {
        // Preserve leading blank lines so 1-based CSV error line numbers match the source file exactly
        parse_csv_points(without_bom, path)?
    };

    if points.is_empty() {
        return Err(Error::InvalidInput(format!(
            "custom series contains no points: {}",
            path.display()
        )));
    }

    let mut ordered: BTreeMap<NaiveDate, u64> = BTreeMap::new();
    for p in points {
        ordered.insert(p.date, p.value);
    }
    let normalized = ordered
        .into_iter()
        .map(|(date, value)| DailyPoint { date, value })
        .collect();

    Ok(SecondarySeries {
        kind: SecondaryKind::Custom,
        label_en,
        label_zh,
        packages: Vec::new(),
        points: normalized,
    })
}

fn parse_csv_points(content: &str, path: &Path) -> Result<Vec<DailyPoint>> {
    let mut out = Vec::new();
    let mut seen_header = false;
    for (idx, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once(',') else {
            return Err(Error::InvalidInput(format!(
                "invalid CSV row at {}:{} (expected 'YYYY-MM-DD,value')",
                path.display(),
                idx + 1
            )));
        };
        let lhs = lhs.trim();
        let rhs = rhs.trim();
        // Skip the first non-comment header row even after leading `#` comments or blank lines
        if out.is_empty() && !seen_header && lhs.eq_ignore_ascii_case("date") {
            seen_header = true;
            continue;
        }
        let date = NaiveDate::parse_iso_prefix(lhs)?;
        let value: u64 = rhs.parse().map_err(|_| {
            Error::InvalidInput(format!(
                "invalid integer value '{rhs}' at {}:{}",
                path.display(),
                idx + 1
            ))
        })?;
        out.push(DailyPoint { date, value });
    }
    Ok(out)
}
