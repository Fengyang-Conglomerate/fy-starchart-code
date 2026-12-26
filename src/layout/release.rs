//! Multi-release three-tier `SemVer` funnel, growth-inflection weighting, and greedy NMS overlap
//! avoidance.

use crate::date::NaiveDate;
use crate::layout::text::estimate_text_width;
use crate::model::{DailyPoint, ReleaseEvent};

/// Structured version number parsed via loose `SemVer` rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemVer {
    /// Major version.
    pub major: u64,
    /// Minor version.
    pub minor: u64,
    /// Patch version.
    pub patch: u64,
    /// Whether a prerelease suffix is present (e.g., `-alpha`, `-beta`, `-rc.1`).
    pub prerelease: bool,
}

impl SemVer {
    /// Loosely parse common version tags (optional `v`/`V` prefix, `MAJOR.MINOR` or
    /// `MAJOR.MINOR.PATCH`, optional prerelease/build metadata).
    #[must_use]
    pub fn parse_loose(tag: &str) -> Option<Self> {
        let trimmed = tag.trim();
        let stripped = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);

        // Strip build metadata (+...)
        let no_build = stripped.split('+').next().unwrap_or(stripped);
        let (core, has_pre) = match no_build.split_once('-') {
            Some((c, _)) => (c, true),
            None => (no_build, false),
        };

        let mut parts = core.split('.');
        let major: u64 = parts.next()?.parse().ok()?;
        let minor: u64 = parts.next()?.parse().ok()?;
        let patch: u64 = match parts.next() {
            Some(p) => p.parse().ok()?,
            None => 0,
        };
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease: has_pre,
        })
    }
}

/// A release tag selected for placement in the top release track.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedRelease {
    /// Original Git release tag.
    pub tag: String,
    /// Compact display label for the top track (e.g., `v0.1`, `v1.0`, `v0.2.1`).
    pub label: String,
    /// Release publication date.
    pub date: NaiveDate,
    /// Center X pixel coordinate of the pill box (clamped inside the plot bounds to prevent edge clipping).
    pub x: f64,
    /// Exact calendar X pixel coordinate on the timeline (used for the vertical dashed locator line).
    pub anchor_x: f64,
    /// Pill label width in pixels.
    pub width: f64,
    /// `SemVer` funnel tier (`1` highest, `2` medium, `3` lowest).
    pub tier: u8,
    /// Combined ranking score.
    pub score: f64,
}

/// Release selection result: top-track highlight pills plus all bottom X-axis tick positions.
#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseSelection {
    /// Non-overlapping highlight release pills sorted left to right by X coordinate.
    pub chosen: Vec<PlacedRelease>,
    /// X coordinates of every release for drawing subtle `3px` ticks along the bottom X-axis.
    pub all_ticks: Vec<f64>,
}

/// Layout geometry and threshold parameters for release selection.
#[derive(Debug, Clone, Copy)]
pub struct ReleaseLayoutParams {
    /// Start date of the X-axis.
    pub min_date: NaiveDate,
    /// End date of the X-axis.
    pub max_date: NaiveDate,
    /// Left edge of the plot area in pixels.
    pub x0: f64,
    /// Plot area width in pixels.
    pub plot_w: f64,
    /// Maximum number of highlight pills in the top release track.
    pub max_tags: usize,
    /// Minimum center-to-center spacing between adjacent top-track pills in pixels.
    pub min_dx: f64,
}

/// Select release pills via a three-tier `SemVer` funnel, 14-day growth-jump weighting, and greedy
/// NMS.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn select_releases(
    releases: &[ReleaseEvent],
    stars: &[DailyPoint],
    params: ReleaseLayoutParams,
) -> ReleaseSelection {
    let ReleaseLayoutParams {
        min_date,
        max_date,
        x0,
        plot_w,
        max_tags,
        min_dx,
    } = params;
    if releases.is_empty() {
        return ReleaseSelection {
            chosen: Vec::new(),
            all_ticks: Vec::new(),
        };
    }

    // Sort chronologically first to detect major/minor version jumps
    let mut sorted: Vec<&ReleaseEvent> = releases.iter().collect();
    sorted.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.tag.cmp(&b.tag)));

    let total_days = max_date.days_since(min_date).max(1) as f64;
    let max_stars = stars.last().map_or(1, |p| p.value.max(1)) as f64;
    let total_count = sorted.len();

    let mut all_ticks = Vec::with_capacity(total_count);
    let mut candidates = Vec::with_capacity(total_count);

    let mut prev_stable: Option<SemVer> = None;

    for (idx, rel) in sorted.iter().enumerate() {
        // Align single-day repos (min_date == max_date) to the right edge alongside the endpoint dot
        let ratio = if max_date == min_date {
            1.0
        } else {
            ((rel.date.days_since(min_date) as f64) / total_days).clamp(0.0, 1.0)
        };
        let x = x0 + ratio * plot_w;
        all_ticks.push(x);

        let is_first = idx == 0;
        let is_latest = idx + 1 == total_count;
        let parsed = SemVer::parse_loose(&rel.tag);
        let is_prerelease = rel.prerelease || parsed.is_some_and(|v| v.prerelease);

        let tier: u8 = if is_first || is_latest {
            1
        } else if is_prerelease {
            3
        } else if let Some(ver) = parsed {
            match prev_stable {
                Some(prev) if ver.major > prev.major => 1,
                Some(prev) if ver.major == prev.major && ver.minor > prev.minor => 2,
                None => 1,
                _ => 3,
            }
        } else {
            // Non-SemVer tags enter Tier 2 and compete by recency and star velocity
            2
        };

        if let Some(ver) = parsed
            && !is_prerelease
        {
            prev_stable = Some(ver);
        }

        // Weight by star growth jump within the 14-day post-release window
        let stars_at_rel = stars_on_or_before(stars, rel.date);
        let stars_after_14d = stars_on_or_before(stars, rel.date.add_days(14));
        let jump_ratio = (stars_after_14d.saturating_sub(stars_at_rel) as f64) / max_stars;

        let base_score = match tier {
            1 => 100.0,
            2 => 40.0,
            _ => 5.0,
        };
        let latest_bonus = if is_latest { 30.0 } else { 0.0 };
        let score = base_score + latest_bonus + jump_ratio * 50.0;

        let label = format_compact_label(&rel.tag, parsed);
        let width = (estimate_text_width(&label, 12.0) + 12.0).ceil().max(44.0);
        let half_w = width / 2.0;
        // Clamp boundary releases into the plot area while preserving exact calendar anchor_x
        let pill_x = if plot_w >= width {
            x.clamp(x0 + half_w, x0 + plot_w - half_w)
        } else {
            x0 + plot_w / 2.0
        };

        candidates.push((
            PlacedRelease {
                tag: rel.tag.clone(),
                label,
                date: rel.date,
                x: pill_x,
                anchor_x: x,
                width,
                tier,
                score,
            },
            is_latest,
        ));
    }

    // Sort by descending score, breaking ties deterministically by newer date then tag
    candidates.sort_by(|a, b| {
        b.0.score
            .total_cmp(&a.0.score)
            .then_with(|| b.0.date.cmp(&a.0.date))
            .then_with(|| a.0.tag.cmp(&b.0.tag))
    });

    let mut chosen: Vec<PlacedRelease> = Vec::with_capacity(max_tags);
    for (cand, is_latest) in candidates {
        if chosen.len() >= max_tags {
            break;
        }
        // Filter out Tier 3 (patch/prerelease) unless total releases <= 4 or it is the latest release
        if cand.tier == 3 && !is_latest && total_count > 4 {
            continue;
        }
        let collides = chosen.iter().any(|existing| {
            let min_gap = min_dx.max(f64::midpoint(existing.width, cand.width) + 8.0);
            (existing.x - cand.x).abs() < min_gap
        });
        if !collides {
            chosen.push(cand);
        }
    }

    chosen.sort_by(|a, b| a.x.total_cmp(&b.x));
    ReleaseSelection { chosen, all_ticks }
}

/// Format a compact top-track label: shorten `v1.0.0` to `v1.0` while keeping non-zero patch
/// numbers and prerelease suffixes distinguishable.
#[must_use]
fn format_compact_label(raw_tag: &str, parsed: Option<SemVer>) -> String {
    if let Some(v) = parsed {
        if v.prerelease {
            // Truncate overly long prerelease tags
            return truncate_tag(raw_tag, 12);
        }
        if v.patch > 0 {
            return format!("v{}.{}.{}", v.major, v.minor, v.patch);
        }
        return format!("v{}.{}", v.major, v.minor);
    }
    truncate_tag(raw_tag, 12)
}

fn truncate_tag(raw: &str, max_chars: usize) -> String {
    let mut chars = raw.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

/// Look up the latest cumulative star count on or before `target`.
fn stars_on_or_before(stars: &[DailyPoint], target: NaiveDate) -> u64 {
    match stars.binary_search_by_key(&target, |p| p.date) {
        Ok(idx) => stars[idx].value,
        Err(0) => 0,
        Err(idx) => stars[idx - 1].value,
    }
}
