//! Single-repository SVG renderer: step-area chart, milestone pills, top release track, optional aligned dual Y-axis, and native dual-segment pill badges.
//!
//! All floating-point coordinates emitted into SVG paths and primitives pass through [`crate::refined::SvgCoord`] (`RationalF64`) and [`SvgPoint`] finite-float guards,
//! completely ruling out `NaN`, `±inf`, or `-0.0` in vector output.

use std::fmt::Write as _;

use crate::config::{HeaderStyle, Lang, Theme};
use crate::date::NaiveDate;
use crate::layout::milestone::{PlacedMilestone, place_milestones};
use crate::layout::nice::{LinearAxis, fmt_num};
use crate::layout::release::{ReleaseLayoutParams, ReleaseSelection, select_releases};
use crate::layout::text::{
    MONO_FONT_STACK, PillBadgeMetrics, escape_xml, estimate_text_width, fits_single_row_header,
    truncate_to_width,
};
use crate::model::{DailyPoint, ReleaseEvent, RepoHistory, SecondaryKind, normalize_daily_series};
use crate::refined::{
    NonEmptyPoints, SvgPoint, first_point, fmt_svg_coord, fmt_svg_coord_int, last_point, svg_coord,
};
use crate::render::RenderOptions;
use crate::render::css::repo_animation_style;
use crate::render::theme::{CopyText, Palette};

/// Unified canvas width for single-repository charts (matching the organization overview board).
pub const REPO_CANVAS_W: f64 = 740.0;
const PLOT_X0: f64 = 64.0;
const PLOT_H: f64 = 176.0;
const BOTTOM_PAD: f64 = 42.0;

struct RepoHeaderLayout {
    single_row: bool,
    badges_cluster_w: f64,
    star_badge: PillBadgeMetrics,
    sec_badge: PillBadgeMetrics,
    star_item_w: f64,
    sec_item_w: f64,
    rel_item_w: f64,
    star_val_str: String,
    sec_val_str: String,
    rel_val_str: String,
    sec_badge_lbl: String,
    star_legend_text: String,
    sec_legend_text: String,
    rel_legend_text: String,
}

/// Computes a deterministic 8-hex-digit short hash (FNV-1a 32-bit) mixed into SVG `id`s to prevent `clipPath`/gradient collisions when multiple charts are embedded on the same page.
#[must_use]
pub(crate) fn short_target_hash(target: &str) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for b in target.as_bytes() {
        hash ^= u32::from(*b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

/// Computes deduplicated X-axis date labels `(left, center, right)`:
/// - Single-day spans emit only the left `YYYY-MM` label;
/// - Same-month spans switch to `MM-DD` to avoid duplicate left/right labels;
/// - Multi-month spans `>= 45` days emit a midpoint `YYYY-MM` only when distinct from both endpoints (preventing duplicate labels across 45-59 day spans).
#[must_use]
pub(crate) fn compute_x_axis_labels(
    min_date: NaiveDate,
    max_date: NaiveDate,
) -> (String, Option<String>, Option<String>) {
    if min_date == max_date {
        return (min_date.format_ym(), None, None);
    }
    let left_ym = min_date.format_ym();
    let right_ym = max_date.format_ym();
    if left_ym == right_ym {
        return (min_date.format_md(), None, Some(max_date.format_md()));
    }
    let span_days = max_date.days_since(min_date);
    let center = if span_days >= 45 {
        let center_ym = min_date.add_days(span_days / 2).format_ym();
        (center_ym != left_ym && center_ym != right_ym).then_some(center_ym)
    } else {
        None
    };
    (left_ym, center, Some(right_ym))
}

fn prepare_repo_stars(history: &RepoHistory) -> Vec<DailyPoint> {
    if history.stars.is_empty() {
        vec![DailyPoint {
            date: history.updated_at,
            value: 0,
        }]
    } else {
        normalize_daily_series(&history.stars)
    }
}

/// Renders a single-repository SVG string.
#[must_use]
pub fn render_repo_svg(
    history: &RepoHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    let pal = Palette::for_theme(theme, &options.colors);
    let copy = CopyText::for_lang(lang);
    let uid = format!(
        "{}-{}-{}",
        theme.file_slug(),
        lang.file_slug(),
        short_target_hash(&history.repo)
    );

    // Normalize input to strictly ascending unique dates to prevent degenerate interpolation on unsorted or duplicate dates
    let stars = prepare_repo_stars(history);
    let Ok(stars_ref) = NonEmptyPoints::try_from_ref(&stars) else {
        return String::new();
    };

    let secondary_meta = history
        .secondary
        .as_ref()
        .filter(|s| s.kind != SecondaryKind::None && !s.points.is_empty());
    let sec_normalized: Option<Vec<DailyPoint>> =
        secondary_meta.map(|s| normalize_daily_series(&s.points));
    let sec_ref = sec_normalized
        .as_deref()
        .and_then(|pts| NonEmptyPoints::try_from_ref(pts).ok());

    let star_latest = last_point(stars_ref).value;
    let star_peak = stars.iter().map(|p| p.value).max().unwrap_or(0);
    let sec_latest = sec_ref.map_or(0, |pts| last_point(pts).value);
    let sec_peak = sec_normalized
        .as_deref()
        .and_then(|pts| pts.iter().map(|p| p.value).max())
        .unwrap_or(0);
    let rel_count = history.releases.len();

    let header = measure_repo_header(
        &history.repo,
        star_latest,
        sec_latest,
        rel_count,
        secondary_meta.map(|s| s.badge_label(lang.is_zh())),
        copy,
        options.header_style,
    );
    let y0 = if header.single_row { 80.0 } else { 98.0 };
    let plot_w = if sec_ref.is_some() { 604.0 } else { 644.0 };
    let canvas_h = y0 + PLOT_H + BOTTOM_PAD;

    let (min_date, max_date) = compute_date_bounds(stars_ref, sec_ref, &history.releases);
    let aligned_stars = align_series_to_bounds(stars_ref, min_date, max_date, true);
    let Ok(aligned_stars_ref) = NonEmptyPoints::try_from_ref(&aligned_stars) else {
        return String::new();
    };
    let aligned_sec = sec_ref.map(|pts| align_series_to_bounds(pts, min_date, max_date, false));

    let star_axis = LinearAxis::nice(star_peak, 4);
    let sec_axis = LinearAxis::nice(sec_peak, 4);
    let star_pts = map_series_to_points(
        aligned_stars_ref,
        min_date,
        max_date,
        PLOT_X0,
        plot_w,
        y0,
        PLOT_H,
        &star_axis,
    );
    let sec_pts = aligned_sec
        .as_deref()
        .and_then(|pts| NonEmptyPoints::try_from_ref(pts).ok())
        .map(|non_empty| {
            map_series_to_points(
                non_empty, min_date, max_date, PLOT_X0, plot_w, y0, PLOT_H, &sec_axis,
            )
        });

    let rel_params = ReleaseLayoutParams {
        min_date,
        max_date,
        x0: PLOT_X0,
        plot_w,
        max_tags: options.max_release_tags,
        min_dx: 76.0,
    };
    let rel_sel = select_releases(&history.releases, &aligned_stars, rel_params);
    let star_pts_raw: Vec<(f64, f64, u64)> = star_pts
        .iter()
        .map(|&(pt, v)| (pt.x_f64(), pt.y_f64(), v))
        .collect();
    let milestones = place_milestones(&star_pts_raw, PLOT_X0, y0, plot_w, PLOT_H);

    assemble_repo_svg(
        &history.repo,
        &uid,
        &header,
        y0,
        plot_w,
        canvas_h,
        &star_axis,
        sec_ref.is_some().then_some(&sec_axis),
        &star_pts,
        sec_pts.as_deref(),
        &rel_sel,
        &milestones,
        (min_date, max_date),
        rel_count,
        options,
        copy,
        &pal,
    )
}

#[allow(clippy::too_many_arguments)]
fn assemble_repo_svg(
    repo_name: &str,
    uid: &str,
    header: &RepoHeaderLayout,
    y0: f64,
    plot_w: f64,
    canvas_h: f64,
    star_axis: &LinearAxis,
    sec_axis: Option<&LinearAxis>,
    star_pts: &[(SvgPoint, u64)],
    sec_pts: Option<&[(SvgPoint, u64)]>,
    rel_sel: &ReleaseSelection,
    milestones: &[PlacedMilestone],
    date_bounds: (NaiveDate, NaiveDate),
    rel_count: usize,
    options: &RenderOptions,
    copy: CopyText,
    pal: &Palette,
) -> String {
    let (star_step_d, star_path_len) = build_step_path(star_pts);
    let dash_len = svg_coord((star_path_len * 1.10).ceil().max(120.0));
    let first_x = star_pts
        .first()
        .map_or_else(|| svg_coord(PLOT_X0), |p| p.0.x);
    let last_pt = star_pts
        .last()
        .copied()
        .unwrap_or((SvgPoint::new(PLOT_X0 + plot_w, y0 + PLOT_H), 0));
    let plot_bottom = svg_coord(y0 + PLOT_H);
    let star_area_d = format!(
        "{star_step_d} L {} {} L {} {} Z",
        fmt_svg_coord(last_pt.0.x),
        fmt_svg_coord(plot_bottom),
        fmt_svg_coord(first_x),
        fmt_svg_coord(plot_bottom)
    );

    let (extra_defs, header_svg) = render_repo_header(
        repo_name,
        uid,
        sec_axis.is_some(),
        rel_count,
        header,
        pal,
        copy,
        options.header_style,
    );

    let escaped_aria_repo = escape_xml(repo_name);
    let mut svg = String::with_capacity(8192);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {REPO_CANVAS_W:.0} {canvas_h:.0}" width="{REPO_CANVAS_W:.0}" height="{canvas_h:.0}" font-family="{MONO_FONT_STACK}" role="img" aria-label="{escaped_aria_repo} star history">"#
    );
    svg.push_str(repo_animation_style(options.no_animate));
    let _ = write!(
        svg,
        r#"<defs><linearGradient id="fy-sg-{uid}" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="{}" stop-opacity="{}"/><stop offset="100%" stop-color="{}" stop-opacity="0.02"/></linearGradient>{extra_defs}</defs>"#,
        pal.star_primary, pal.area_top_opacity, pal.star_primary
    );
    let _ = write!(
        svg,
        r#"<rect width="{REPO_CANVAS_W:.0}" height="{canvas_h:.0}" rx="12" fill="{}" stroke="{}" stroke-width="1"/>"#,
        pal.bg, pal.border
    );
    svg.push_str(&header_svg);

    render_repo_grid(&mut svg, star_axis, sec_axis, y0, plot_w, pal);
    render_repo_releases(&mut svg, rel_sel, y0, options.no_animate, pal);
    render_repo_series(
        &mut svg,
        uid,
        &star_area_d,
        &star_step_d,
        *dash_len.as_base(),
        sec_pts,
        y0,
        options.no_animate,
        pal,
    );
    render_repo_milestones(&mut svg, milestones, last_pt, options.no_animate, pal);
    render_repo_x_axis(&mut svg, date_bounds.0, date_bounds.1, y0, plot_w, pal);

    svg.push_str("</svg>\n");
    svg
}

fn measure_repo_header(
    repo_name: &str,
    star_latest: u64,
    sec_latest: u64,
    rel_count: usize,
    sec_label: Option<&str>,
    copy: CopyText,
    header_style: HeaderStyle,
) -> RepoHeaderLayout {
    let has_second = sec_label.is_some();
    let star_val_str = fmt_num(star_latest as f64);
    let sec_val_str = fmt_num(sec_latest as f64);
    let rel_val_str = rel_count.to_string();
    let sec_badge_lbl = sec_label.unwrap_or("").to_string();

    let star_legend_text = format!("{} {star_val_str}", copy.legend_stars);
    let sec_legend_text = if has_second {
        format!("{sec_badge_lbl} {sec_val_str}")
    } else {
        String::new()
    };
    let rel_legend_text = format!("{rel_count} {}", copy.legend_releases_unit);

    let badge_gap = 8.0_f64;
    let star_badge = PillBadgeMetrics::measure(copy.badge_stars, &star_val_str, true);
    let sec_badge = if has_second {
        PillBadgeMetrics::measure(&sec_badge_lbl, &sec_val_str, true)
    } else {
        PillBadgeMetrics {
            left_w: 0.0,
            right_w: 0.0,
            total_w: 0.0,
            text_start: 0.0,
        }
    };
    let rel_badge = PillBadgeMetrics::measure(copy.badge_releases, &rel_val_str, true);
    let badges_cluster_w = star_badge.total_w
        + if has_second {
            badge_gap + sec_badge.total_w
        } else {
            0.0
        }
        + if rel_count > 0 {
            badge_gap + rel_badge.total_w
        } else {
            0.0
        };

    let item_gap = 16.0_f64;
    let dot_gap = 12.0_f64;
    let star_item_w = 18.0 + estimate_text_width(&star_legend_text, 12.0) * 1.04;
    let sec_item_w = if has_second {
        20.0 + estimate_text_width(&sec_legend_text, 12.0) * 1.04
    } else {
        0.0
    };
    let rel_item_w = if rel_count > 0 {
        estimate_text_width(&rel_legend_text, 12.0) * 1.04
    } else {
        0.0
    };
    let legend_cluster_w = star_item_w
        + if has_second {
            item_gap + sec_item_w
        } else {
            0.0
        }
        + if rel_count > 0 {
            dot_gap * 2.0 + rel_item_w
        } else {
            0.0
        };

    let cluster_w = match header_style {
        HeaderStyle::Badges => badges_cluster_w,
        HeaderStyle::Legend => legend_cluster_w,
    };
    let single_row = fits_single_row_header(repo_name, cluster_w, REPO_CANVAS_W);

    RepoHeaderLayout {
        single_row,
        badges_cluster_w,
        star_badge,
        sec_badge,
        star_item_w,
        sec_item_w,
        rel_item_w,
        star_val_str,
        sec_val_str,
        rel_val_str,
        sec_badge_lbl,
        star_legend_text,
        sec_legend_text,
        rel_legend_text,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_repo_header(
    repo_name: &str,
    uid: &str,
    has_second: bool,
    rel_count: usize,
    header: &RepoHeaderLayout,
    pal: &Palette,
    copy: CopyText,
    header_style: HeaderStyle,
) -> (String, String) {
    let mut extra_defs = String::new();
    let mut header_svg = String::new();

    match header_style {
        HeaderStyle::Badges => {
            let badge_gap = 8.0_f64;
            let icon_star = format!(
                r#"<path d="M6 .8l1.6 3.3 3.6.5-2.6 2.5.6 3.6L6 9l-3.2 1.7.6-3.6L.8 4.6l3.6-.5z" fill="{}"/>"#,
                pal.star_primary
            );
            let icon_dl = format!(
                r#"<path d="M6 1.2v6.2M3.3 5.2L6 7.9l2.7-2.7M1.8 10.2h8.4" fill="none" stroke="{}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
                pal.sec_primary
            );
            let icon_tag = format!(
                r#"<path d="M1.5 5.8V2.2a.7.7 0 01.7-.7h3.6l4.6 4.6-4.3 4.3-4.6-4.6z" fill="none" stroke="{}" stroke-width="1.3" stroke-linejoin="round"/><circle cx="3.8" cy="3.8" r="0.9" fill="{}"/>"#,
                pal.sub, pal.sub
            );

            let y_badge = if header.single_row { 16.0 } else { 42.0 };
            let title_y = if header.single_row { 31.0 } else { 29.0 };
            let mut x_cursor = if header.single_row {
                REPO_CANVAS_W - 24.0 - header.badges_cluster_w
            } else {
                24.0
            };

            let display_repo = if header.single_row {
                repo_name.to_string()
            } else {
                truncate_to_width(repo_name, 13.5, REPO_CANVAS_W - 48.0)
            };

            let _ = write!(
                header_svg,
                r#"<text x="24" y="{title_y:.0}" fill="{}" font-size="13.5" font-weight="700">{}</text>"#,
                pal.fg,
                escape_xml(&display_repo)
            );

            let (d1, b1) = render_pill_badge(
                &format!("fy-cp-s-{uid}"),
                x_cursor,
                y_badge,
                copy.badge_stars,
                &header.star_val_str,
                &pal.star_badge_bg,
                &pal.badge_left_bg,
                &pal.badge_left_fg,
                &pal.border,
                Some(&icon_star),
            );
            extra_defs.push_str(&d1);
            header_svg.push_str(&b1);
            x_cursor += header.star_badge.total_w + badge_gap;

            if has_second {
                let (d2, b2) = render_pill_badge(
                    &format!("fy-cp-d-{uid}"),
                    x_cursor,
                    y_badge,
                    &header.sec_badge_lbl,
                    &header.sec_val_str,
                    &pal.sec_badge_bg,
                    &pal.badge_left_bg,
                    &pal.badge_left_fg,
                    &pal.border,
                    Some(&icon_dl),
                );
                extra_defs.push_str(&d2);
                header_svg.push_str(&b2);
                x_cursor += header.sec_badge.total_w + badge_gap;
            }

            if rel_count > 0 {
                let (d3, b3) = render_pill_badge(
                    &format!("fy-cp-r-{uid}"),
                    x_cursor,
                    y_badge,
                    copy.badge_releases,
                    &header.rel_val_str,
                    &pal.rel_badge_bg,
                    &pal.badge_left_bg,
                    &pal.badge_left_fg,
                    &pal.border,
                    Some(&icon_tag),
                );
                extra_defs.push_str(&d3);
                header_svg.push_str(&b3);
            }
        }
        HeaderStyle::Legend => {
            render_repo_legend_header(
                &mut header_svg,
                repo_name,
                has_second,
                rel_count,
                header,
                pal,
            );
        }
    }

    (extra_defs, header_svg)
}

fn render_repo_legend_header(
    header_svg: &mut String,
    repo_name: &str,
    has_second: bool,
    rel_count: usize,
    header: &RepoHeaderLayout,
    pal: &Palette,
) {
    let item_gap = 16.0_f64;
    let dot_gap = 12.0_f64;
    if header.single_row {
        let y_row = 31.0;
        let mut cursor_x = REPO_CANVAS_W - 24.0;
        let _ = write!(
            header_svg,
            r#"<text x="24" y="{y_row:.0}" fill="{}" font-size="13.5" font-weight="700">{}</text>"#,
            pal.fg,
            escape_xml(repo_name)
        );

        if rel_count > 0 {
            let rel_x = svg_coord(cursor_x);
            cursor_x -= header.rel_item_w + dot_gap;
            let dot_x = svg_coord(cursor_x);
            cursor_x -= dot_gap;
            let _ = write!(
                header_svg,
                r#"<text x="{}" y="{y_row:.0}" text-anchor="middle" fill="{}" font-size="12">·</text><text x="{}" y="{y_row:.0}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
                fmt_svg_coord(dot_x),
                pal.border,
                fmt_svg_coord(rel_x),
                pal.sub,
                escape_xml(&header.rel_legend_text)
            );
        }

        if has_second {
            let sec_start = cursor_x - header.sec_item_w;
            let _ = write!(
                header_svg,
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="2.2" stroke-dasharray="4 3"/><text x="{}" y="{y_row:.0}" fill="{}" font-size="12">{}</text>"#,
                fmt_svg_coord(svg_coord(sec_start)),
                fmt_svg_coord(svg_coord(y_row - 4.0)),
                fmt_svg_coord(svg_coord(sec_start + 14.0)),
                fmt_svg_coord(svg_coord(y_row - 4.0)),
                pal.sec_primary,
                fmt_svg_coord(svg_coord(sec_start + 20.0)),
                pal.sub,
                escape_xml(&header.sec_legend_text)
            );
            cursor_x = sec_start - item_gap;
        }

        let star_start = cursor_x - header.star_item_w;
        let _ = write!(
            header_svg,
            r#"<rect x="{}" y="{}" width="12" height="3.5" rx="1.5" fill="{}"/><text x="{}" y="{y_row:.0}" fill="{}" font-size="12">{}</text>"#,
            fmt_svg_coord(svg_coord(star_start)),
            fmt_svg_coord(svg_coord(y_row - 6.0)),
            pal.star_primary,
            fmt_svg_coord(svg_coord(star_start + 18.0)),
            pal.sub,
            escape_xml(&header.star_legend_text)
        );
    } else {
        // Two-row legend mode keeps `N releases` on the right; truncate long repo names to remaining width to avoid collisions or overflow
        let max_title_w = if rel_count > 0 {
            (REPO_CANVAS_W - 48.0 - header.rel_item_w - 14.0).max(80.0)
        } else {
            REPO_CANVAS_W - 48.0
        };
        let display_repo = truncate_to_width(repo_name, 13.5, max_title_w);
        let _ = write!(
            header_svg,
            r#"<text x="24" y="29" fill="{}" font-size="13.5" font-weight="700">{}</text>"#,
            pal.fg,
            escape_xml(&display_repo)
        );
        if rel_count > 0 {
            let _ = write!(
                header_svg,
                r#"<text x="{:.0}" y="29" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
                REPO_CANVAS_W - 24.0,
                pal.sub,
                escape_xml(&header.rel_legend_text)
            );
        }
        let _ = write!(
            header_svg,
            r#"<rect x="24" y="43" width="12" height="3.5" rx="1.5" fill="{}"/><text x="42" y="49" fill="{}" font-size="12">{}</text>"#,
            pal.star_primary,
            pal.sub,
            escape_xml(&header.star_legend_text)
        );
        if has_second {
            let sec_x = 24.0 + header.star_item_w + item_gap;
            let _ = write!(
                header_svg,
                r#"<line x1="{}" y1="45" x2="{}" y2="45" stroke="{}" stroke-width="2.2" stroke-dasharray="4 3"/><text x="{}" y="49" fill="{}" font-size="12">{}</text>"#,
                fmt_svg_coord(svg_coord(sec_x)),
                fmt_svg_coord(svg_coord(sec_x + 14.0)),
                pal.sec_primary,
                fmt_svg_coord(svg_coord(sec_x + 20.0)),
                pal.sub,
                escape_xml(&header.sec_legend_text)
            );
        }
    }
}

fn render_repo_grid(
    svg: &mut String,
    star_axis: &LinearAxis,
    sec_axis: Option<&LinearAxis>,
    y0: f64,
    plot_w: f64,
    pal: &Palette,
) {
    let x_end = svg_coord(PLOT_X0 + plot_w);
    let x_left_lbl = svg_coord(PLOT_X0 - 10.0);
    let x_right_lbl = svg_coord(PLOT_X0 + plot_w + 10.0);

    for (idx, &tick_val) in star_axis.ticks.iter().enumerate() {
        let y = svg_coord(star_axis.map_y(tick_val, y0, PLOT_H));
        let y_lbl = svg_coord(*y.as_base() + 4.0);
        let style_attr = if idx == 0 {
            r#"stroke-width="1.2""#
        } else {
            r#"stroke-dasharray="3 4""#
        };
        let _ = write!(
            svg,
            r#"<line x1="{PLOT_X0:.0}" y1="{}" x2="{}" y2="{}" stroke="{}" {style_attr}/>"#,
            fmt_svg_coord(y),
            fmt_svg_coord_int(x_end),
            fmt_svg_coord(y),
            pal.grid
        );
        let _ = write!(
            svg,
            r#"<text x="{}" y="{}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
            fmt_svg_coord_int(x_left_lbl),
            fmt_svg_coord(y_lbl),
            pal.sub,
            fmt_num(tick_val)
        );
        if let Some(s_axis) = sec_axis
            && let Some(&sec_tick) = s_axis.ticks.get(idx)
        {
            let _ = write!(
                svg,
                r#"<text x="{}" y="{}" text-anchor="start" fill="{}" font-size="12">{}</text>"#,
                fmt_svg_coord_int(x_right_lbl),
                fmt_svg_coord(y_lbl),
                pal.sec_primary,
                fmt_num(sec_tick)
            );
        }
    }
}

fn render_repo_releases(
    svg: &mut String,
    rel_sel: &ReleaseSelection,
    y0: f64,
    no_animate: bool,
    pal: &Palette,
) {
    let tick_y1 = svg_coord(y0 + PLOT_H);
    let tick_y2 = svg_coord(y0 + PLOT_H + 3.0);
    // Deduplicate overlapping bottom baseline micro-ticks from multiple same-day releases
    let mut last_tick_x: Option<f64> = None;
    for &raw_rx in &rel_sel.all_ticks {
        let rx = svg_coord(raw_rx);
        let rx_val = *rx.as_base();
        if last_tick_x.is_some_and(|prev| (prev - rx_val).abs() < 0.05) {
            continue;
        }
        last_tick_x = Some(rx_val);
        let _ = write!(
            svg,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-opacity="0.32" stroke-width="1"/>"#,
            fmt_svg_coord(rx),
            fmt_svg_coord(tick_y1),
            fmt_svg_coord(rx),
            fmt_svg_coord(tick_y2),
            pal.sec_primary
        );
    }

    let line_y1 = svg_coord(y0 - 6.0);
    let line_y2 = svg_coord(y0 + PLOT_H);
    let pill_y = svg_coord(y0 - 26.0);
    let text_y = svg_coord(y0 - 12.5);

    for (idx, rel) in rel_sel.chosen.iter().enumerate() {
        let delay = 0.35 + (idx as f64) * 0.10;
        let pop_cls = if no_animate { "" } else { r#" class="fy-pop""# };
        let pop_style = if no_animate {
            String::new()
        } else {
            format!(r#" style="--delay:{delay:.2}s""#)
        };
        let anchor_x = svg_coord(rel.anchor_x);
        let pill_x = svg_coord(rel.x - rel.width / 2.0);
        let pill_w = svg_coord(rel.width);
        let text_x = svg_coord(rel.x);
        let _ = write!(
            svg,
            r#"<g{pop_cls}{pop_style}><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="1" stroke-dasharray="2 3" opacity="0.38"/><rect x="{}" y="{}" width="{}" height="19" rx="5" fill="{}" stroke="{}" stroke-width="0.9"/><text x="{}" y="{}" text-anchor="middle" fill="{}" font-size="12">{}</text></g>"#,
            fmt_svg_coord(anchor_x),
            fmt_svg_coord(line_y1),
            fmt_svg_coord(anchor_x),
            fmt_svg_coord(line_y2),
            pal.sec_primary,
            fmt_svg_coord(pill_x),
            fmt_svg_coord(pill_y),
            fmt_svg_coord(pill_w),
            pal.sec_pill_bg,
            pal.sec_primary,
            fmt_svg_coord(text_x),
            fmt_svg_coord(text_y),
            pal.sec_primary,
            escape_xml(&rel.label)
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_repo_series(
    svg: &mut String,
    uid: &str,
    star_area_d: &str,
    star_step_d: &str,
    dash_len: f64,
    sec_pts: Option<&[(SvgPoint, u64)]>,
    y0: f64,
    no_animate: bool,
    pal: &Palette,
) {
    let fade_area_attr = if no_animate {
        ""
    } else {
        r#" class="fy-fade" style="--delay:0.45s""#
    };
    let draw_line_attr = if no_animate {
        String::new()
    } else {
        format!(
            r#" class="fy-draw" style="--dash-len:{};--delay:0.05s""#,
            fmt_svg_coord_int(svg_coord(dash_len))
        )
    };
    let _ = write!(
        svg,
        r#"<path d="{star_area_d}" fill="url(#fy-sg-{uid})"{fade_area_attr}/>"#
    );
    let _ = write!(
        svg,
        r#"<path d="{star_step_d}" fill="none" stroke="{}" stroke-width="2.5" stroke-linecap="round"{draw_line_attr}/>"#,
        pal.star_primary
    );

    if let Some(pts) = sec_pts
        && let Some(&(sec_last, _)) = pts.last()
    {
        let smooth_d = build_smooth_path(pts, y0, y0 + PLOT_H);
        let sec_fade = if no_animate {
            ""
        } else {
            r#" class="fy-fade" style="--delay:0.65s""#
        };
        let sec_dot_fade = if no_animate {
            ""
        } else {
            r#" class="fy-fade" style="--delay:0.9s""#
        };
        let _ = write!(
            svg,
            r#"<path d="{smooth_d}" fill="none" stroke="{}" stroke-width="2" stroke-dasharray="6 4" stroke-linecap="round"{sec_fade}/><circle cx="{}" cy="{}" r="3.5" fill="{}"{sec_dot_fade}/>"#,
            pal.sec_primary,
            fmt_svg_coord(sec_last.x),
            fmt_svg_coord(sec_last.y),
            pal.sec_primary
        );
    }
}

fn render_repo_milestones(
    svg: &mut String,
    milestones: &[PlacedMilestone],
    last_pt: (SvgPoint, u64),
    no_animate: bool,
    pal: &Palette,
) {
    for (idx, m) in milestones.iter().enumerate() {
        let delay = 0.75 + (idx as f64) * 0.18;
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
            r#"<g{pop_attr}><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="1.1" stroke-dasharray="2 2" opacity="0.8"/><circle cx="{}" cy="{}" r="4.3" fill="{}" stroke="{}" stroke-width="2.2"/><rect x="{}" y="{}" width="{}" height="{}" rx="10" fill="{}" stroke="{}" stroke-width="1"/><text x="{}" y="{}" text-anchor="middle" fill="{}" font-size="12" font-weight="600">{}</text></g>"#,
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

fn render_repo_x_axis(
    svg: &mut String,
    min_date: NaiveDate,
    max_date: NaiveDate,
    y0: f64,
    plot_w: f64,
    pal: &Palette,
) {
    let (left_lbl, center_lbl, right_lbl) = compute_x_axis_labels(min_date, max_date);
    let y_date = svg_coord(y0 + PLOT_H + 26.0);
    let _ = write!(
        svg,
        r#"<text x="{PLOT_X0:.0}" y="{}" fill="{}" font-size="12">{left_lbl}</text>"#,
        fmt_svg_coord_int(y_date),
        pal.sub
    );
    if let Some(center) = center_lbl {
        let _ = write!(
            svg,
            r#"<text x="{}" y="{}" text-anchor="middle" fill="{}" font-size="12">{center}</text>"#,
            fmt_svg_coord(svg_coord(PLOT_X0 + plot_w / 2.0)),
            fmt_svg_coord_int(y_date),
            pal.sub
        );
    }
    if let Some(right) = right_lbl {
        let _ = write!(
            svg,
            r#"<text x="{}" y="{}" text-anchor="end" fill="{}" font-size="12">{right}</text>"#,
            fmt_svg_coord_int(svg_coord(PLOT_X0 + plot_w)),
            fmt_svg_coord_int(y_date),
            pal.sub
        );
    }
}

/// Renders a native dual-segment pill badge, returning `(clipPath_def, body_svg)`.
#[allow(clippy::too_many_arguments)]
fn render_pill_badge(
    id: &str,
    origin_x: f64,
    origin_y: f64,
    label: &str,
    value: &str,
    right_bg: &str,
    left_fill: &str,
    left_text_color: &str,
    border_col: &str,
    icon_svg: Option<&str>,
) -> (String, String) {
    let metrics = PillBadgeMetrics::measure(label, value, icon_svg.is_some());
    let badge_h = PillBadgeMetrics::HEIGHT;
    let radius = PillBadgeMetrics::RADIUS;
    let ox = svg_coord(origin_x);
    let oy = svg_coord(origin_y);
    let text_y = svg_coord(origin_y + 15.0);
    let label_cx = svg_coord(metrics.label_center_x(origin_x));
    let val_cx = svg_coord(metrics.value_center_x(origin_x));
    let right_x = svg_coord(origin_x + metrics.left_w);

    let def = format!(
        r#"<clipPath id="{id}"><rect x="{}" y="{}" width="{:.0}" height="{badge_h:.0}" rx="{radius:.0}"/></clipPath>"#,
        fmt_svg_coord(ox),
        fmt_svg_coord(oy),
        metrics.total_w
    );
    let icon_part = icon_svg.map_or_else(String::new, |ic| {
        format!(
            r#"<g transform="translate({},{})">{ic}</g>"#,
            fmt_svg_coord(svg_coord(origin_x + 8.0)),
            fmt_svg_coord(svg_coord(origin_y + 5.0))
        )
    });
    let body = format!(
        r##"<g clip-path="url(#{id})"><rect x="{}" y="{}" width="{:.0}" height="{badge_h:.0}" fill="{left_fill}"/><rect x="{}" y="{}" width="{:.0}" height="{badge_h:.0}" fill="{right_bg}"/>{icon_part}<text x="{}" y="{}" text-anchor="middle" fill="{left_text_color}" font-size="12" font-weight="500">{}</text><text x="{}" y="{}" text-anchor="middle" fill="#ffffff" font-size="12" font-weight="700">{}</text></g><rect x="{}" y="{}" width="{:.0}" height="{badge_h:.0}" rx="{radius:.0}" fill="none" stroke="{border_col}" stroke-width="0.8"/>"##,
        fmt_svg_coord(ox),
        fmt_svg_coord(oy),
        metrics.left_w,
        fmt_svg_coord(right_x),
        fmt_svg_coord(oy),
        metrics.right_w,
        fmt_svg_coord(label_cx),
        fmt_svg_coord(text_y),
        escape_xml(label),
        fmt_svg_coord(val_cx),
        fmt_svg_coord(text_y),
        escape_xml(value),
        fmt_svg_coord(ox),
        fmt_svg_coord(oy),
        metrics.total_w
    );
    (def, body)
}

/// Computes the unified calendar bounds across the normalized non-empty primary series, optional secondary series, and all release dates.
pub(crate) fn compute_date_bounds(
    primary: &NonEmptyPoints,
    secondary: Option<&NonEmptyPoints>,
    releases: &[ReleaseEvent],
) -> (NaiveDate, NaiveDate) {
    let mut min_d = first_point(primary).date;
    let mut max_d = last_point(primary).date;
    if let Some(sec) = secondary {
        min_d = min_d.min(first_point(sec).date);
        max_d = max_d.max(last_point(sec).date);
    }
    for rel in releases {
        min_d = min_d.min(rel.date);
        max_d = max_d.max(rel.date);
    }
    (min_d, max_d)
}

/// Aligns a non-empty cumulative time series to the unified `[min_date, max_date]` calendar range:
/// - Left edge: prepends `(min_date, 0)` when the first sample starts after `min_date` and left-zero padding applies (always for stars; for secondary only if its first value is `0`);
/// - Right edge: extends the final cumulative value flat to `max_date` to eliminate trailing gaps between axes.
pub(crate) fn align_series_to_bounds(
    series: &NonEmptyPoints,
    min_date: NaiveDate,
    max_date: NaiveDate,
    pad_left_zero: bool,
) -> Vec<DailyPoint> {
    let raw = series.as_inner();
    let first = first_point(series);
    let mut out = Vec::with_capacity(raw.len() + 2);
    if first.date > min_date && (pad_left_zero || first.value == 0) {
        out.push(DailyPoint {
            date: min_date,
            value: 0,
        });
    }
    out.extend_from_slice(raw);
    if let Some(&last) = out.last()
        && last.date < max_date
    {
        out.push(DailyPoint {
            date: max_date,
            value: last.value,
        });
    }
    out
}

/// Maps non-empty daily samples proportionally by calendar date onto [`SvgPoint`] ([`fy_refine::subset::float::RationalF64`]) canvas pixel coordinates.
#[allow(clippy::too_many_arguments)]
pub(crate) fn map_series_to_points(
    series: &NonEmptyPoints,
    min_date: NaiveDate,
    max_date: NaiveDate,
    x0: f64,
    plot_w: f64,
    y0: f64,
    plot_h: f64,
    axis: &LinearAxis,
) -> Vec<(SvgPoint, u64)> {
    let span = max_date.days_since(min_date);
    if span <= 0 {
        let v = last_point(series).value;
        let y = axis.map_y(v as f64, y0, plot_h);
        return vec![
            (SvgPoint::new(x0, y), v),
            (SvgPoint::new(x0 + plot_w, y), v),
        ];
    }
    let span_f = span as f64;
    let mut pts: Vec<(SvgPoint, u64)> = series
        .as_inner()
        .iter()
        .map(|p| {
            let ratio = ((p.date.days_since(min_date) as f64) / span_f).clamp(0.0, 1.0);
            let x = x0 + ratio * plot_w;
            let y = axis.map_y(p.value as f64, y0, plot_h);
            (SvgPoint::new(x, y), p.value)
        })
        .collect();
    if pts.len() == 1 {
        let (pt, v) = pts[0];
        if pt.x_f64() < x0 + plot_w - 1e-6 {
            pts.push((SvgPoint::new(x0 + plot_w, pt.y_f64()), v));
        }
    }
    pts
}

/// Builds a step-line SVG `path` and returns its exact total path length for CSS `stroke-dashoffset`.
#[must_use]
pub(crate) fn build_step_path(pts: &[(SvgPoint, u64)]) -> (String, f64) {
    let Some(&(first, _)) = pts.first() else {
        return (String::new(), 0.0);
    };
    let mut d = format!("M {} {}", fmt_svg_coord(first.x), fmt_svg_coord(first.y));
    let mut total_len = 0.0_f64;
    for win in pts.windows(2) {
        let (p1, _) = win[0];
        let (p2, _) = win[1];
        total_len += (p2.x_f64() - p1.x_f64()).abs() + (p2.y_f64() - p1.y_f64()).abs();
        let _ = write!(d, " H {} V {}", fmt_svg_coord(p2.x), fmt_svg_coord(p2.y));
    }
    (d, *svg_coord(total_len).as_base())
}

/// Builds a non-uniform monotone cubic Hermite Bézier path (Fritsch-Butland weighted harmonic mean tangents):
/// satisfies the Fritsch-Carlson monotonicity condition (`|m_i| < 3 * |s|`) for any positive step spacing, preventing X-axis backtracking and overshoot on flat tails,
/// while validating all control and anchor points via [`SvgPoint`] so `NaN`/`inf`/`-0.0` are never emitted.
#[must_use]
fn build_smooth_path(pts: &[(SvgPoint, u64)], y_min: f64, y_max: f64) -> String {
    let Some(&(first, _)) = pts.first() else {
        return String::new();
    };
    let n = pts.len();
    let mut d = format!("M {} {}", fmt_svg_coord(first.x), fmt_svg_coord(first.y));
    if n == 1 {
        return d;
    }

    let mut dx = vec![0.0_f64; n - 1];
    let mut sec = vec![0.0_f64; n - 1];
    for i in 0..(n - 1) {
        let span = pts[i + 1].0.x_f64() - pts[i].0.x_f64();
        dx[i] = span;
        sec[i] = if span > 1e-6 {
            (pts[i + 1].0.y_f64() - pts[i].0.y_f64()) / span
        } else {
            0.0
        };
    }

    let mut tangents = vec![0.0_f64; n];
    tangents[0] = sec[0];
    tangents[n - 1] = sec[n - 2];
    for i in 1..(n - 1) {
        let s_prev = sec[i - 1];
        let s_next = sec[i];
        if s_prev * s_next <= 0.0 || dx[i - 1] <= 1e-6 || dx[i] <= 1e-6 {
            tangents[i] = 0.0;
        } else {
            let w1 = 2.0 * dx[i] + dx[i - 1];
            let w2 = dx[i] + 2.0 * dx[i - 1];
            let denom = w1 / s_prev + w2 / s_next;
            tangents[i] = if denom.is_finite() && denom.abs() > 1e-12 {
                (w1 + w2) / denom
            } else {
                0.0
            };
        }
    }

    for i in 0..(n - 1) {
        if dx[i] <= 1e-6 {
            continue;
        }
        let p1 = pts[i].0;
        let p2 = pts[i + 1].0;
        let step = dx[i] / 3.0;
        let c1 = SvgPoint::new(
            p1.x_f64() + step,
            (p1.y_f64() + tangents[i] * step).clamp(y_min, y_max),
        );
        let c2 = SvgPoint::new(
            p2.x_f64() - step,
            (p2.y_f64() - tangents[i + 1] * step).clamp(y_min, y_max),
        );
        let _ = write!(
            d,
            " C {} {}, {} {}, {} {}",
            fmt_svg_coord(c1.x),
            fmt_svg_coord(c1.y),
            fmt_svg_coord(c2.x),
            fmt_svg_coord(c2.y),
            fmt_svg_coord(p2.x),
            fmt_svg_coord(p2.y)
        );
    }
    d
}
