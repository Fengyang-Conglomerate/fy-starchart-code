//! Dark/light color palettes (amber-gold primary + `crates.io` forest-green secondary, with optional brand overrides) and EN / zh-CN copy tables.

use crate::config::{ColorOverrides, Lang, Theme};

/// Complete visual color palette for chart rendering.
#[derive(Debug, Clone)]
pub struct Palette {
    /// Main card background color.
    pub bg: String,
    /// Secondary panel and progress bar track background color.
    pub panel: String,
    /// Outer border, divider, and badge stroke color.
    pub border: String,
    /// Primary title and foreground text color.
    pub fg: String,
    /// Axis ticks and secondary annotation text color.
    pub sub: String,
    /// Horizontal dashed gridline color.
    pub grid: String,
    /// Primary star line and milestone stroke/text color.
    pub star_primary: String,
    /// Milestone pill background color.
    pub star_pill_bg: String,
    /// Right-half background color for the stars badge.
    pub star_badge_bg: String,
    /// Secondary series stroke, right-axis ticks, and release tag text/border color.
    pub sec_primary: String,
    /// Top-track release pill background color.
    pub sec_pill_bg: String,
    /// Right-half background color for the secondary metric badge.
    pub sec_badge_bg: String,
    /// Right-half background color for the release count badge.
    pub rel_badge_bg: String,
    /// Left-half background color for all badges.
    pub badge_left_bg: String,
    /// Left-half text color for all badges.
    pub badge_left_fg: String,
    /// Top stop opacity for the step-area gradient fill.
    pub area_top_opacity: &'static str,
    /// Organization map four-tier heat color: base neutral.
    pub map_base: String,
    /// Organization map four-tier heat color: medium heat.
    pub map_mid: String,
    /// Organization map four-tier heat color: high heat.
    pub map_high: String,
    /// Organization map four-tier heat color: peak hotspot.
    pub map_peak: String,
    /// Map region stroke color.
    pub map_stroke: String,
    /// Hotspot pulse dot color.
    pub map_node: String,
}

impl Palette {
    /// Builds the complete palette for a theme with optional brand color overrides.
    #[must_use]
    pub fn for_theme(theme: Theme, overrides: &ColorOverrides) -> Self {
        match theme {
            Theme::Dark => {
                let star_primary = overrides
                    .dark_primary
                    .clone()
                    .unwrap_or_else(|| "#f59e0b".to_string());
                let star_badge_bg = overrides
                    .dark_primary
                    .clone()
                    .unwrap_or_else(|| "#b45309".to_string());
                let sec_primary = overrides
                    .dark_secondary
                    .clone()
                    .unwrap_or_else(|| "#3fb950".to_string());
                let sec_badge_bg = overrides
                    .dark_secondary
                    .clone()
                    .unwrap_or_else(|| "#238636".to_string());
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
                    .clone()
                    .unwrap_or_else(|| "#d97706".to_string());
                let star_badge_bg = overrides
                    .light_primary
                    .clone()
                    .unwrap_or_else(|| "#d97706".to_string());
                let sec_primary = overrides
                    .light_secondary
                    .clone()
                    .unwrap_or_else(|| "#2e7d32".to_string());
                let sec_badge_bg = overrides
                    .light_secondary
                    .clone()
                    .unwrap_or_else(|| "#2e7d32".to_string());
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

/// Localized chart copy strings (natural user-facing labels only, never exposing internal algorithm terms).
#[derive(Debug, Clone, Copy)]
pub struct CopyText {
    /// Left-segment label for the stars badge.
    pub badge_stars: &'static str,
    /// Left-segment label for the releases badge.
    pub badge_releases: &'static str,
    /// Stars prefix in the minimalist line legend.
    pub legend_stars: &'static str,
    /// Releases unit in the minimalist line legend.
    pub legend_releases_unit: &'static str,
    /// Organization board title suffix.
    pub org_title_suffix: &'static str,
    /// Organization left-panel heading.
    pub org_left_title: &'static str,
    /// Organization right-panel heading.
    pub org_right_title: &'static str,
    /// Organization repository count unit.
    pub org_repos_unit: &'static str,
    /// Organization country/region count unit.
    pub org_regions_unit: &'static str,
    /// Remaining regions label in the bottom summary row.
    pub org_other_label: &'static str,
    /// Fallback notice when no public location data is available.
    pub org_no_geo: &'static str,
    /// Bottom-right automatic update annotation.
    pub org_updated: &'static str,
}

impl CopyText {
    /// Returns the copy table for the requested language.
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
