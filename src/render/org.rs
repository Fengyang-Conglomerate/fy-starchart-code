//! Dual-panel organization overview SVG renderer (fixed `740 × 320`): header KPI chips + left cumulative star step-area chart with milestones + right offline vector world heatmap and top-country share bars.

use std::fmt::Write as _;

use crate::config::{Lang, Theme};
use crate::date::NaiveDate;
use crate::geo::world_map::{HeatTier, WORLD_SHAPES, compute_region_heat};
use crate::layout::milestone::place_milestones;
use crate::layout::nice::{LinearAxis, fmt_commas, fmt_num};
use crate::layout::text::{MONO_FONT_STACK, escape_xml, estimate_text_width, truncate_to_width};
use crate::model::{CountryStat, DailyPoint, OrgHistory, normalize_daily_series};
use crate::refined::{
    NonEmptyPoints, SvgPoint, fmt_svg_coord, fmt_svg_coord_int, last_point, svg_coord,
};
use crate::render::RenderOptions;
use crate::render::css::org_animation_style;
use crate::render::repo::{
    build_step_path, compute_date_bounds, compute_x_axis_labels, map_series_to_points,
    short_target_hash,
};
use crate::render::theme::{CopyText, Palette};

/// Organization dual-panel board canvas width.
pub const ORG_CANVAS_W: f64 = 740.0;
/// Organization dual-panel board canvas height.
pub const ORG_CANVAS_H: f64 = 320.0;

const LEFT_X0: f64 = 54.0;
const LEFT_Y0: f64 = 94.0;
const LEFT_PLOT_W: f64 = 276.0;
const LEFT_PLOT_H: f64 = 164.0;

/// Renders a dual-panel organization overview SVG string.
#[must_use]
pub fn render_org_svg(
    history: &OrgHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    let pal = Palette::for_theme(theme, &options.colors);
    let copy = CopyText::for_lang(lang);
    let uid = format!(
        "org-{}-{}-{}",
        theme.file_slug(),
        lang.file_slug(),
        short_target_hash(&history.org)
    );

    // Normalize input to strictly ascending unique dates to guard against unsorted or duplicate entries
    let stars: Vec<DailyPoint> = if history.stars.is_empty() {
        vec![DailyPoint {
            date: history.updated_at,
            value: 0,
        }]
    } else {
        normalize_daily_series(&history.stars)
    };
    let Ok(stars_ref) = NonEmptyPoints::try_from_ref(&stars) else {
        return String::new();
    };

    let total_stars = last_point(stars_ref).value;
    let star_peak = stars.iter().map(|p| p.value).max().unwrap_or(0);
    let (min_date, max_date) = compute_date_bounds(stars_ref, None, &[]);
    let axis = LinearAxis::nice(star_peak, 4);
    let pts = map_series_to_points(
        stars_ref,
        min_date,
        max_date,
        LEFT_X0,
        LEFT_PLOT_W,
        LEFT_Y0,
        LEFT_PLOT_H,
        &axis,
    );

    let (title_text, kpi_items) = prepare_org_header(history, total_stars, copy, &pal);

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

    render_org_header(&mut svg, &title_text, &kpi_items, options.no_animate, &pal);
    render_org_star_panel(
        &mut svg,
        &uid,
        &axis,
        &pts,
        min_date,
        max_date,
        options.no_animate,
        copy,
        &pal,
    );

    // Center vertical divider
    let _ = write!(
        svg,
        r#"<line x1="354" y1="64" x2="354" y2="300" stroke="{}"/>"#,
        pal.border
    );

    // Filter out zero-count entries and sort stably by descending count so zero countries never draw fake bars
    let mut sorted_countries: Vec<&CountryStat> =
        history.countries.iter().filter(|c| c.count > 0).collect();
    sorted_countries.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.code.as_inner().cmp(b.code.as_inner()))
    });

    render_org_map_panel(&mut svg, &history.countries, options.no_animate, copy, &pal);
    render_org_country_bars(&mut svg, &sorted_countries, options.no_animate, copy, &pal);

    let _ = write!(
        svg,
        r#"<text x="716" y="298" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
        pal.sub, copy.org_updated
    );
    svg.push_str("</svg>\n");
    svg
}

struct KpiChip {
    x: f64,
    w: f64,
    text: String,
    color: String,
    weight: &'static str,
}

fn prepare_org_header(
    history: &OrgHistory,
    total_stars: u64,
    copy: CopyText,
    pal: &Palette,
) -> (String, [KpiChip; 3]) {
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
    let max_title_w = (x_stars - 22.0 - 12.0).max(80.0);
    let title_text = if estimate_text_width(&title_full, 14.0) <= max_title_w {
        title_full
    } else {
        truncate_to_width(&history.org, 14.0, max_title_w)
    };

    let chips = [
        KpiChip {
            x: x_stars,
            w: w_stars,
            text: kpi_stars,
            color: pal.star_primary.clone(),
            weight: "700",
        },
        KpiChip {
            x: x_repos,
            w: w_repos,
            text: kpi_repos,
            color: pal.fg.clone(),
            weight: "500",
        },
        KpiChip {
            x: x_regions,
            w: w_regions,
            text: kpi_regions,
            color: pal.fg.clone(),
            weight: "500",
        },
    ];
    (title_text, chips)
}

fn render_org_header(
    svg: &mut String,
    title_text: &str,
    chips: &[KpiChip; 3],
    no_animate: bool,
    pal: &Palette,
) {
    let _ = write!(
        svg,
        r#"<text x="22" y="34" fill="{}" font-size="14" font-weight="700">{}</text>"#,
        pal.fg,
        escape_xml(title_text)
    );
    for (idx, chip) in chips.iter().enumerate() {
        let delay = 0.20 + (idx as f64) * 0.12;
        let pop_attr = if no_animate {
            String::new()
        } else {
            format!(r#" class="fy-pop" style="--delay:{delay:.2}s""#)
        };
        let cx = svg_coord(chip.x);
        let cw = svg_coord(chip.w);
        let mid_x = svg_coord(chip.x + chip.w / 2.0);
        let _ = write!(
            svg,
            r#"<g{pop_attr}><rect x="{}" y="16" width="{}" height="26" rx="7" fill="{}" stroke="{}"/><text x="{}" y="33" text-anchor="middle" fill="{}" font-size="12" font-weight="{}">{}</text></g>"#,
            fmt_svg_coord(cx),
            fmt_svg_coord(cw),
            pal.panel,
            pal.border,
            fmt_svg_coord(mid_x),
            chip.color,
            chip.weight,
            escape_xml(&chip.text)
        );
    }
    let _ = write!(
        svg,
        r#"<line x1="20" y1="54" x2="720" y2="54" stroke="{}"/>"#,
        pal.border
    );
}

#[allow(clippy::too_many_arguments)]
fn render_org_star_panel(
    svg: &mut String,
    uid: &str,
    axis: &LinearAxis,
    pts: &[(SvgPoint, u64)],
    min_date: NaiveDate,
    max_date: NaiveDate,
    no_animate: bool,
    copy: CopyText,
    pal: &Palette,
) {
    let (step_d, path_len) = build_step_path(pts);
    let dash_len = svg_coord((path_len * 1.10).ceil().max(120.0));
    let first_x = pts.first().map_or_else(|| svg_coord(LEFT_X0), |p| p.0.x);
    let last_pt = pts.last().copied().unwrap_or((
        SvgPoint::new(LEFT_X0 + LEFT_PLOT_W, LEFT_Y0 + LEFT_PLOT_H),
        0,
    ));
    let plot_bottom = svg_coord(LEFT_Y0 + LEFT_PLOT_H);
    let area_d = format!(
        "{step_d} L {} {} L {} {} Z",
        fmt_svg_coord(last_pt.0.x),
        fmt_svg_coord(plot_bottom),
        fmt_svg_coord(first_x),
        fmt_svg_coord(plot_bottom)
    );
    let raw_pts: Vec<(f64, f64, u64)> = pts
        .iter()
        .map(|&(pt, v)| (pt.x_f64(), pt.y_f64(), v))
        .collect();
    let milestones = place_milestones(&raw_pts, LEFT_X0, LEFT_Y0, LEFT_PLOT_W, LEFT_PLOT_H);

    let _ = write!(
        svg,
        r#"<text x="22" y="76" fill="{}" font-size="12" font-weight="600">{}</text>"#,
        pal.sub, copy.org_left_title
    );
    let x_end = svg_coord(LEFT_X0 + LEFT_PLOT_W);
    let x_lbl = svg_coord(LEFT_X0 - 8.0);
    for (idx, &tick_val) in axis.ticks.iter().enumerate() {
        let y = svg_coord(axis.map_y(tick_val, LEFT_Y0, LEFT_PLOT_H));
        let y_lbl = svg_coord(*y.as_base() + 4.0);
        let dash = if idx == 0 {
            ""
        } else {
            r#" stroke-dasharray="3 4""#
        };
        let _ = write!(
            svg,
            r#"<line x1="{LEFT_X0:.0}" y1="{}" x2="{}" y2="{}" stroke="{}"{dash} opacity="0.65"/><text x="{}" y="{}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
            fmt_svg_coord(y),
            fmt_svg_coord_int(x_end),
            fmt_svg_coord(y),
            pal.border,
            fmt_svg_coord_int(x_lbl),
            fmt_svg_coord(y_lbl),
            pal.sub,
            fmt_num(tick_val)
        );
    }

    let area_attr = if no_animate {
        ""
    } else {
        r#" class="fy-fade" style="--delay:0.5s""#
    };
    let line_attr = if no_animate {
        String::new()
    } else {
        format!(
            r#" class="fy-draw" style="--dash-len:{};--delay:0.05s""#,
            fmt_svg_coord_int(dash_len)
        )
    };
    let _ = write!(
        svg,
        r#"<path d="{area_d}" fill="url(#fy-og-{uid})"{area_attr}/><path d="{step_d}" fill="none" stroke="{}" stroke-width="2.5"{line_attr}/>"#,
        pal.star_primary
    );

    render_org_star_milestones(svg, &milestones, last_pt, no_animate, pal);
    render_org_star_dates(svg, min_date, max_date, pal);
}

fn render_org_star_milestones(
    svg: &mut String,
    milestones: &[crate::layout::milestone::PlacedMilestone],
    last_pt: (SvgPoint, u64),
    no_animate: bool,
    pal: &Palette,
) {
    for (idx, m) in milestones.iter().enumerate() {
        let delay = 0.85 + (idx as f64) * 0.22;
        let mx = svg_coord(m.x);
        let my = svg_coord(m.y);
        let bx = svg_coord(m.bx);
        let by = svg_coord(m.by);
        let mw = svg_coord(m.width);
        let mh = svg_coord(m.height);
        let cx = svg_coord(m.bx + m.width / 2.0);
        let line_y2 = svg_coord(if m.by > m.y { m.by } else { m.by + m.height });
        let text_y = svg_coord(m.by + 14.0);
        let pop_attr = if no_animate {
            String::new()
        } else {
            format!(r#" class="fy-pop" style="--delay:{delay:.2}s""#)
        };
        let _ = write!(
            svg,
            r#"<g{pop_attr}><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-dasharray="2 2"/><circle cx="{}" cy="{}" r="4.2" fill="{}" stroke="{}" stroke-width="2.2"/><rect x="{}" y="{}" width="{}" height="{}" rx="10" fill="{}" stroke="{}"/><text x="{}" y="{}" text-anchor="middle" fill="{}" font-size="12" font-weight="600">{}</text></g>"#,
            fmt_svg_coord(mx),
            fmt_svg_coord(my),
            fmt_svg_coord(cx),
            fmt_svg_coord(line_y2),
            pal.star_primary,
            fmt_svg_coord(mx),
            fmt_svg_coord(my),
            pal.bg,
            pal.star_primary,
            fmt_svg_coord(bx),
            fmt_svg_coord(by),
            fmt_svg_coord(mw),
            fmt_svg_coord_int(mh),
            pal.star_pill_bg,
            pal.star_primary,
            fmt_svg_coord(cx),
            fmt_svg_coord(text_y),
            pal.star_primary,
            escape_xml(&m.label)
        );
    }

    if !no_animate {
        let _ = write!(
            svg,
            r#"<circle cx="{}" cy="{}" r="6" fill="{}" class="fy-pulse" style="--delay:1.4s"/>"#,
            fmt_svg_coord(last_pt.0.x),
            fmt_svg_coord(last_pt.0.y),
            pal.star_primary
        );
    }
    let _ = write!(
        svg,
        r#"<circle cx="{}" cy="{}" r="4" fill="{}"/>"#,
        fmt_svg_coord(last_pt.0.x),
        fmt_svg_coord(last_pt.0.y),
        pal.star_primary
    );
}

fn render_org_star_dates(
    svg: &mut String,
    min_date: NaiveDate,
    max_date: NaiveDate,
    pal: &Palette,
) {
    let (left_lbl, center_lbl, right_lbl) = compute_x_axis_labels(min_date, max_date);
    let _ = write!(
        svg,
        r#"<text x="{LEFT_X0:.0}" y="284" fill="{}" font-size="12">{left_lbl}</text>"#,
        pal.sub
    );
    if let Some(center) = center_lbl {
        let _ = write!(
            svg,
            r#"<text x="{}" y="284" text-anchor="middle" fill="{}" font-size="12">{center}</text>"#,
            fmt_svg_coord_int(svg_coord(LEFT_X0 + LEFT_PLOT_W / 2.0)),
            pal.sub
        );
    }
    if let Some(right) = right_lbl {
        let _ = write!(
            svg,
            r#"<text x="{}" y="284" text-anchor="end" fill="{}" font-size="12">{right}</text>"#,
            fmt_svg_coord_int(svg_coord(LEFT_X0 + LEFT_PLOT_W)),
            pal.sub
        );
    }
}

fn render_org_map_panel(
    svg: &mut String,
    countries: &[CountryStat],
    no_animate: bool,
    copy: CopyText,
    pal: &Palette,
) {
    let _ = write!(
        svg,
        r#"<text x="372" y="76" fill="{}" font-size="12" font-weight="600">{}</text>"#,
        pal.sub, copy.org_right_title
    );

    let region_heat = compute_region_heat(countries);
    svg.push_str(r#"<g transform="translate(376, 84) scale(1.16)">"#);

    for (tier, delay, fill) in [
        (HeatTier::Base, 0.35_f64, pal.map_base.as_str()),
        (HeatTier::Mid, 0.55, pal.map_mid.as_str()),
        (HeatTier::High, 0.80, pal.map_high.as_str()),
        (HeatTier::Peak, 1.05, pal.map_peak.as_str()),
    ] {
        let cls_attr = if no_animate {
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

    for (idx, spot) in region_heat.hotspots.iter().enumerate() {
        let hpt = SvgPoint::new(spot.cx, spot.cy);
        let pulse_r = svg_coord(6.0 - (idx as f64) * 0.5);
        let dot_r = 2.6 - (idx as f64) * 0.25;
        let pulse_delay = 1.3 + (idx as f64) * 0.3;
        if !no_animate {
            let _ = write!(
                svg,
                r#"<circle cx="{}" cy="{}" r="{}" fill="{}" class="fy-pulse" style="--delay:{pulse_delay:.1}s"/>"#,
                fmt_svg_coord(hpt.x),
                fmt_svg_coord(hpt.y),
                fmt_svg_coord(pulse_r),
                pal.map_node
            );
        }
        let dot_attr = if no_animate {
            ""
        } else {
            r#" class="fy-fade" style="--delay:1.1s""#
        };
        let _ = write!(
            svg,
            r#"<circle cx="{}" cy="{}" r="{dot_r:.2}" fill="{}"{dot_attr}/>"#,
            fmt_svg_coord(hpt.x),
            fmt_svg_coord(hpt.y),
            pal.map_node
        );
    }
    svg.push_str("</g>");
}

fn format_share_pct(count: u64, total: u64) -> String {
    if count == 0 || total == 0 {
        return "0%".to_string();
    }
    let pct = ((count as f64) * 100.0 / (total as f64)).round() as u64;
    if pct == 0 {
        "<1%".to_string()
    } else {
        format!("{pct}%")
    }
}

fn render_org_country_bars(
    svg: &mut String,
    countries: &[&CountryStat],
    no_animate: bool,
    copy: CopyText,
    pal: &Palette,
) {
    let total_located: u64 = countries.iter().map(|c| c.count).sum();
    if total_located == 0 {
        let _ = write!(
            svg,
            r#"<text x="372" y="276" fill="{}" font-size="12">{}</text>"#,
            pal.sub, copy.org_no_geo
        );
        return;
    }

    for (slot, stat) in countries.iter().take(2).enumerate() {
        let share = (stat.count as f64) / (total_located as f64);
        let pct_str = format_share_pct(stat.count, total_located);
        let base_x = if slot == 0 { 372.0 } else { 538.0 };
        let bar_x = base_x + 58.0;
        let bar_max_w = 92.0;
        // Scale progress bar proportionally to true share with a 6px minimum visible width (zero counts already filtered)
        let bar_w = svg_coord((share * bar_max_w).clamp(6.0, bar_max_w));
        let opacity = if slot == 0 { "1" } else { "0.82" };
        let delay = if slot == 0 { "0.85s" } else { "1.0s" };
        let bar_attr = if no_animate {
            String::new()
        } else {
            format!(r#" class="fy-bar" style="--delay:{delay}""#)
        };
        // `stat.code` is a `CountryCode` (statically verified 2-letter uppercase ASCII, safe fixed width)
        let _ = write!(
            svg,
            r#"<text x="{base_x:.0}" y="274" fill="{}" font-size="12">{} {}</text><rect x="{bar_x:.0}" y="265" width="{bar_max_w:.0}" height="8" rx="4" fill="{}"/><rect x="{bar_x:.0}" y="265" width="{}" height="8" rx="4" fill="{}" opacity="{opacity}"{bar_attr}/>"#,
            pal.fg,
            stat.code,
            escape_xml(&pct_str),
            pal.panel,
            fmt_svg_coord(bar_w),
            pal.star_primary
        );
    }

    let updated_w = estimate_text_width(copy.org_updated, 12.0);
    let max_summary_w = (716.0 - updated_w - 14.0 - 372.0).max(80.0);
    let mut chosen_summary = String::new();
    for take_extra in (0..=3).rev() {
        let mut parts: Vec<String> = Vec::new();
        let mut shown_count: u64 = countries.iter().take(2).map(|c| c.count).sum();
        for stat in countries.iter().skip(2).take(take_extra) {
            let pct_str = format_share_pct(stat.count, total_located);
            shown_count += stat.count;
            parts.push(format!("{} {pct_str}", stat.code));
        }
        let rest = total_located.saturating_sub(shown_count);
        if rest > 0 {
            let rest_pct = format_share_pct(rest, total_located);
            parts.push(format!("{} {rest_pct}", copy.org_other_label));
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
}
