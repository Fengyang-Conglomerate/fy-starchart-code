//! Linear Nice Numbers tick algorithm, compact number formatting, and dual-axis grid alignment.
//!
//! # Examples
//!
//! ```
//! use fy_starchart::layout::nice::{LinearAxis, fmt_commas, fmt_num};
//!
//! let axis = LinearAxis::nice(1_420, 4);
//! assert_eq!(axis.ticks.len(), 5);
//! assert!(axis.max >= 1_420.0 * 1.14);
//! assert_eq!(fmt_num(84_200.0), "84.2k");
//! assert_eq!(fmt_num(999_960.0), "1M");
//! assert_eq!(fmt_num(1_500_000_000.0), "1.5B");
//! assert_eq!(fmt_commas(5_120), "5,120");
//! ```

/// Computed linear axis ticks with a fixed interval count so left and right gridlines align pixel-for-pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearAxis {
    /// Upper axis bound (`step * intervals`).
    pub max: f64,
    /// Step size per grid interval.
    pub step: f64,
    /// All tick values from `0` to `max` (length `intervals + 1`).
    pub ticks: Vec<f64>,
}

impl LinearAxis {
    /// Computes a fixed-interval linear axis using Nice Numbers.
    ///
    /// Reserves `14%` headroom above `max_val` (at least `intervals`) so curve endpoints and milestone pills never crowd the top border;
    /// skips the `2.5` factor when `mag == 1.0` (using `[1, 2, 5, 10]`) to avoid fractional-step rounding skew on small integer count axes.
    #[must_use]
    pub fn nice(max_val: u64, intervals: usize) -> Self {
        let intervals = intervals.max(1);
        let padded = ((max_val as f64) * 1.14).max(intervals as f64);
        let raw_step = padded / (intervals as f64);
        let exp = raw_step.log10().floor();
        let mag = 10.0_f64.powf(exp);
        let norm = raw_step / mag;

        let candidates: &[f64] = if (mag - 1.0).abs() < 1e-9 {
            &[1.0_f64, 2.0, 5.0, 10.0]
        } else {
            &[1.0_f64, 2.0, 2.5, 5.0, 10.0]
        };
        let nice_norm = candidates
            .iter()
            .copied()
            .find(|&q| q >= norm - 1e-9)
            .unwrap_or(10.0);

        let step = nice_norm * mag;
        let max = step * (intervals as f64);
        let ticks = (0..=intervals)
            .map(|i| ((step * (i as f64)) * 1e6).round() / 1e6)
            .collect();

        Self { max, step, ticks }
    }

    /// Maps a data value to a plot Y pixel coordinate (`y0` at top, `y0 + plot_h` at bottom).
    #[must_use]
    pub fn map_y(&self, value: f64, y0: f64, plot_h: f64) -> f64 {
        if !self.max.is_finite() || self.max <= 0.0 || !value.is_finite() {
            return y0 + plot_h;
        }
        let ratio = (value / self.max).clamp(0.0, 1.0);
        y0 + plot_h - ratio * plot_h
    }
}

/// Formats a number compactly with rounding-carry boundaries across `k` / `M` / `B` tiers (up to 1 decimal place without trailing `.0`).
#[must_use]
pub fn fmt_num(n: f64) -> String {
    if !n.is_finite() {
        return "0".to_string();
    }
    let abs = n.abs();
    if abs >= 999_950_000.0 {
        fmt_scaled(n / 1_000_000_000.0, 'B')
    } else if abs >= 999_950.0 {
        fmt_scaled(n / 1_000_000.0, 'M')
    } else if abs >= 999.5 {
        fmt_scaled(n / 1_000.0, 'k')
    } else {
        let rounded = n.round() as i64;
        format!("{rounded}")
    }
}

/// Formats an integer with comma thousands separators (e.g., `5,120`) for organization header KPI chips.
#[must_use]
pub fn fmt_commas(n: u64) -> String {
    let digits = n.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn fmt_scaled(scaled: f64, suffix: char) -> String {
    let rounded = (scaled * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < 1e-6 {
        let int_val = rounded.round() as i64;
        format!("{int_val}{suffix}")
    } else {
        format!("{rounded:.1}{suffix}")
    }
}
