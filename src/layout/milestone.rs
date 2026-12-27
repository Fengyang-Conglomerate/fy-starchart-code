//! Automatic star milestone tier selection and four-way bounding-box (AABB) collision-avoidance solver.

use crate::layout::nice::fmt_num;
use crate::layout::text::estimate_text_width;
use crate::refined::svg_coord;

/// Geometric specification for a milestone pill placed along the star curve.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedMilestone {
    /// Milestone threshold value (e.g., `100`, `500`, `1000`).
    pub threshold: u64,
    /// Data anchor X coordinate on the curve.
    pub x: f64,
    /// Data anchor Y coordinate on the curve.
    pub y: f64,
    /// Pill top-left X coordinate.
    pub bx: f64,
    /// Pill top-left Y coordinate.
    pub by: f64,
    /// Pill width in pixels.
    pub width: f64,
    /// Pill height in pixels (fixed `20px`).
    pub height: f64,
    /// Display label (e.g., `100★`, `1k★`).
    pub label: String,
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Rect {
    fn intersects(self, other: Self) -> bool {
        !(self.x2 < other.x1 || self.x1 > other.x2 || self.y2 < other.y1 || self.y1 > other.y2)
    }
}

/// Automatically selects 3-4 milestone thresholds scaled to the current peak star count (extensible across arbitrary orders of magnitude).
#[must_use]
pub fn milestone_targets(max_stars: u64) -> Vec<u64> {
    if max_stars < 50 {
        return Vec::new();
    }
    if max_stars < 400 {
        return vec![50, 100, 150];
    }
    if max_stars < 2_500 {
        return vec![100, 500, 1_000];
    }
    if max_stars < 10_000 {
        return vec![500, 2_000, 5_000];
    }
    if max_stars < 25_000 {
        return vec![1_000, 5_000, 10_000, 15_000];
    }
    // Scale geometrically by order of magnitude for very large repos to keep 3-4 clean milestones per chart.
    let exp = (max_stars as f64).log10().floor() as u32;
    let base = 10_u64.saturating_pow(exp.saturating_sub(1));
    [1_u64, 2, 5, 10, 20, 50, 100]
        .into_iter()
        .map(|m| m.saturating_mul(base))
        .filter(|&v| v > 0 && (v as f64) <= (max_stars as f64) * 0.96)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

/// Solves collision-free milestone pill placement for curve sample points `(x, y, value)`.
///
/// Tries four candidate anchor offsets in priority order (`above -> elevated above -> upper-left -> lower-right`)
/// clamped to the safe plot area; drops a lower-priority milestone if all four positions collide.
#[must_use]
pub fn place_milestones(
    points: &[(f64, f64, u64)],
    x0: f64,
    y0: f64,
    plot_w: f64,
    plot_h: f64,
) -> Vec<PlacedMilestone> {
    let Some(max_stars) = points.iter().map(|&(_, _, v)| v).max() else {
        return Vec::new();
    };
    let targets = milestone_targets(max_stars);
    if targets.is_empty() {
        return Vec::new();
    }

    let mut placed = Vec::new();
    let mut occupied: Vec<Rect> = Vec::new();
    let height = 20.0_f64;

    // Four candidate offsets: above -> elevated above -> upper-left -> lower-right
    let offsets = [
        (0.0_f64, -32.0_f64),
        (0.0, -46.0),
        (-26.0, -28.0),
        (26.0, 24.0),
    ];

    for thr in targets {
        if (thr as f64) > (max_stars as f64) * 0.96 {
            continue;
        }
        let Some(idx) = points.iter().position(|&(_, _, v)| v >= thr) else {
            continue;
        };
        // Skip the first point if the series starts already above the threshold (e.g., missing early history) to avoid edge crowding.
        if idx == 0 {
            continue;
        }
        let (raw_x, raw_y, _) = points[idx];
        let px = *svg_coord(raw_x).as_base();
        let py = *svg_coord(raw_y).as_base();
        let label = format!("{}★", fmt_num(thr as f64));
        let width = (estimate_text_width(&label, 12.0) + 14.0).ceil().max(46.0);

        for (dx, dy) in offsets {
            let bx = *svg_coord(
                (px + dx - width / 2.0).clamp(x0 + 4.0, (x0 + plot_w - width - 4.0).max(x0 + 4.0)),
            )
            .as_base();
            let by = *svg_coord(
                (py + dy - height / 2.0)
                    .clamp(y0 + 4.0, (y0 + plot_h - height - 4.0).max(y0 + 4.0)),
            )
            .as_base();
            let candidate_box = Rect {
                x1: bx - 4.0,
                y1: by - 4.0,
                x2: bx + width + 4.0,
                y2: by + height + 4.0,
            };
            if !occupied.iter().any(|b| b.intersects(candidate_box)) {
                occupied.push(candidate_box);
                placed.push(PlacedMilestone {
                    threshold: thr,
                    x: px,
                    y: py,
                    bx,
                    by,
                    width,
                    height,
                    label,
                });
                break;
            }
        }
    }

    placed
}
