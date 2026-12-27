//! Dark/light color palettes (amber gold primary + `crates.io` forest green secondary, with custom color overrides) and EN / zh-CN UI copy tables.

use crate::config::{ColorOverrides, Lang, Theme};

/// Complete visual color palette for charts.
#[derive(Debug, Clone)]
pub struct Palette {
    /// Main card background color.
    pub bg: String,
    /// Secondary panel / progress bar track background color.
    pub panel: String,
    /// Outer border, divider, and subtle badge stroke color.
    pub border: String,
    /// Primary title and foreground text color.
    pub fg: String,
    /// Axis tick and secondary annotation color.
    pub sub: String,
    /// Horizontal dashed gridline color.
    pub grid: String,
    /// Primary star curve and milestone stroke/text color.
    pub star_primary: String,
    /// Milestone pill background color.
    pub star_pill_bg: String,
    /// Star badge right-segment background color.
    pub star_badge_bg: String,
    /// Secondary curve, right-axis tick, and release pill stroke/text color.
    pub sec_primary: String,
    /// Header release pill background color.
    pub sec_pill_bg: String,
    /// Secondary metric badge right-segment background color.
    pub sec_badge_bg: String,
    /// Release count badge right-segment background color.
    pub rel_badge_bg: String,
    /// Left-segment background color for all badges.
    pub badge_left_bg: String,
    /// Left-segment text color for all badges.
    pub badge_left_fg: String,
    /// Top gradient opacity for the step area fill.
    pub area_top_opacity: &'static str,
    /// Organization heatmap tier 0 color: base neutral.
    pub map_base: String,
    /// Organization heatmap tier 1 color: medium heat.
    pub map_mid: String,
    /// Organization heatmap tier 2 color: high heat.
    pub map_high: String,
    /// Organization heatmap tier 3 color: peak heat.
    pub map_peak: String,
    /// Map region stroke color.
    pub map_stroke: String,
    /// Hotspot pulse node color.
    pub map_node: String,
}

impl Palette {
    /// Builds a complete palette for the given theme and optional brand color overrides.
    #[must_use]
    pub fn for_theme(theme: Theme, overrides: &ColorOverrides) -> Self {
        match theme {
            Theme::Dark => {
                let star_primary = overrides
                    .dark_primary
                    .as_ref()
                    .map_or_else(|| "#f59e0b".to_string(), |c| c.as_inner().clone());
                let star_badge_bg = overrides
                    .dark_primary
                    .as_ref()
                    .map_or_else(|| "#b45309".to_string(), |c| c.as_inner().clone());
                let sec_primary = overrides
                    .dark_secondary
                    .as_ref()
                    .map_or_else(|| "#3fb950".to_string(), |c| c.as_inner().clone());
                let sec_badge_bg = overrides
                    .dark_secondary
                    .as_ref()
                    .map_or_else(|| "#238636".to_string(), |c| c.as_inner().clone());
                Self {
                    bg: "#0d1117".to_string(),
                    panel: "#161b22".to_string(),
                    border: "#30363d".to_string(),
                    fg: "#e6edf3".to_string(),
                    sub: "#8b949e".to_string(),
                    grid: "#21262d".to_string(),
                    map_peak: star_primary.clone(),
                    star_primary,
                    star_pill_bg: "#272011".to_string(),
                    star_badge_bg,
                    sec_primary,
                    sec_pill_bg: "#102618".to_string(),
                    sec_badge_bg,
                    rel_badge_bg: "#30363d".to_string(),
                    badge_left_bg: "#21262d".to_string(),
                    badge_left_fg: "#e6edf3".to_string(),
                    area_top_opacity: "0.32",
                    map_base: "#21262d".to_string(),
                    map_mid: "#523d15".to_string(),
                    map_high: "#a36b11".to_string(),
                    map_stroke: "#0d1117".to_string(),
                    map_node: "#fde047".to_string(),
                }
            }
            Theme::Light => {
                let star_primary = overrides
                    .light_primary
                    .as_ref()
                    .map_or_else(|| "#d97706".to_string(), |c| c.as_inner().clone());
                let star_badge_bg = overrides
                    .light_primary
                    .as_ref()
                    .map_or_else(|| "#d97706".to_string(), |c| c.as_inner().clone());
                let sec_primary = overrides
                    .light_secondary
                    .as_ref()
                    .map_or_else(|| "#2e7d32".to_string(), |c| c.as_inner().clone());
                let sec_badge_bg = overrides
                    .light_secondary
                    .as_ref()
                    .map_or_else(|| "#2e7d32".to_string(), |c| c.as_inner().clone());
                Self {
                    bg: "#ffffff".to_string(),
                    panel: "#f6f8fa".to_string(),
                    border: "#d0d7de".to_string(),
                    fg: "#1f2328".to_string(),
                    sub: "#57606a".to_string(),
                    grid: "#eaeef2".to_string(),
                    map_peak: star_primary.clone(),
                    star_primary,
                    star_pill_bg: "#fef3c7".to_string(),
                    star_badge_bg,
                    sec_primary,
                    sec_pill_bg: "#e6f4ea".to_string(),
                    sec_badge_bg,
                    rel_badge_bg: "#57606a".to_string(),
                    badge_left_bg: "#eaeef2".to_string(),
                    badge_left_fg: "#24292f".to_string(),
                    area_top_opacity: "0.24",
                    map_base: "#e5e7eb".to_string(),
                    map_mid: "#fde68a".to_string(),
                    map_high: "#f59e0b".to_string(),
                    map_stroke: "#ffffff".to_string(),
                    map_node: "#b45309".to_string(),
                }
            }
        }
    }
}

/// Localized chart copy strings (natural user-facing labels without internal technical jargon).
#[derive(Debug, Clone, Copy)]
pub struct CopyText {
    /// Left-segment label for the star badge.
    pub badge_stars: &'static str,
    /// Left-segment label for the release badge.
    pub badge_releases: &'static str,
    /// Star label prefix in line legends.
    pub legend_stars: &'static str,
    /// Release unit label in line legends.
    pub legend_releases_unit: &'static str,
    /// Organization overview header subtitle suffix.
    pub org_title_suffix: &'static str,
    /// Organization left-panel title.
    pub org_left_title: &'static str,
    /// Organization right-panel title.
    pub org_right_title: &'static str,
    /// Organization repository count unit.
    pub org_repos_unit: &'static str,
    /// Organization covered regions unit.
    pub org_regions_unit: &'static str,
    /// Footer label for remaining aggregated regions.
    pub org_other_label: &'static str,
    /// Fallback message when no public location data is available.
    pub org_no_geo: &'static str,
    /// Bottom-right auto-update caption.
    pub org_updated: &'static str,
}

impl CopyText {
    /// Returns the localized copy table for `lang`.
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
