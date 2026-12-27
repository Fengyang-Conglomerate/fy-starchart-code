//! Multi-release three-tier `SemVer` funnel, growth-inflection weighting, and greedy non-maximum suppression (NMS) anti-overlap filter.

use std::cmp::Ordering;

use crate::date::NaiveDate;
use crate::layout::text::estimate_text_width;
use crate::model::{DailyPoint, ReleaseEvent, normalize_daily_series};

/// Structured version number parsed via `SemVer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemVer {
    /// Major version.
    pub major: u64,
    /// Minor version.
    pub minor: u64,
    /// Patch version.
    pub patch: u64,
    /// Whether a prerelease identifier is present (e.g., `-alpha`, `-beta`, `-rc.1`).
    pub prerelease: bool,
}

impl SemVer {
    /// Loosely parses common version tags (supporting optional `v`/`V` prefix, `MAJOR.MINOR` or `MAJOR.MINOR.PATCH`, and prerelease suffixes).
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

    /// Returns a numeric sort key for ordering same-day releases (prereleases sort before the matching final release).
    #[must_use]
    pub const fn sort_key(self) -> (u64, u64, u64, bool) {
        (self.major, self.minor, self.patch, !self.prerelease)
    }
}

/// Compares two [`ReleaseEvent`] items by release date ascending, then same-day `SemVer` order ascending, then tag name ascending.
#[must_use]
pub fn cmp_release_event(a: &ReleaseEvent, b: &ReleaseEvent) -> Ordering {
    a.date
        .cmp(&b.date)
        .then_with(
            || match (SemVer::parse_loose(&a.tag), SemVer::parse_loose(&b.tag)) {
                (Some(va), Some(vb)) => va.sort_key().cmp(&vb.sort_key()),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
        )
        .then_with(|| a.tag.cmp(&b.tag))
}

/// Sorts releases in place by date ascending and same-day `SemVer` order ascending.
pub fn sort_releases(releases: &mut [ReleaseEvent]) {
    releases.sort_by(cmp_release_event);
}

/// Selected release pill placed on the dedicated header release track.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedRelease {
    /// Original release tag name.
    pub tag: String,
    /// Compact display label shown in the header (e.g., `v0.1`, `v1.0`, `v0.2.1`).
    pub label: String,
    /// Release date.
    pub date: NaiveDate,
    /// Pill center X pixel coordinate on the canvas (clamped inside the plot bounds to prevent clipping).
    pub x: f64,
    /// Exact X pixel coordinate on the calendar timeline (used for the vertical drop guideline).
    pub anchor_x: f64,
    /// Pill width in pixels.
    pub width: f64,
    /// `SemVer` funnel tier (`1` highest, `2` medium, `3` lowest).
    pub tier: u8,
    /// Composite ranking score.
    pub score: f64,
}

/// Release filtering result: selected header pills plus all subtle anonymous bottom X-axis tick positions.
#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseSelection {
    /// Selected header release pills ordered left-to-right (guaranteed zero overlap).
    pub chosen: Vec<PlacedRelease>,
    /// X pixel positions for every historical release, rendered as `3px` micro-ticks along the X-axis baseline.
    pub all_ticks: Vec<f64>,
}

/// Geometry and threshold parameters for release selection and layout.
#[derive(Debug, Clone, Copy)]
pub struct ReleaseLayoutParams {
    /// X-axis start date.
    pub min_date: NaiveDate,
    /// X-axis end date.
    pub max_date: NaiveDate,
    /// Plot area left boundary in pixels.
    pub x0: f64,
    /// Plot area width in pixels.
    pub plot_w: f64,
    /// Maximum number of featured release pills shown in the header.
    pub max_tags: usize,
    /// Minimum center-to-center horizontal distance between adjacent header pills (pixels).
    pub min_dx: f64,
}

/// Runs the three-tier `SemVer` funnel, 14-day star-velocity inflection weighting, and greedy NMS anti-overlap selection.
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

    // Sort by release date and same-day SemVer ascending to detect major/minor jumps accurately.
    let mut sorted: Vec<&ReleaseEvent> = releases.iter().collect();
    sorted.sort_by(|a, b| cmp_release_event(a, b));

    // Normalize stars to strictly ascending unique dates so binary-search inflection and peak lookups are accurate.
    let ordered_stars = normalize_daily_series(stars);

    let total_days = max_date.days_since(min_date).max(1) as f64;
    let max_stars = ordered_stars
        .iter()
        .map(|p| p.value)
        .max()
        .unwrap_or(1)
        .max(1) as f64;
    let total_count = sorted.len();

    let mut all_ticks = Vec::with_capacity(total_count);
    let mut candidates = Vec::with_capacity(total_count);

    // Track the highest stable version monotonically so LTS backports do not trigger false major-version jumps.
    let mut max_stable: Option<SemVer> = None;

    for (idx, rel) in sorted.iter().enumerate() {
        // For single-day timelines (day-one repos), align releases to the right edge alongside the data point.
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
            match max_stable {
                Some(best) if ver.major > best.major => 1,
                Some(best) if ver.major == best.major && ver.minor > best.minor => 2,
                None => 1,
                _ => 3,
            }
        } else {
            // Classify non-SemVer tags as tier 2 so they compete by recency and growth impact.
            2
        };

        if let Some(ver) = parsed
            && !is_prerelease
            && max_stable.is_none_or(|best| ver.sort_key() > best.sort_key())
        {
            max_stable = Some(ver);
        }

        // Compute the 14-day post-release star growth spike as a scoring boost.
        let stars_at_rel = stars_on_or_before(&ordered_stars, rel.date);
        let stars_after_14d = stars_on_or_before(&ordered_stars, rel.date.add_days(14));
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
        // Clamp boundary pills (e.g., first/last day) within plot bounds while preserving exact `anchor_x` for guidelines.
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

    if max_tags == 0 {
        return ReleaseSelection {
            chosen: Vec::new(),
            all_ticks,
        };
    }

    // Sort by descending composite score, breaking ties by newer date and tag name for determinism.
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
        // Filter out tier 3 (patch/prerelease) by default unless total releases <= 4 or it is the latest release.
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

/// Formats a compact header release label: simplifies `v1.0.0` to `v1.0` while preserving non-zero patch versions and prerelease suffixes.
#[must_use]
fn format_compact_label(raw_tag: &str, parsed: Option<SemVer>) -> String {
    if let Some(v) = parsed {
        if v.prerelease {
            // Truncate overly long prerelease tags.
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

/// Looks up the latest cumulative star count on or before `target`.
fn stars_on_or_before(stars: &[DailyPoint], target: NaiveDate) -> u64 {
    match stars.binary_search_by_key(&target, |p| p.date) {
        Ok(idx) => stars[idx].value,
        Err(0) => 0,
        Err(idx) => stars[idx - 1].value,
    }
}
