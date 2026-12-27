//! Dark/light color palettes (amber gold primary + crates.io forest green secondary, supporting brand color overrides with harmonized world-map heat scales) and EN / zh-CN copy tables.

use crate::config::{ColorOverrides, Lang, Theme};

/// Complete visual palette for rendered charts.
#[derive(Debug, Clone)]
pub struct Palette {
    /// Card primary background color.
    pub bg: String,
    /// Secondary panel / progress bar track background color.
    pub panel: String,
    /// Outer border, divider, and badge hairline stroke color.
    pub border: String,
    /// Primary title and foreground text color.
    pub fg: String,
    /// Axis ticks and secondary annotation text color.
    pub sub: String,
    /// Horizontal dashed gridline color.
    pub grid: String,
    /// Star curve and milestone stroke/text color.
    pub star_primary: String,
    /// Milestone pill background color.
    pub star_pill_bg: String,
    /// Star badge right-segment background color.
    pub star_badge_bg: String,
    /// Secondary curve, right-axis tick, and release pill text/border color.
    pub sec_primary: String,
    /// Release top-track pill background color.
    pub sec_pill_bg: String,
    /// Secondary badge right-segment background color.
    pub sec_badge_bg: String,
    /// Release count badge right-segment background color.
    pub rel_badge_bg: String,
    /// Shared badge left-segment background color.
    pub badge_left_bg: String,
    /// Shared badge left-segment text color.
    pub badge_left_fg: String,
    /// Top gradient opacity for step-area fill.
    pub area_top_opacity: &'static str,
    /// Organization map four-tier heat color: base neutral.
    pub map_base: String,
    /// Organization map four-tier heat color: medium heat.
    pub map_mid: String,
    /// Organization map four-tier heat color: high heat.
    pub map_high: String,
    /// Organization map four-tier heat color: peak heat.
    pub map_peak: String,
    /// Map region stroke color.
    pub map_stroke: String,
    /// Hotspot pulse node color.
    pub map_node: String,
}

impl Palette {
    /// Constructs a palette for the given theme and optional brand color overrides.
    ///
    /// Uses the default amber gold / forest green palette when no overrides are set; when the primary color is overridden, automatically derives a harmonious four-tier organization world-map heat scale and hotspot highlight.
    #[must_use]
    pub fn for_theme(theme: Theme, overrides: &ColorOverrides) -> Self {
        match theme {
            Theme::Dark => Self::dark(overrides),
            Theme::Light => Self::light(overrides),
        }
    }

    fn dark(overrides: &ColorOverrides) -> Self {
        let map_base = "#21262d";
        let (star_primary, star_badge_bg, star_pill_bg, map_mid, map_high, map_node) =
            if let Some(custom) = overrides.dark_primary.as_ref() {
                let hex = custom.as_inner();
                (
                    hex.clone(),
                    hex.clone(),
                    blend_hex("#0d1117", hex, 0.18),
                    blend_hex(map_base, hex, 0.30),
                    blend_hex(map_base, hex, 0.65),
                    blend_hex(hex, "#ffffff", 0.45),
                )
            } else {
                (
                    "#f59e0b".to_string(),
                    "#b45309".to_string(),
                    "#272011".to_string(),
                    "#523d15".to_string(),
                    "#a36b11".to_string(),
                    "#fde047".to_string(),
                )
            };
        let (sec_primary, sec_badge_bg, sec_pill_bg) =
            if let Some(custom) = overrides.dark_secondary.as_ref() {
                let hex = custom.as_inner();
                (hex.clone(), hex.clone(), blend_hex("#0d1117", hex, 0.18))
            } else {
                (
                    "#3fb950".to_string(),
                    "#238636".to_string(),
                    "#102618".to_string(),
                )
            };
        Self {
            bg: "#0d1117".to_string(),
            panel: "#161b22".to_string(),
            border: "#30363d".to_string(),
            fg: "#e6edf3".to_string(),
            sub: "#8b949e".to_string(),
            grid: "#21262d".to_string(),
            map_peak: star_primary.clone(),
            star_primary,
            star_pill_bg,
            star_badge_bg,
            sec_primary,
            sec_pill_bg,
            sec_badge_bg,
            rel_badge_bg: "#30363d".to_string(),
            badge_left_bg: "#21262d".to_string(),
            badge_left_fg: "#e6edf3".to_string(),
            area_top_opacity: "0.32",
            map_base: map_base.to_string(),
            map_mid,
            map_high,
            map_stroke: "#0d1117".to_string(),
            map_node,
        }
    }

    fn light(overrides: &ColorOverrides) -> Self {
        let (star_primary, star_badge_bg, star_pill_bg, map_mid, map_high, map_node) =
            if let Some(custom) = overrides.light_primary.as_ref() {
                let hex = custom.as_inner();
                (
                    hex.clone(),
                    hex.clone(),
                    blend_hex("#ffffff", hex, 0.15),
                    blend_hex("#ffffff", hex, 0.32),
                    blend_hex("#ffffff", hex, 0.68),
                    blend_hex(hex, "#000000", 0.25),
                )
            } else {
                (
                    "#d97706".to_string(),
                    "#d97706".to_string(),
                    "#fef3c7".to_string(),
                    "#fde68a".to_string(),
                    "#f59e0b".to_string(),
                    "#b45309".to_string(),
                )
            };
        let (sec_primary, sec_badge_bg, sec_pill_bg) =
            if let Some(custom) = overrides.light_secondary.as_ref() {
                let hex = custom.as_inner();
                (hex.clone(), hex.clone(), blend_hex("#ffffff", hex, 0.14))
            } else {
                (
                    "#2e7d32".to_string(),
                    "#2e7d32".to_string(),
                    "#e6f4ea".to_string(),
                )
            };
        Self {
            bg: "#ffffff".to_string(),
            panel: "#f6f8fa".to_string(),
            border: "#d0d7de".to_string(),
            fg: "#1f2328".to_string(),
            sub: "#57606a".to_string(),
            grid: "#eaeef2".to_string(),
            map_peak: star_primary.clone(),
            star_primary,
            star_pill_bg,
            star_badge_bg,
            sec_primary,
            sec_pill_bg,
            sec_badge_bg,
            rel_badge_bg: "#57606a".to_string(),
            badge_left_bg: "#eaeef2".to_string(),
            badge_left_fg: "#24292f".to_string(),
            area_top_opacity: "0.24",
            map_base: "#e5e7eb".to_string(),
            map_mid,
            map_high,
            map_stroke: "#ffffff".to_string(),
            map_node,
        }
    }
}

fn parse_rgb_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let raw = hex.strip_prefix('#')?;
    match raw.len() {
        3 => {
            let r = u8::from_str_radix(&raw[0..1], 16).ok()?;
            let g = u8::from_str_radix(&raw[1..2], 16).ok()?;
            let b = u8::from_str_radix(&raw[2..3], 16).ok()?;
            Some((r * 17, g * 17, b * 17))
        }
        6 => {
            let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
            let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
            let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
            Some((r, g, b))
        }
        _ => None,
    }
}

fn blend_hex(from: &str, to: &str, ratio: f64) -> String {
    let Some((r1, g1, b1)) = parse_rgb_hex(from) else {
        return to.to_string();
    };
    let Some((r2, g2, b2)) = parse_rgb_hex(to) else {
        return from.to_string();
    };
    let t = ratio.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| -> u8 {
        ((f64::from(a) + (f64::from(b) - f64::from(a)) * t)
            .round()
            .clamp(0.0, 255.0)) as u8
    };
    format!("#{:02x}{:02x}{:02x}", mix(r1, r2), mix(g1, g2), mix(b1, b2))
}

/// Multilingual chart copy strings (natural user-facing text only).
#[derive(Debug, Clone, Copy)]
pub struct CopyText {
    /// Left-segment label for the star badge.
    pub badge_stars: &'static str,
    /// Left-segment label for the releases badge.
    pub badge_releases: &'static str,
    /// Prefix for stars in the line legend.
    pub legend_stars: &'static str,
    /// Unit for releases in the line legend.
    pub legend_releases_unit: &'static str,
    /// Subtitle suffix for organization overview boards.
    pub org_title_suffix: &'static str,
    /// Title for the left panel of the organization board.
    pub org_left_title: &'static str,
    /// Title for the right panel of the organization board.
    pub org_right_title: &'static str,
    /// Unit for repository count on the organization board.
    pub org_repos_unit: &'static str,
    /// Unit for covered countries/regions on the organization board.
    pub org_regions_unit: &'static str,
    /// Label for remaining countries/regions in the summary footer.
    pub org_other_label: &'static str,
    /// Empty-state message when no public location data is available.
    pub org_no_geo: &'static str,
    /// Footer note for daily automatic updates.
    pub org_updated: &'static str,
}

impl CopyText {
    /// Returns the copy table for the specified language.
    #[must_use]
    pub const fn for_lang(lang: Lang) -> Self {
        match lang {
            Lang::En => Self {
                badge_stars: "stars",
                badge_releases: "releases",
                legend_stars: "Stars",
                legend_releases_unit: "releases",
                org_title_suffix: "Star Overview",
                org_left_title: "Cumulative Organization Stars",
                org_right_title: "Global Stargazers Distribution",
                org_repos_unit: "Repos",
                org_regions_unit: "Regions",
                org_other_label: "Other",
                org_no_geo: "No public location data yet",
                org_updated: "Updated daily",
            },
            Lang::ZhCn => Self {
                badge_stars: "星标",
                badge_releases: "版本",
                legend_stars: "星标",
                legend_releases_unit: "版本",
                org_title_suffix: "开源星标总览",
                org_left_title: "全组织累计 Star 阶梯增长",
                org_right_title: "全球 Stargazers 地理分布",
                org_repos_unit: "个仓库",
                org_regions_unit: "国/区",
                org_other_label: "其他",
                org_no_geo: "暂无公开地区分布",
                org_updated: "每日自动更新",
            },
        }
    }
}
