//! Deterministic monospace text-width estimation, XML 1.0 safe escaping, long-title truncation, and two-segment pill-badge geometry.

/// Global monospace font stack used across all rendered SVGs.
pub const MONO_FONT_STACK: &str = "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'PingFang SC', 'Microsoft YaHei', monospace";

/// Estimate monospace text width: ASCII characters at `0.60 * font_size`, wide CJK characters
/// (`> 0x2E80`) and `★` at `1.00 * font_size`.
#[must_use]
pub fn estimate_text_width(text: &str, font_size: f64) -> f64 {
    let mut width = 0.0_f64;
    for ch in text.chars() {
        width += char_width(ch, font_size);
    }
    width
}

#[must_use]
fn char_width(ch: char, font_size: f64) -> f64 {
    if (ch as u32) > 0x2E80 || ch == '★' {
        font_size
    } else {
        font_size * 0.60
    }
}

/// Truncate overly long text with a trailing `…` to fit within `max_w` pixels at `font_size`; returns the original text unchanged if it already fits.
#[must_use]
pub fn truncate_to_width(text: &str, font_size: f64, max_w: f64) -> String {
    if estimate_text_width(text, font_size) <= max_w {
        return text.to_string();
    }
    let ellipsis_w = estimate_text_width("…", font_size);
    let budget = (max_w - ellipsis_w).max(font_size);
    let mut out = String::new();
    let mut used = 0.0_f64;
    for ch in text.chars() {
        let ch_w = char_width(ch, font_size);
        if used + ch_w > budget {
            break;
        }
        out.push(ch);
        used += ch_w;
    }
    out.push('…');
    out
}

/// Escape XML 1.0 / SVG special characters while stripping control characters and non-characters disallowed by XML 1.0.
#[must_use]
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if is_xml10_disallowed(ch) {
            continue;
        }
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

#[must_use]
const fn is_xml10_disallowed(ch: char) -> bool {
    let cp = ch as u32;
    matches!(cp, 0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0x7F | 0xFFFE | 0xFFFF)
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
