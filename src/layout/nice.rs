//! Linear Nice Numbers tick generation, compact number formatting, and dual-axis grid alignment.

/// Computed linear axis scale with a fixed interval count so left and right gridlines align
/// pixel-for-pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearAxis {
    /// Axis upper bound (equal to `step * intervals`).
    pub max: f64,
    /// Step size per grid interval.
    pub step: f64,
    /// All tick values from `0` to `max` (length `intervals + 1`).
    pub ticks: Vec<f64>,
}

impl LinearAxis {
    /// Compute a fixed-interval linear axis using Nice Numbers (`Q = [1, 2, 2.5, 5, 10]`).
    ///
    /// Reserves `14%` top headroom above `max_val` (at least `intervals as f64`) so endpoints and
    /// milestone capsules do not touch the top edge.
    #[must_use]
    pub fn nice(max_val: u64, intervals: usize) -> Self {
        let intervals = intervals.max(1);
        let padded = ((max_val as f64) * 1.14).max(intervals as f64);
        let raw_step = padded / (intervals as f64);
        let exp = raw_step.log10().floor();
        let mag = 10.0_f64.powf(exp);
        let norm = raw_step / mag;

        let candidates = [1.0_f64, 2.0, 2.5, 5.0, 10.0];
        let nice_norm = candidates
            .into_iter()
            .find(|&q| q >= norm - 1e-9)
            .unwrap_or(10.0);

        let step = nice_norm * mag;
        let max = step * (intervals as f64);
        let ticks = (0..=intervals)
            .map(|i| ((step * (i as f64)) * 1e6).round() / 1e6)
            .collect();

        Self { max, step, ticks }
    }

    /// Map a data value to a plot Y pixel coordinate (top at `y0`, bottom at `y0 + plot_h`).
    #[must_use]
    pub fn map_y(&self, value: f64, y0: f64, plot_h: f64) -> f64 {
        if self.max <= 0.0 {
            return y0 + plot_h;
        }
        let ratio = (value / self.max).clamp(0.0, 1.0);
        y0 + plot_h - ratio * plot_h
    }
}

/// Format a number compactly (`M` for `>= 1_000_000`, `k` for `>= 1_000`, up to 1 decimal place
/// without trailing `.0`).
#[must_use]
pub fn fmt_num(n: f64) -> String {
    let abs = n.abs();
    if abs >= 1_000_000.0 {
        fmt_scaled(n / 1_000_000.0, 'M')
    } else if abs >= 1_000.0 {
        fmt_scaled(n / 1_000.0, 'k')
    } else {
        format!("{}", n.round() as i64)
    }
}

/// Format an integer with thousands separators (e.g., `5,120`) for organization header KPI pills.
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
        format!("{}{suffix}", rounded.round() as i64)
    } else {
        format!("{rounded:.1}{suffix}")
    }
}
