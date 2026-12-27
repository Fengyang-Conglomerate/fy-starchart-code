//! Core data models for time series, releases, geographic distribution, and incremental history snapshots.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::layout::release::sort_releases;
use crate::refined::{CountryCode, deserialize_country_code, parse_country_code};

/// Single daily cumulative metric sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyPoint {
    /// Sample date (UTC `YYYY-MM-DD`).
    pub date: NaiveDate,
    /// Cumulative value as of `date`.
    pub value: u64,
}

/// Repository release event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseEvent {
    /// Git tag name (e.g. `v0.2.0`, `v1.0.0-rc.1`).
    pub tag: String,
    /// Release date (UTC `YYYY-MM-DD`).
    pub date: NaiveDate,
    /// Whether the release is marked as a prerelease.
    #[serde(default)]
    pub prerelease: bool,
}

/// Secondary metric axis data provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecondaryKind {
    /// Hide secondary axis (single-axis mode).
    #[default]
    None,
    /// Rust `crates.io` downloads.
    Crates,
    /// JS/TS `npm` downloads.
    Npm,
    /// Python `PyPI` downloads.
    Pypi,
    /// Custom time-series metric (local JSON / CSV).
    Custom,
}

impl SecondaryKind {
    /// Returns the default English badge label.
    #[must_use]
    pub const fn default_label_en(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Crates => "crates.io",
            Self::Npm => "npm",
            Self::Pypi => "PyPI",
            Self::Custom => "metric",
        }
    }

    /// Returns the default Chinese badge label.
    #[must_use]
    pub const fn default_label_zh(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Crates => "crates.io",
            Self::Npm => "npm",
            Self::Pypi => "PyPI",
            Self::Custom => "指标",
        }
    }
}

/// Full time series and metadata for the secondary metric axis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondarySeries {
    /// Metric provider kind.
    pub kind: SecondaryKind,
    /// Optional custom English label (falls back to the `kind` default when empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    /// Optional custom Chinese label (falls back to the `kind` default when empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_zh: Option<String>,
    /// Cumulative data points sorted by ascending date.
    pub points: Vec<DailyPoint>,
}

impl SecondarySeries {
    /// Returns the display badge label for the selected language.
    #[must_use]
    pub fn badge_label(&self, is_zh: bool) -> &str {
        if is_zh {
            self.label_zh
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.kind.default_label_zh())
        } else {
            self.label_en
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.kind.default_label_en())
        }
    }

    /// Returns the latest cumulative value (`0` if empty).
    #[must_use]
    pub fn latest_value(&self) -> u64 {
        self.points.last().map_or(0, |p| p.value)
    }

    /// Incrementally merges incoming daily cumulative points by date (taking the larger value on duplicate dates while maintaining chronological order and monotonicity).
    pub fn merge_cumulative(&mut self, incoming: &[DailyPoint]) {
        let mut map: BTreeMap<NaiveDate, u64> =
            self.points.iter().map(|p| (p.date, p.value)).collect();
        for p in incoming {
            map.entry(p.date)
                .and_modify(|v| *v = (*v).max(p.value))
                .or_insert(p.value);
        }
        let mut running_max = 0_u64;
        self.points = map
            .into_iter()
            .map(|(date, val)| {
                running_max = running_max.max(val);
                DailyPoint {
                    date,
                    value: running_max,
                }
            })
            .collect();
    }
}

/// Full single-repository history snapshot (persisted to `data/history.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoHistory {
    /// Repository full name (`owner/repo`).
    pub repo: String,
    /// Date the snapshot was last updated.
    pub updated_at: NaiveDate,
    /// Cumulative star count series sorted by ascending date.
    pub stars: Vec<DailyPoint>,
    /// Release events sorted by ascending release date.
    #[serde(default)]
    pub releases: Vec<ReleaseEvent>,
    /// Optional secondary metric series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary: Option<SecondarySeries>,
}

impl RepoHistory {
    /// Returns the latest cumulative star count.
    #[must_use]
    pub fn latest_stars(&self) -> u64 {
        self.stars.last().map_or(0, |p| p.value)
    }

    /// Verifies repository identity match, then orders and merges incoming cumulative stars, releases, and secondary data.
    ///
    /// - Returns [`Error::InvalidInput`] if repository names differ (case-insensitive), preventing accidental merges across mismatched snapshot files;
    /// - Preserves archived star points earlier than `incoming.stars`'s first date and treats `incoming.stars` as authoritative for the overlapping window;
    /// - Replaces releases with the freshly fetched authoritative set sorted by date and numeric `SemVer` order;
    /// - Incrementally merges matching secondary providers (retaining points outside rolling API windows), replaces on provider change, and clears on explicit `None`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if the existing and incoming snapshots belong to different repositories.
    pub fn try_merge_with(&mut self, incoming: Self) -> Result<()> {
        if !self.repo.is_empty() && !self.repo.eq_ignore_ascii_case(&incoming.repo) {
            return Err(Error::InvalidInput(format!(
                "snapshot belongs to '{}', cannot merge data from '{}'",
                self.repo, incoming.repo
            )));
        }
        self.merge_with(incoming);
        Ok(())
    }

    /// Orders and merges incoming cumulative stars, releases, and secondary data without checking repository identity (CLI paths should prefer [`Self::try_merge_with`]).
    pub fn merge_with(&mut self, mut incoming: Self) {
        self.repo = incoming.repo;
        self.updated_at = self.updated_at.max(incoming.updated_at);

        // Star series: preserve archived points before the incoming window; treat incoming data as authoritative over its span
        if !incoming.stars.is_empty() {
            let mut incoming_map: BTreeMap<NaiveDate, u64> = BTreeMap::new();
            for p in incoming.stars {
                incoming_map.insert(p.date, p.value);
            }
            let first_incoming_date = incoming_map
                .keys()
                .next()
                .copied()
                .unwrap_or(self.updated_at);
            let mut star_map: BTreeMap<NaiveDate, u64> = self
                .stars
                .iter()
                .filter(|p| p.date < first_incoming_date)
                .map(|p| (p.date, p.value))
                .collect();
            star_map.extend(incoming_map);
            self.stars = star_map
                .into_iter()
                .map(|(date, value)| DailyPoint { date, value })
                .collect();
        }

        // Releases: replace with the latest authoritative remote set sorted by date and numeric SemVer order so deleted releases or switched sources leave no stale entries
        sort_releases(&mut incoming.releases);
        self.releases = incoming.releases;

        // Secondary axis: incrementally merge matching kinds to retain earlier history; replace on provider change; clear on explicit None
        match (&mut self.secondary, incoming.secondary) {
            (Some(existing), Some(new_sec)) if existing.kind == new_sec.kind => {
                if new_sec.label_en.is_some() {
                    existing.label_en = new_sec.label_en;
                }
                if new_sec.label_zh.is_some() {
                    existing.label_zh = new_sec.label_zh;
                }
                existing.merge_cumulative(&new_sec.points);
            }
            (_, new_sec) => {
                self.secondary = new_sec;
            }
        }
    }
}

/// Stargazer count for a single country/region.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountryStat {
    /// Statically verified ISO 3166-1 alpha-2 two-letter country/region code via `fy-refine` (e.g. `CN`, `US`, `DE`).
    #[serde(deserialize_with = "deserialize_country_code")]
    pub code: CountryCode,
    /// Number of stargazers matched to this country/region.
    pub count: u64,
}

impl CountryStat {
    /// Constructs a country/region statistic with a verified code.
    #[must_use]
    pub const fn new(code: CountryCode, count: u64) -> Self {
        Self { code, count }
    }
}

/// Full history snapshot for the organization overview dual-panel board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgHistory {
    /// GitHub organization login (e.g. `Fengyang-Conglomerate`).
    pub org: String,
    /// Date the snapshot was last updated.
    pub updated_at: NaiveDate,
    /// Total number of public repositories included in the aggregation.
    pub repo_count: usize,
    /// Aggregated cumulative star series across the organization.
    pub stars: Vec<DailyPoint>,
    /// Stargazer counts per country/region (sorted by descending count).
    #[serde(default)]
    pub countries: Vec<CountryStat>,
    /// Cached `login -> raw location` map to avoid re-fetching unchanged user profiles daily.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub user_locations: BTreeMap<String, Option<String>>,
}

impl OrgHistory {
    /// Returns the latest cumulative star count across the organization.
    #[must_use]
    pub fn total_stars(&self) -> u64 {
        self.stars.last().map_or(0, |p| p.value)
    }

    /// Returns the number of countries/regions with at least one stargazer.
    #[must_use]
    pub fn region_count(&self) -> usize {
        self.countries.iter().filter(|c| c.count > 0).count()
    }
}

/// Unified persistent snapshot container supporting both repository and organization JSON schemas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "schema", rename_all = "kebab-case")]
pub enum HistorySnapshot {
    /// Single-repository snapshot.
    Repo(RepoHistory),
    /// Organization overview board snapshot.
    Org(OrgHistory),
}

impl HistorySnapshot {
    /// Loads a snapshot from a JSON file.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if reading the file or deserializing JSON fails.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
        serde_json::from_str(&text)
            .map_err(|e| Error::json(format!("reading snapshot {}", path.display()), e))
    }

    /// Writes the snapshot as pretty-printed JSON (creating parent directories automatically).
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if directory creation, JSON serialization, or file writing fails.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let mut json = serde_json::to_string_pretty(self)
            .map_err(|e| Error::json(format!("serializing snapshot {}", path.display()), e))?;
        json.push('\n');
        std::fs::write(path, json).map_err(|e| Error::io(path, e))
    }
}

/// Builds an 80-release sample repository dataset for offline demos and visual verification.
#[must_use]
pub fn sample_repo_history(with_crates: bool) -> RepoHistory {
    let origin_date =
        NaiveDate::from_ymd(2025, 7, 1).unwrap_or_else(|_| NaiveDate::from_unix_days(20_270));
    let star_vals: [u64; 16] = [
        12, 28, 45, 76, 130, 195, 240, 310, 420, 560, 690, 810, 960, 1120, 1280, 1420,
    ];
    let dl_vals: [u64; 16] = [
        800, 1900, 3600, 6200, 9800, 14200, 19600, 26100, 33400, 41500, 49200, 56800, 64200, 71100,
        77800, 84200,
    ];

    let stars: Vec<DailyPoint> = star_vals
        .iter()
        .enumerate()
        .map(|(i, &value)| DailyPoint {
            date: origin_date.add_days(i64::try_from(i).unwrap_or(0) * 35),
            value,
        })
        .collect();

    let end_date = stars.last().map_or(origin_date, |p| p.date);
    let total_days = end_date.days_since(origin_date);

    // Generate 80 realistic SemVer releases to exercise the three-tier funnel and NMS zero-overlap placement
    let mut releases = Vec::with_capacity(80);
    let mut major = 0_u64;
    let mut minor = 1_u64;
    let mut patch = 0_u64;
    for i in 0..80_usize {
        let ratio = 0.04 + ((i as f64) / 79.0) * 0.91;
        let date = origin_date.add_days((ratio * (total_days as f64)).round() as i64);
        if i == 0 {
            major = 0;
            minor = 1;
            patch = 0;
        } else if i == 54 {
            major = 1;
            minor = 0;
            patch = 0;
        } else if i == 72 {
            major = 2;
            minor = 0;
            patch = 0;
        } else if i % 8 == 0 {
            minor += 1;
            patch = 0;
        } else {
            patch += 1;
        }
        releases.push(ReleaseEvent {
            tag: format!("v{major}.{minor}.{patch}"),
            date,
            prerelease: false,
        });
    }

    let secondary = with_crates.then(|| SecondarySeries {
        kind: SecondaryKind::Crates,
        label_en: None,
        label_zh: None,
        points: dl_vals
            .iter()
            .enumerate()
            .map(|(i, &value)| DailyPoint {
                date: origin_date.add_days(i64::try_from(i).unwrap_or(0) * 35),
                value,
            })
            .collect(),
    });

    RepoHistory {
        repo: "Fengyang-Conglomerate/fy-refine-code".to_string(),
        updated_at: end_date,
        stars,
        releases,
        secondary,
    }
}

/// Builds a sample organization overview dual-panel board dataset for offline demos and visual verification.
#[must_use]
pub fn sample_org_history() -> OrgHistory {
    let origin_date =
        NaiveDate::from_ymd(2025, 7, 1).unwrap_or_else(|_| NaiveDate::from_unix_days(20_270));
    let vals: [u64; 14] = [
        85, 160, 270, 410, 620, 890, 1180, 1520, 1980, 2450, 3020, 3680, 4390, 5120,
    ];
    let stars: Vec<DailyPoint> = vals
        .iter()
        .enumerate()
        .map(|(i, &value)| DailyPoint {
            date: origin_date.add_days(i64::try_from(i).unwrap_or(0) * 40),
            value,
        })
        .collect();
    let end_date = stars.last().map_or(origin_date, |p| p.date);

    let countries = [
        ("CN", 380_u64),
        ("US", 240),
        ("DE", 110),
        ("JP", 90),
        ("SG", 60),
        ("GB", 55),
        ("FR", 35),
        ("AU", 20),
        ("BR", 10),
    ]
    .into_iter()
    .filter_map(|(code, count)| {
        parse_country_code(code)
            .ok()
            .map(|c| CountryStat::new(c, count))
    })
    .collect();

    OrgHistory {
        org: "Fengyang-Conglomerate".to_string(),
        updated_at: end_date,
        repo_count: 12,
        stars,
        countries,
        user_locations: BTreeMap::new(),
    }
}
