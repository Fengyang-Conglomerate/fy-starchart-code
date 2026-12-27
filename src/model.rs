//! Core data models for time series, releases, geographic distribution, and incremental history snapshots (supporting both compact TOML 1.0 and JSON).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::layout::release::sort_releases;
use crate::refined::{CountryCode, deserialize_country_code, parse_country_code};

/// Current TOML snapshot schema version.
pub const SNAPSHOT_SCHEMA_VERSION: u32 = 1;

/// Single daily cumulative metric sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyPoint {
    /// Sample date (UTC `YYYY-MM-DD`).
    pub date: NaiveDate,
    /// Cumulative value as of `date`.
    pub value: u64,
}

/// Normalizes an external time series into strictly ascending unique dates (retaining the larger value on duplicate dates).
///
/// Returns a direct clone without reordering when the input is already strictly ascending by date.
#[must_use]
pub fn normalize_daily_series(points: &[DailyPoint]) -> Vec<DailyPoint> {
    if points.windows(2).all(|w| w[0].date < w[1].date) {
        return points.to_vec();
    }
    let mut ordered: BTreeMap<NaiveDate, u64> = BTreeMap::new();
    for p in points {
        ordered
            .entry(p.date)
            .and_modify(|v| *v = (*v).max(p.value))
            .or_insert(p.value);
    }
    ordered
        .into_iter()
        .map(|(date, value)| DailyPoint { date, value })
        .collect()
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
#[non_exhaustive]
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
    /// Returns the serialized identifier (`kebab-case`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Crates => "crates",
            Self::Npm => "npm",
            Self::Pypi => "pypi",
            Self::Custom => "custom",
        }
    }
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
    /// Normalized package names associated with this series (used to detect package list changes so removed packages do not lock historical peaks).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<String>,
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

/// Full single-repository history snapshot (persisted to `data/history.toml` or `data/history.json`).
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
    /// - For `SecondaryKind::Custom`, replaces the series wholesale with the authoritative local file (preserving non-monotonic curves and edits);
    ///   for registry providers with unchanged kind and package list, merges incrementally; replaces when the package list or provider changes, and clears on `None`;
    ///   custom `label_en`/`label_zh` always follow the incoming config so clearing them reverts to defaults.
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

        // Secondary axis:
        // - Custom local files are full authoritative sources, replaced wholesale to support non-monotonic curves, corrections, and deletions;
        // - Same-kind registry series merge incrementally when the package list is unchanged to retain history outside rolling windows, and replace when the package list changes;
        // - Provider changes or explicit None replace directly.
        match (&mut self.secondary, incoming.secondary) {
            (Some(existing), Some(new_sec))
                if existing.kind == new_sec.kind && existing.kind != SecondaryKind::Custom =>
            {
                let packages_changed = !existing.packages.is_empty()
                    && !new_sec.packages.is_empty()
                    && existing.packages != new_sec.packages;
                if packages_changed {
                    self.secondary = Some(new_sec);
                } else {
                    existing.label_en = new_sec.label_en;
                    existing.label_zh = new_sec.label_zh;
                    if !new_sec.packages.is_empty() {
                        existing.packages = new_sec.packages;
                    }
                    existing.merge_cumulative(&new_sec.points);
                }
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

fn serialize_user_locations<S>(
    map: &BTreeMap<String, Option<String>>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let mut ser_map = serializer.serialize_map(Some(map.len()))?;
    for (k, v) in map {
        ser_map.serialize_entry(k, v.as_deref().unwrap_or(""))?;
    }
    ser_map.end()
}

fn deserialize_user_locations<'de, D>(
    deserializer: D,
) -> std::result::Result<BTreeMap<String, Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = BTreeMap::<String, Option<String>>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .map(|(k, v)| (k, v.filter(|s| !s.trim().is_empty())))
        .collect())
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
    ///
    /// Serializes `None` as `""` for full TOML 1.0 compatibility; deserializes both JSON `null` and TOML `""`.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        serialize_with = "serialize_user_locations",
        deserialize_with = "deserialize_user_locations"
    )]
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

/// Unified persistent snapshot container supporting repository and organization schemas in compact TOML 1.0 or JSON format.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "schema", rename_all = "kebab-case")]
pub enum HistorySnapshot {
    /// Single-repository snapshot.
    Repo(RepoHistory),
    /// Organization overview board snapshot.
    Org(OrgHistory),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SnapshotFormat {
    Toml,
    Json,
}

fn format_from_extension(path: &Path) -> Option<SnapshotFormat> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("toml") {
        Some(SnapshotFormat::Toml)
    } else if ext.eq_ignore_ascii_case("json") {
        Some(SnapshotFormat::Json)
    } else {
        None
    }
}

impl HistorySnapshot {
    /// Loads a snapshot from a TOML or JSON file (detects format by `.toml`/`.json` extension, falling back to leading `{` for unknown extensions).
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if reading the file or deserializing TOML/JSON fails.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
        let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let fmt = format_from_extension(path).unwrap_or_else(|| {
            if text.trim_start().starts_with('{') {
                SnapshotFormat::Json
            } else {
                SnapshotFormat::Toml
            }
        });
        match fmt {
            SnapshotFormat::Json => serde_json::from_str(text)
                .map_err(|e| Error::json(format!("reading snapshot {}", path.display()), e)),
            SnapshotFormat::Toml => toml::from_str(text)
                .map_err(|e| Error::toml_de(format!("reading snapshot {}", path.display()), e)),
        }
    }

    /// Atomically writes the snapshot according to the target file extension (`.toml` or `.json`) via a same-directory temp file + `rename` (creating parent directories automatically).
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the extension is not `.toml`/`.json`, serialization fails, or atomic persistence fails.
    pub fn save(&self, path: &Path) -> Result<()> {
        let fmt = format_from_extension(path).ok_or_else(|| {
            Error::InvalidInput(format!(
                "unsupported snapshot extension for {} (expected .toml or .json)",
                path.display()
            ))
        })?;
        let content = match fmt {
            SnapshotFormat::Json => {
                let mut json = serde_json::to_string_pretty(self).map_err(|e| {
                    Error::json(format!("serializing snapshot {}", path.display()), e)
                })?;
                json.push('\n');
                json
            }
            SnapshotFormat::Toml => self.to_toml_string()?,
        };
        write_file_atomic(path, content.as_bytes())
    }

    /// Serializes the snapshot to compact, human-readable standard TOML 1.0 text.
    ///
    /// Places top-level scalars (`schema`, `schema_version = 1`, `repo`/`org`, `updated_at`, `repo_count`) first and emits series/release/country arrays as single-line inline tables for clean line-by-line `git diff` and lossless `toml::from_str` round-tripping.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if any numeric value exceeds TOML 1.0 signed 64-bit integer bounds.
    pub fn to_toml_string(&self) -> Result<String> {
        let mut out = String::with_capacity(2048);
        match self {
            Self::Repo(repo) => write_repo_toml(&mut out, repo)?,
            Self::Org(org) => write_org_toml(&mut out, org)?,
        }
        Ok(out)
    }

    /// Parses a snapshot from TOML 1.0 text.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Toml`] if TOML parsing fails or fields violate snapshot constraints.
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let text = input.strip_prefix('\u{feff}').unwrap_or(input);
        toml::from_str(text).map_err(|e| Error::toml_de("parsing snapshot TOML", e))
    }
}

fn check_toml_u64(field: &str, value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| {
        Error::InvalidInput(format!(
            "TOML integer overflow for {field}: {value} exceeds i64::MAX"
        ))
    })
}

fn fmt_toml_str(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

fn fmt_toml_key(key: &str) -> String {
    if !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        key.to_string()
    } else {
        fmt_toml_str(key)
    }
}

fn write_daily_points_toml(out: &mut String, field: &str, points: &[DailyPoint]) -> Result<()> {
    if points.is_empty() {
        let _ = writeln!(out, "{field} = []");
        return Ok(());
    }
    let _ = writeln!(out, "{field} = [");
    for p in points {
        let val = check_toml_u64(field, p.value)?;
        let _ = writeln!(out, "  {{ date = \"{}\", value = {val} }},", p.date);
    }
    let _ = writeln!(out, "]");
    Ok(())
}

fn write_repo_toml(out: &mut String, repo: &RepoHistory) -> Result<()> {
    let _ = writeln!(out, "schema = \"repo\"");
    let _ = writeln!(out, "schema_version = {SNAPSHOT_SCHEMA_VERSION}");
    let _ = writeln!(out, "repo = {}", fmt_toml_str(&repo.repo));
    let _ = writeln!(out, "updated_at = \"{}\"", repo.updated_at);
    out.push('\n');

    write_daily_points_toml(out, "stars", &repo.stars)?;
    out.push('\n');

    if repo.releases.is_empty() {
        let _ = writeln!(out, "releases = []");
    } else {
        let _ = writeln!(out, "releases = [");
        for rel in &repo.releases {
            let _ = writeln!(
                out,
                "  {{ tag = {}, date = \"{}\", prerelease = {} }},",
                fmt_toml_str(&rel.tag),
                rel.date,
                rel.prerelease
            );
        }
        let _ = writeln!(out, "]");
    }

    if let Some(sec) = &repo.secondary {
        out.push('\n');
        let _ = writeln!(out, "[secondary]");
        let _ = writeln!(out, "kind = \"{}\"", sec.kind.as_str());
        if !sec.packages.is_empty() {
            let pkgs: Vec<String> = sec.packages.iter().map(|p| fmt_toml_str(p)).collect();
            let _ = writeln!(out, "packages = [{}]", pkgs.join(", "));
        }
        if let Some(en) = &sec.label_en {
            let _ = writeln!(out, "label_en = {}", fmt_toml_str(en));
        }
        if let Some(zh) = &sec.label_zh {
            let _ = writeln!(out, "label_zh = {}", fmt_toml_str(zh));
        }
        write_daily_points_toml(out, "points", &sec.points)?;
    }

    Ok(())
}

fn write_org_toml(out: &mut String, org: &OrgHistory) -> Result<()> {
    let repo_count = i64::try_from(org.repo_count).map_err(|_| {
        Error::InvalidInput(format!(
            "TOML integer overflow for repo_count: {} exceeds i64::MAX",
            org.repo_count
        ))
    })?;
    let _ = writeln!(out, "schema = \"org\"");
    let _ = writeln!(out, "schema_version = {SNAPSHOT_SCHEMA_VERSION}");
    let _ = writeln!(out, "org = {}", fmt_toml_str(&org.org));
    let _ = writeln!(out, "updated_at = \"{}\"", org.updated_at);
    let _ = writeln!(out, "repo_count = {repo_count}");
    out.push('\n');

    write_daily_points_toml(out, "stars", &org.stars)?;
    out.push('\n');

    if org.countries.is_empty() {
        let _ = writeln!(out, "countries = []");
    } else {
        let _ = writeln!(out, "countries = [");
        for c in &org.countries {
            let cnt = check_toml_u64("countries.count", c.count)?;
            let _ = writeln!(out, "  {{ code = \"{}\", count = {cnt} }},", c.code);
        }
        let _ = writeln!(out, "]");
    }

    if !org.user_locations.is_empty() {
        out.push('\n');
        let _ = writeln!(out, "[user_locations]");
        for (login, loc) in &org.user_locations {
            let _ = writeln!(
                out,
                "{} = {}",
                fmt_toml_key(login),
                fmt_toml_str(loc.as_deref().unwrap_or(""))
            );
        }
    }

    Ok(())
}

fn write_file_atomic(path: &Path, content: &[u8]) -> Result<()> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("snapshot");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(content)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(Error::io(&tmp_path, err));
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(Error::io(path, err));
    }
    Ok(())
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
        packages: vec![
            "fy-refine".to_string(),
            "fy-refine-core".to_string(),
            "fy-refine-macro".to_string(),
        ],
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
