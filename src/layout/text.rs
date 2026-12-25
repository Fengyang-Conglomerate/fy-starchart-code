//! Deterministic monospace text-width estimation, XML escaping, and two-segment pill-badge
//! geometry.

/// Global monospace font stack used across all rendered SVGs.
pub const MONO_FONT_STACK: &str = "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'PingFang SC', 'Microsoft YaHei', monospace";

/// Estimate monospace text width: ASCII characters at `0.60 * font_size`, wide CJK characters
/// (`> 0x2E80`) and `★` at `1.00 * font_size`.
#[must_use]
pub fn estimate_text_width(text: &str, font_size: f64) -> f64 {
    let mut width = 0.0_f64;
    for ch in text.chars() {
        if (ch as u32) > 0x2E80 || ch == '★' {
            width += font_size;
        } else {
            width += font_size * 0.60;
        }
    }
    width
}

/// Escape XML/SVG special characters so repository names and labels cannot break SVG markup.
#[must_use]
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Exact geometry and optical alignment metrics for a two-segment pill badge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PillBadgeMetrics {
    /// Left segment width (including icon, label text, and center seam padding).
    pub left_w: f64,
    /// Right segment width (including center seam padding, value text, and rounded-cap optical
    /// padding).
    pub right_w: f64,
    /// Total badge width (`left_w + right_w`).
    pub total_w: f64,
    /// Horizontal offset of the left label slot from the badge's left edge.
    pub text_start: f64,
}

impl PillBadgeMetrics {
    /// Fixed badge height (`22px`).
    pub const HEIGHT: f64 = 22.0;
    /// Badge corner radius (`11px`).
    pub const RADIUS: f64 = 11.0;

    /// Measure a two-segment pill badge using fixed `12px` typography and optical padding.
    #[must_use]
    pub fn measure(label: &str, value: &str, has_icon: bool) -> Self {
        let label_w = estimate_text_width(label, 12.0);
        let val_w = estimate_text_width(value, 12.0);
        let text_start = if has_icon { 23.0 } else { 9.0 };
        let seam_pad = 7.0;
        let left_w = (text_start + label_w + seam_pad).ceil();
        let right_w = (7.0 + val_w + 9.0).ceil();
        Self {
            left_w,
            right_w,
            total_w: left_w + right_w,
            text_start,
        }
    }

    /// Return the horizontal center anchor for the left label segment given left edge `x`.
    #[must_use]
    pub fn label_center_x(self, x: f64) -> f64 {
        x + self.text_start + (self.left_w - self.text_start - 7.0) / 2.0
    }

    /// Return the optical horizontal center anchor for the right value segment (`-1px` offsets
    /// visual weight of the right cap).
    #[must_use]
    pub fn value_center_x(self, x: f64) -> f64 {
        x + self.left_w + self.right_w / 2.0 - 1.0
    }
}

/// Return whether the header title and right-side metric cluster fit on a single row within
/// `canvas_w`.
#[must_use]
pub fn fits_single_row_header(title: &str, cluster_w: f64, canvas_w: f64) -> bool {
    let title_w = estimate_text_width(title, 13.5) * 1.02;
    (24.0 + title_w + 18.0 + cluster_w + 24.0) <= canvas_w
}
