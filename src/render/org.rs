//! Organization dual-panel board SVG renderer (fixed `740 x 320`): top KPI pills, left cumulative star step-area with milestones, and right offline vector world heatmap with top country share bars.

use std::fmt::Write as _;

use crate::config::{Lang, Theme};
use crate::geo::world_map::{HeatTier, WORLD_SHAPES, compute_region_heat};
use crate::layout::milestone::place_milestones;
use crate::layout::nice::{LinearAxis, fmt_commas, fmt_num};
use crate::layout::text::{MONO_FONT_STACK, escape_xml, estimate_text_width};
use crate::model::{DailyPoint, OrgHistory};
use crate::render::RenderOptions;
use crate::render::css::org_animation_style;
use crate::render::repo::{build_step_path, compute_date_bounds, map_series_to_points};
use crate::render::theme::{CopyText, Palette};

/// Organization dual-panel board width.
pub const ORG_CANVAS_W: f64 = 740.0;
/// Organization dual-panel board height.
pub const ORG_CANVAS_H: f64 = 320.0;

const LEFT_X0: f64 = 54.0;
const LEFT_Y0: f64 = 94.0;
const LEFT_PLOT_W: f64 = 276.0;
const LEFT_PLOT_H: f64 = 164.0;

/// Renders an organization dual-panel board SVG string.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn render_org_svg(
    history: &OrgHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    let pal = Palette::for_theme(theme, &options.colors);
    let copy = CopyText::for_lang(lang);
    let uid = format!("org-{}-{}", theme.file_slug(), lang.file_slug());

    let stars: Vec<DailyPoint> = if history.stars.is_empty() {
        vec![DailyPoint {
            date: history.updated_at,
            value: 0,
        }]
    } else {
        history.stars.clone()
    };

    let total_stars = stars.last().map_or(0, |p| p.value);
    let (min_date, max_date) = compute_date_bounds(&stars, None);
    let axis = LinearAxis::nice(total_stars, 4);
    let pts = map_series_to_points(
        &stars,
        min_date,
        max_date,
        LEFT_X0,
        LEFT_PLOT_W,
        LEFT_Y0,
        LEFT_PLOT_H,
        &axis,
    );
    let (step_d, path_len) = build_step_path(&pts);
    let dash_len = (path_len * 1.10).ceil().max(120.0);
    let first_x = pts.first().map_or(LEFT_X0, |p| p.0);
    let last_pt = pts
        .last()
        .copied()
        .unwrap_or((LEFT_X0 + LEFT_PLOT_W, LEFT_Y0 + LEFT_PLOT_H, 0));
    let area_d = format!(
        "{step_d} L {:.1} {:.1} L {:.1} {:.1} Z",
        last_pt.0,
        LEFT_Y0 + LEFT_PLOT_H,
        first_x,
        LEFT_Y0 + LEFT_PLOT_H
    );
    let milestones = place_milestones(&pts, LEFT_X0, LEFT_Y0, LEFT_PLOT_W, LEFT_PLOT_H);

    // Lay out the three top KPI pills dynamically from right to left to prevent CJK or large-number overflow
    let kpi_stars = format!("★ {}", fmt_commas(total_stars));
    let kpi_repos = format!("{} {}", history.repo_count, copy.org_repos_unit);
    let kpi_regions = format!("{} {}", history.region_count(), copy.org_regions_unit);

    let w_regions = (estimate_text_width(&kpi_regions, 12.0) + 18.0)
        .ceil()
        .max(82.0);
    let w_repos = (estimate_text_width(&kpi_repos, 12.0) + 18.0)
        .ceil()
        .max(82.0);
    let w_stars = (estimate_text_width(&kpi_stars, 12.0) + 18.0)
        .ceil()
        .max(84.0);
    let gap = 8.0;
    let x_regions = ORG_CANVAS_W - 20.0 - w_regions;
    let x_repos = x_regions - gap - w_repos;
    let x_stars = x_repos - gap - w_stars;

    let title_full = format!("{} · {}", history.org, copy.org_title_suffix);
    let max_title_w = (x_stars - 22.0 - 12.0).max(160.0);
    let title_text = if estimate_text_width(&title_full, 14.0) <= max_title_w {
        title_full
    } else {
        history.org.clone()
    };

    let mut svg = String::with_capacity(8192);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {ORG_CANVAS_W:.0} {ORG_CANVAS_H:.0}" width="{ORG_CANVAS_W:.0}" height="{ORG_CANVAS_H:.0}" font-family="{MONO_FONT_STACK}" role="img" aria-label="{}">"#,
        escape_xml(&title_text)
    );
    svg.push_str(org_animation_style(options.no_animate));
    let _ = write!(
        svg,
        r#"<defs><linearGradient id="fy-og-{uid}" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="{}" stop-opacity="{}"/><stop offset="100%" stop-color="{}" stop-opacity="0.02"/></linearGradient></defs>"#,
        pal.star_primary, pal.area_top_opacity, pal.star_primary
    );
    let _ = write!(
        svg,
        r#"<rect width="{ORG_CANVAS_W:.0}" height="{ORG_CANVAS_H:.0}" rx="12" fill="{}" stroke="{}" stroke-width="1"/>"#,
        pal.bg, pal.border
    );

    // Top header title and three KPI pills
    let _ = write!(
        svg,
        r#"<text x="22" y="34" fill="{}" font-size="14" font-weight="700">{}</text>"#,
        pal.fg,
        escape_xml(&title_text)
    );
    for (idx, (x, w, text, color, weight)) in [
        (
            x_stars,
            w_stars,
            &kpi_stars,
            pal.star_primary.as_str(),
            "700",
        ),
        (x_repos, w_repos, &kpi_repos, pal.fg.as_str(), "500"),
        (x_regions, w_regions, &kpi_regions, pal.fg.as_str(), "500"),
    ]
    .into_iter()
    .enumerate()
    {
        let delay = 0.20 + (idx as f64) * 0.12;
        let pop_attr = if options.no_animate {
            String::new()
        } else {
            format!(r#" class="fy-pop" style="--delay:{delay:.2}s""#)
        };
        let _ = write!(
            svg,
            r#"<g{pop_attr}><rect x="{x:.1}" y="16" width="{w:.1}" height="26" rx="7" fill="{}" stroke="{}"/><text x="{:.1}" y="33" text-anchor="middle" fill="{color}" font-size="12" font-weight="{weight}">{}</text></g>"#,
            pal.panel,
            pal.border,
            x + w / 2.0,
            escape_xml(text)
        );
    }
    let _ = write!(
        svg,
        r#"<line x1="20" y1="54" x2="720" y2="54" stroke="{}"/>"#,
        pal.border
    );

    // Left panel: cumulative organization stars step-area chart
    let _ = write!(
        svg,
        r#"<text x="22" y="76" fill="{}" font-size="12" font-weight="600">{}</text>"#,
        pal.sub, copy.org_left_title
    );
    for (idx, &tick_val) in axis.ticks.iter().enumerate() {
        let y = axis.map_y(tick_val, LEFT_Y0, LEFT_PLOT_H);
        let dash = if idx == 0 {
            ""
        } else {
            r#" stroke-dasharray="3 4""#
        };
        let _ = write!(
            svg,
            r#"<line x1="{LEFT_X0:.0}" y1="{y:.1}" x2="{:.0}" y2="{y:.1}" stroke="{}"{dash} opacity="0.65"/><text x="{:.0}" y="{:.1}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
            LEFT_X0 + LEFT_PLOT_W,
            pal.border,
            LEFT_X0 - 8.0,
            y + 4.0,
            pal.sub,
            fmt_num(tick_val)
        );
    }

    let area_attr = if options.no_animate {
        ""
    } else {
        r#" class="fy-fade" style="--delay:0.5s""#
    };
    let line_attr = if options.no_animate {
        String::new()
    } else {
        format!(r#" class="fy-draw" style="--dash-len:{dash_len:.0};--delay:0.05s""#)
    };
    let _ = write!(
        svg,
        r#"<path d="{area_d}" fill="url(#fy-og-{uid})"{area_attr}/><path d="{step_d}" fill="none" stroke="{}" stroke-width="2.5"{line_attr}/>"#,
        pal.star_primary
    );

    // Left-panel milestone callout pills
    for (idx, m) in milestones.iter().enumerate() {
        let delay = 0.85 + (idx as f64) * 0.22;
        let cx = m.bx + m.width / 2.0;
        let line_y2 = if m.by > m.y { m.by } else { m.by + m.height };
        let pop_attr = if options.no_animate {
            String::new()
        } else {
            format!(r#" class="fy-pop" style="--delay:{delay:.2}s""#)
        };
        let _ = write!(
            svg,
            r#"<g{pop_attr}><line x1="{:.1}" y1="{:.1}" x2="{cx:.1}" y2="{line_y2:.1}" stroke="{}" stroke-dasharray="2 2"/><circle cx="{:.1}" cy="{:.1}" r="4.2" fill="{}" stroke="{}" stroke-width="2.2"/><rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.0}" rx="10" fill="{}" stroke="{}"/><text x="{cx:.1}" y="{:.1}" text-anchor="middle" fill="{}" font-size="12" font-weight="600">{}</text></g>"#,
            m.x,
            m.y,
            pal.star_primary,
            m.x,
            m.y,
            pal.bg,
            pal.star_primary,
            m.bx,
            m.by,
            m.width,
            m.height,
            pal.star_pill_bg,
            pal.star_primary,
            m.by + 14.0,
            pal.star_primary,
            escape_xml(&m.label)
        );
    }

    if !options.no_animate {
        let _ = write!(
            svg,
            r#"<circle cx="{:.1}" cy="{:.1}" r="6" fill="{}" class="fy-pulse" style="--delay:1.4s"/>"#,
            last_pt.0, last_pt.1, pal.star_primary
        );
    }
    let _ = write!(
        svg,
        r#"<circle cx="{:.1}" cy="{:.1}" r="4" fill="{}"/>"#,
        last_pt.0, last_pt.1, pal.star_primary
    );

    // Left-panel bottom X-axis date labels
    let center_date = min_date.add_days(max_date.days_since(min_date) / 2);
    let _ = write!(
        svg,
        r#"<text x="{LEFT_X0:.0}" y="284" fill="{}" font-size="12">{}</text>"#,
        pal.sub,
        min_date.format_ym()
    );
    if max_date.days_since(min_date) >= 45 {
        let _ = write!(
            svg,
            r#"<text x="{:.0}" y="284" text-anchor="middle" fill="{}" font-size="12">{}</text>"#,
            LEFT_X0 + LEFT_PLOT_W / 2.0,
            pal.sub,
            center_date.format_ym()
        );
    }
    if max_date != min_date {
        let _ = write!(
            svg,
            r#"<text x="{:.0}" y="284" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
            LEFT_X0 + LEFT_PLOT_W,
            pal.sub,
            max_date.format_ym()
        );
    }

    // Center vertical divider
    let _ = write!(
        svg,
        r#"<line x1="354" y1="64" x2="354" y2="300" stroke="{}"/>"#,
        pal.border
    );

    // Right panel: offline vector world heatmap (staged fade-in from Base -> Mid -> High -> Peak)
    let _ = write!(
        svg,
        r#"<text x="372" y="76" fill="{}" font-size="12" font-weight="600">{}</text>"#,
        pal.sub, copy.org_right_title
    );

    let region_heat = compute_region_heat(&history.countries);
    svg.push_str(r#"<g transform="translate(376, 84) scale(1.16)">"#);

    for (tier, delay, fill) in [
        (HeatTier::Base, 0.35_f64, pal.map_base.as_str()),
        (HeatTier::Mid, 0.55, pal.map_mid.as_str()),
        (HeatTier::High, 0.80, pal.map_high.as_str()),
        (HeatTier::Peak, 1.05, pal.map_peak.as_str()),
    ] {
        let cls_attr = if options.no_animate {
            String::new()
        } else {
            format!(r#" class="fy-map" style="--delay:{delay:.2}s""#)
        };
        let mut group_paths = String::new();
        for shape in WORLD_SHAPES {
            if region_heat
                .tiers
                .get(&shape.region)
                .copied()
                .unwrap_or(HeatTier::Base)
                == tier
            {
                let _ = write!(
                    group_paths,
                    r#"<path d="{}" fill="{fill}" stroke="{}" stroke-width="{:.1}"/>"#,
                    shape.path, pal.map_stroke, shape.stroke_width
                );
            }
        }
        if !group_paths.is_empty() {
            let _ = write!(svg, "<g{cls_attr}>{group_paths}</g>");
        }
    }

    // Subtle pulsing ripples on the top-3 hotspots
    for (idx, spot) in region_heat.hotspots.iter().enumerate() {
        let (hx, hy) = (spot.cx, spot.cy);
        let pulse_r = 6.0 - (idx as f64) * 0.5;
        let dot_r = 2.6 - (idx as f64) * 0.25;
        let pulse_delay = 1.3 + (idx as f64) * 0.3;
        if !options.no_animate {
            let _ = write!(
                svg,
                r#"<circle cx="{hx:.1}" cy="{hy:.1}" r="{pulse_r:.1}" fill="{}" class="fy-pulse" style="--delay:{pulse_delay:.1}s"/>"#,
                pal.map_node
            );
        }
        let dot_attr = if options.no_animate {
            ""
        } else {
            r#" class="fy-fade" style="--delay:1.1s""#
        };
        let _ = write!(
            svg,
            r#"<circle cx="{hx:.1}" cy="{hy:.1}" r="{dot_r:.2}" fill="{}"{dot_attr}/>"#,
            pal.map_node
        );
    }
    svg.push_str("</g>");

    // Bottom top-country share bars and summary row
    let total_located: u64 = history.countries.iter().map(|c| c.count).sum();
    if total_located > 0 {
        let top_max = history.countries[0].count.max(1) as f64;
        for (slot, stat) in history.countries.iter().take(2).enumerate() {
            let pct = ((stat.count as f64) * 100.0 / (total_located as f64)).round() as u64;
            let base_x = if slot == 0 { 372.0 } else { 538.0 };
            let bar_x = base_x + 58.0;
            let bar_max_w = 92.0;
            // Scale proportionally to the top share while keeping a readable minimum bar length
            let bar_w = ((stat.count as f64 / top_max) * 76.0).clamp(10.0, bar_max_w);
            let opacity = if slot == 0 { "1" } else { "0.82" };
            let delay = if slot == 0 { "0.85s" } else { "1.0s" };
            let bar_attr = if options.no_animate {
                String::new()
            } else {
                format!(r#" class="fy-bar" style="--delay:{delay}""#)
            };
            let _ = write!(
                svg,
                r#"<text x="{base_x:.0}" y="274" fill="{}" font-size="12">{} {pct}%</text><rect x="{bar_x:.0}" y="265" width="{bar_max_w:.0}" height="8" rx="4" fill="{}"/><rect x="{bar_x:.0}" y="265" width="{bar_w:.1}" height="8" rx="4" fill="{}" opacity="{opacity}"{bar_attr}/>"#,
                pal.fg,
                escape_xml(&stat.code),
                pal.panel,
                pal.star_primary
            );
        }

        // Ranks 3..=5 + Other summary row (adapts item count to leave >= 14px breathing room before the right-aligned update label)
        let updated_w = estimate_text_width(copy.org_updated, 12.0);
        let max_summary_w = (716.0 - updated_w - 14.0 - 372.0).max(80.0);
        let mut chosen_summary = String::new();
        for take_extra in (0..=3).rev() {
            let mut parts: Vec<String> = Vec::new();
            let mut shown_count: u64 = history.countries.iter().take(2).map(|c| c.count).sum();
            for stat in history.countries.iter().skip(2).take(take_extra) {
                let pct = ((stat.count as f64) * 100.0 / (total_located as f64)).round() as u64;
                shown_count += stat.count;
                parts.push(format!("{} {pct}%", stat.code));
            }
            let rest = total_located.saturating_sub(shown_count);
            if rest > 0 {
                let rest_pct = ((rest as f64) * 100.0 / (total_located as f64)).round() as u64;
                parts.push(format!("{} {rest_pct}%", copy.org_other_label));
            }
            let candidate = parts.join(" · ");
            if estimate_text_width(&candidate, 12.0) <= max_summary_w || take_extra == 0 {
                chosen_summary = candidate;
                break;
            }
        }
        if !chosen_summary.is_empty() {
            let _ = write!(
                svg,
                r#"<text x="372" y="298" fill="{}" font-size="12">{}</text>"#,
                pal.sub,
                escape_xml(&chosen_summary)
            );
        }
    } else {
        let _ = write!(
            svg,
            r#"<text x="372" y="276" fill="{}" font-size="12">{}</text>"#,
            pal.sub, copy.org_no_geo
        );
    }

    let _ = write!(
        svg,
        r#"<text x="716" y="298" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
        pal.sub, copy.org_updated
    );
    svg.push_str("</svg>\n");
    svg
}
