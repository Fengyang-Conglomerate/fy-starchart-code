//! Core data models for time series, releases, geographic stats, and incremental history snapshots.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::date::NaiveDate;
use crate::error::{Error, Result};

/// A single daily cumulative metric sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyPoint {
    /// Sample date (UTC `YYYY-MM-DD`).
    pub date: NaiveDate,
    /// Cumulative value as of this date.
    pub value: u64,
}

/// A repository release event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseEvent {
    /// Git tag name (e.g., `v0.2.0`, `v1.0.0-rc.1`).
    pub tag: String,
    /// Publication date (UTC `YYYY-MM-DD`).
    pub date: NaiveDate,
    /// Whether the release is marked as a prerelease.
    #[serde(default)]
    pub prerelease: bool,
}

/// Data source provider for the secondary metric axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecondaryKind {
    /// Disable the secondary axis (single-axis mode).
    #[default]
    None,
    /// Rust crates.io download counts.
    Crates,
    /// JS/TS npm download counts.
    Npm,
    /// Python `PyPI` download counts.
    Pypi,
    /// Custom time-series metric loaded from local JSON or CSV.
    Custom,
}

impl SecondaryKind {
    /// Return the default English metric badge label.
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

    /// Return the default Chinese metric badge label.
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

/// Complete series and metadata for the secondary metric axis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondarySeries {
    /// Metric provider kind.
    pub kind: SecondaryKind,
    /// Optional custom English label (falls back to the default for `kind` when empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    /// Optional custom Chinese label (falls back to the default for `kind` when empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_zh: Option<String>,
    /// Cumulative values sorted in ascending date order.
    pub points: Vec<DailyPoint>,
}

impl SecondarySeries {
    /// Resolve the display badge label for the requested language.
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

    /// Return the latest cumulative value (`0` if empty).
    #[must_use]
    pub fn latest_value(&self) -> u64 {
        self.points.last().map_or(0, |p| p.value)
    }

    /// Incrementally merge incoming daily cumulative points into this series, keeping the larger
    /// value on matching dates and preserving chronological, non-decreasing order.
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

/// Complete historical snapshot for a single repository (persisted to e.g. `data/history.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoHistory {
    /// Full repository name (`owner/repo`).
    pub repo: String,
    /// Date when the snapshot was last updated.
    pub updated_at: NaiveDate,
    /// Cumulative star series sorted in ascending date order.
    pub stars: Vec<DailyPoint>,
    /// Releases sorted in ascending publication date order.
    #[serde(default)]
    pub releases: Vec<ReleaseEvent>,
    /// Optional secondary metric axis series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary: Option<SecondarySeries>,
}

impl RepoHistory {
    /// Return the latest cumulative star count.
    #[must_use]
    pub fn latest_stars(&self) -> u64 {
        self.stars.last().map_or(0, |p| p.value)
    }

    /// Merge an incoming repository snapshot while keeping stars, releases, and secondary data
    /// sorted.
    pub fn merge_with(&mut self, incoming: Self) {
        self.repo = incoming.repo;
        self.updated_at = self.updated_at.max(incoming.updated_at);

        // Prefer freshly fetched star counts while preserving earlier archived history
        let mut star_map: BTreeMap<NaiveDate, u64> =
            self.stars.iter().map(|p| (p.date, p.value)).collect();
        for p in incoming.stars {
            star_map.insert(p.date, p.value);
        }
        self.stars = star_map
            .into_iter()
            .map(|(date, value)| DailyPoint { date, value })
            .collect();

        // Deduplicate releases by tag and sort in ascending date order
        let mut rel_map: BTreeMap<String, ReleaseEvent> = self
            .releases
            .drain(..)
            .map(|r| (r.tag.clone(), r))
            .collect();
        for r in incoming.releases {
            rel_map.insert(r.tag.clone(), r);
        }
        let mut releases: Vec<ReleaseEvent> = rel_map.into_values().collect();
        releases.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.tag.cmp(&b.tag)));
        self.releases = releases;

        // Incrementally merge secondary series (preserving archived points outside 90/180-day rolling windows)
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
            (_, Some(new_sec)) => {
                self.secondary = Some(new_sec);
            }
            (_, None) => {}
        }
    }
}

/// Stargazer count for a single country or region.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountryStat {
    /// ISO 3166-1 alpha-2 country/region code (e.g., `CN`, `US`, `DE`, `JP`, `SG`).
    pub code: String,
    /// Number of stargazers resolved to this country/region.
    pub count: u64,
}

/// Complete historical snapshot for an organization overview board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgHistory {
    /// GitHub organization login (e.g., `Fengyang-Conglomerate`).
    pub org: String,
    /// Date when the snapshot was last updated.
    pub updated_at: NaiveDate,
    /// Total number of public repositories included.
    pub repo_count: usize,
    /// Aggregated cumulative star series across the organization.
    pub stars: Vec<DailyPoint>,
    /// Stargazer counts per country/region, sorted descending by count.
    #[serde(default)]
    pub countries: Vec<CountryStat>,
    /// Cached `login -> raw location` map to avoid re-fetching unchanged user profiles daily.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub user_locations: BTreeMap<String, Option<String>>,
}

impl OrgHistory {
    /// Return the latest total cumulative stars across the organization.
    #[must_use]
    pub fn total_stars(&self) -> u64 {
        self.stars.last().map_or(0, |p| p.value)
    }

    /// Return the number of countries/regions with at least one stargazer.
    #[must_use]
    pub fn region_count(&self) -> usize {
        self.countries.iter().filter(|c| c.count > 0).count()
    }
}

/// Unified persisted snapshot container supporting both repository and organization schemas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "schema", rename_all = "kebab-case")]
pub enum HistorySnapshot {
    /// Single-repository snapshot.
    Repo(RepoHistory),
    /// Organization overview board snapshot.
    Org(OrgHistory),
}

impl HistorySnapshot {
    /// Load a snapshot from a JSON file.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if reading the file or deserializing JSON fails.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
        serde_json::from_str(&text)
            .map_err(|e| Error::json(format!("reading snapshot {}", path.display()), e))
    }

    /// Write the snapshot as pretty-printed JSON, creating parent directories if needed.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if creating directories, serializing JSON, or writing the file fails.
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
