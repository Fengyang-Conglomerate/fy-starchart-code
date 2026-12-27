//! Single-repository SVG renderer: step area chart, milestone pills, header release track, optional aligned dual Y-axes, and native two-tone pill badges.

use std::fmt::Write as _;

use crate::config::{HeaderStyle, Lang, Theme};
use crate::date::NaiveDate;
use crate::layout::milestone::{PlacedMilestone, place_milestones};
use crate::layout::nice::{LinearAxis, fmt_num};
use crate::layout::release::{ReleaseLayoutParams, ReleaseSelection, select_releases};
use crate::layout::text::{
    MONO_FONT_STACK, PillBadgeMetrics, escape_xml, estimate_text_width, fits_single_row_header,
};
use crate::model::{DailyPoint, ReleaseEvent, RepoHistory, SecondaryKind, SecondarySeries};
use crate::refined::{NonEmptyPoints, first_point, last_point};
use crate::render::RenderOptions;
use crate::render::css::repo_animation_style;
use crate::render::theme::{CopyText, Palette};

/// Unified single-repository canvas width (aligned with the dual-panel organization overview).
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
    let uid = format!("{}-{}", theme.file_slug(), lang.file_slug());

    let stars: Vec<DailyPoint> = if history.stars.is_empty() {
        vec![DailyPoint {
            date: history.updated_at,
            value: 0,
        }]
    } else {
        history.stars.clone()
    };
    let Ok(stars_ref) = NonEmptyPoints::try_from_ref(&stars) else {
        return String::new();
    };
    let secondary = history
        .secondary
        .as_ref()
        .filter(|s| s.kind != SecondaryKind::None && !s.points.is_empty());
    let sec_ref = secondary.and_then(|s| NonEmptyPoints::try_from_ref(&s.points).ok());

    let star_latest = last_point(stars_ref).value;
    let star_peak = stars.iter().map(|p| p.value).max().unwrap_or(0);
    let sec_latest = secondary.map_or(0, SecondarySeries::latest_value);
    let sec_peak = secondary
        .and_then(|s| s.points.iter().map(|p| p.value).max())
        .unwrap_or(0);
    let rel_count = history.releases.len();

    let header = measure_repo_header(
        &history.repo,
        star_latest,
        sec_latest,
        rel_count,
        secondary.map(|s| s.badge_label(lang.is_zh())),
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
    let sec_pts = aligned_sec.as_deref().and_then(|pts| {
        NonEmptyPoints::try_from_ref(pts).ok().map(|non_empty| {
            map_series_to_points(
                non_empty, min_date, max_date, PLOT_X0, plot_w, y0, PLOT_H, &sec_axis,
            )
        })
    });

    let rel_sel = select_releases(
        &history.releases,
        &aligned_stars,
        ReleaseLayoutParams {
            min_date,
            max_date,
            x0: PLOT_X0,
            plot_w,
            max_tags: options.max_release_tags,
            min_dx: 76.0,
        },
    );
    let milestones = place_milestones(&star_pts, PLOT_X0, y0, plot_w, PLOT_H);

    assemble_repo_svg(
        &escape_xml(&history.repo),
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
    escaped_repo: &str,
    uid: &str,
    header: &RepoHeaderLayout,
    y0: f64,
    plot_w: f64,
    canvas_h: f64,
    star_axis: &LinearAxis,
    sec_axis: Option<&LinearAxis>,
    star_pts: &[(f64, f64, u64)],
    sec_pts: Option<&[(f64, f64, u64)]>,
    rel_sel: &ReleaseSelection,
    milestones: &[PlacedMilestone],
    date_bounds: (NaiveDate, NaiveDate),
    rel_count: usize,
    options: &RenderOptions,
    copy: CopyText,
    pal: &Palette,
) -> String {
    let (star_step_d, star_path_len) = build_step_path(star_pts);
    let dash_len = (star_path_len * 1.10).ceil().max(120.0);
    let first_x = star_pts.first().map_or(PLOT_X0, |p| p.0);
    let last_pt = star_pts
        .last()
        .copied()
        .unwrap_or((PLOT_X0 + plot_w, y0 + PLOT_H, 0));
    let star_area_d = format!(
        "{star_step_d} L {:.1} {:.1} L {:.1} {:.1} Z",
        last_pt.0,
        y0 + PLOT_H,
        first_x,
        y0 + PLOT_H
    );

    let (extra_defs, header_svg) = render_repo_header(
        escaped_repo,
        uid,
        sec_axis.is_some(),
        rel_count,
        header,
        pal,
        copy,
        options.header_style,
    );

    let mut svg = String::with_capacity(8192);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {REPO_CANVAS_W:.0} {canvas_h:.0}" width="{REPO_CANVAS_W:.0}" height="{canvas_h:.0}" font-family="{MONO_FONT_STACK}" role="img" aria-label="{escaped_repo} star history">"#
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
        dash_len,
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
    escaped_repo: &str,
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

            let _ = write!(
                header_svg,
                r#"<text x="24" y="{title_y:.0}" fill="{}" font-size="13.5" font-weight="700">{escaped_repo}</text>"#,
                pal.fg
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
                escaped_repo,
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
    escaped_repo: &str,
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
            r#"<text x="24" y="{y_row:.0}" fill="{}" font-size="13.5" font-weight="700">{escaped_repo}</text>"#,
            pal.fg
        );

        if rel_count > 0 {
            let rel_x = cursor_x;
            cursor_x -= header.rel_item_w + dot_gap;
            let dot_x = cursor_x;
            cursor_x -= dot_gap;
            let _ = write!(
                header_svg,
                r#"<text x="{dot_x:.1}" y="{y_row:.0}" text-anchor="middle" fill="{}" font-size="12">·</text><text x="{rel_x:.1}" y="{y_row:.0}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
                pal.border,
                pal.sub,
                escape_xml(&header.rel_legend_text)
            );
        }

        if has_second {
            let sec_start = cursor_x - header.sec_item_w;
            let _ = write!(
                header_svg,
                r#"<line x1="{sec_start:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{}" stroke-width="2.2" stroke-dasharray="4 3"/><text x="{:.1}" y="{y_row:.0}" fill="{}" font-size="12">{}</text>"#,
                y_row - 4.0,
                sec_start + 14.0,
                y_row - 4.0,
                pal.sec_primary,
                sec_start + 20.0,
                pal.sub,
                escape_xml(&header.sec_legend_text)
            );
            cursor_x = sec_start - item_gap;
        }

        let star_start = cursor_x - header.star_item_w;
        let _ = write!(
            header_svg,
            r#"<rect x="{star_start:.1}" y="{:.1}" width="12" height="3.5" rx="1.5" fill="{}"/><text x="{:.1}" y="{y_row:.0}" fill="{}" font-size="12">{}</text>"#,
            y_row - 6.0,
            pal.star_primary,
            star_start + 18.0,
            pal.sub,
            escape_xml(&header.star_legend_text)
        );
    } else {
        let _ = write!(
            header_svg,
            r#"<text x="24" y="29" fill="{}" font-size="13.5" font-weight="700">{escaped_repo}</text>"#,
            pal.fg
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
                r#"<line x1="{sec_x:.1}" y1="45" x2="{:.1}" y2="45" stroke="{}" stroke-width="2.2" stroke-dasharray="4 3"/><text x="{:.1}" y="49" fill="{}" font-size="12">{}</text>"#,
                sec_x + 14.0,
                pal.sec_primary,
                sec_x + 20.0,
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
    for (idx, &tick_val) in star_axis.ticks.iter().enumerate() {
        let y = star_axis.map_y(tick_val, y0, PLOT_H);
        let style_attr = if idx == 0 {
            r#"stroke-width="1.2""#
        } else {
            r#"stroke-dasharray="3 4""#
        };
        let _ = write!(
            svg,
            r#"<line x1="{PLOT_X0:.0}" y1="{y:.1}" x2="{:.0}" y2="{y:.1}" stroke="{}" {style_attr}/>"#,
            PLOT_X0 + plot_w,
            pal.grid
        );
        let _ = write!(
            svg,
            r#"<text x="{:.0}" y="{:.1}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
            PLOT_X0 - 10.0,
            y + 4.0,
            pal.sub,
            fmt_num(tick_val)
        );
        if let Some(s_axis) = sec_axis
            && let Some(&sec_tick) = s_axis.ticks.get(idx)
        {
            let _ = write!(
                svg,
                r#"<text x="{:.0}" y="{:.1}" text-anchor="start" fill="{}" font-size="12">{}</text>"#,
                PLOT_X0 + plot_w + 10.0,
                y + 4.0,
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
    for &rx in &rel_sel.all_ticks {
        let _ = write!(
            svg,
            r#"<line x1="{rx:.1}" y1="{:.1}" x2="{rx:.1}" y2="{:.1}" stroke="{}" stroke-opacity="0.32" stroke-width="1"/>"#,
            y0 + PLOT_H,
            y0 + PLOT_H + 3.0,
            pal.sec_primary
        );
    }

    for (idx, rel) in rel_sel.chosen.iter().enumerate() {
        let delay = 0.35 + (idx as f64) * 0.10;
        let pop_cls = if no_animate { "" } else { r#" class="fy-pop""# };
        let pop_style = if no_animate {
            String::new()
        } else {
            format!(r#" style="--delay:{delay:.2}s""#)
        };
        let _ = write!(
            svg,
            r#"<g{pop_cls}{pop_style}><line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{}" stroke-width="1" stroke-dasharray="2 3" opacity="0.38"/><rect x="{:.1}" y="{:.1}" width="{:.1}" height="19" rx="5" fill="{}" stroke="{}" stroke-width="0.9"/><text x="{:.1}" y="{:.1}" text-anchor="middle" fill="{}" font-size="12">{}</text></g>"#,
            rel.anchor_x,
            y0 - 6.0,
            rel.anchor_x,
            y0 + PLOT_H,
            pal.sec_primary,
            rel.x - rel.width / 2.0,
            y0 - 26.0,
            rel.width,
            pal.sec_pill_bg,
            pal.sec_primary,
            rel.x,
            y0 - 12.5,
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
    sec_pts: Option<&[(f64, f64, u64)]>,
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
        format!(r#" class="fy-draw" style="--dash-len:{dash_len:.0};--delay:0.05s""#)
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
        && !pts.is_empty()
    {
        let smooth_d = build_smooth_path(pts, y0, y0 + PLOT_H);
        let sec_last = pts[pts.len() - 1];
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
            r#"<path d="{smooth_d}" fill="none" stroke="{}" stroke-width="2" stroke-dasharray="6 4" stroke-linecap="round"{sec_fade}/><circle cx="{:.1}" cy="{:.1}" r="3.5" fill="{}"{sec_dot_fade}/>"#,
            pal.sec_primary, sec_last.0, sec_last.1, pal.sec_primary
        );
    }
}

fn render_repo_milestones(
    svg: &mut String,
    milestones: &[PlacedMilestone],
    last_pt: (f64, f64, u64),
    no_animate: bool,
    pal: &Palette,
) {
    for (idx, m) in milestones.iter().enumerate() {
        let delay = 0.75 + (idx as f64) * 0.18;
        let cx = m.bx + m.width / 2.0;
        let line_y2 = if m.by > m.y { m.by } else { m.by + m.height };
        let pop_attr = if no_animate {
            String::new()
        } else {
            format!(r#" class="fy-pop" style="--delay:{delay:.2}s""#)
        };
        let _ = write!(
            svg,
            r#"<g{pop_attr}><line x1="{:.1}" y1="{:.1}" x2="{cx:.1}" y2="{line_y2:.1}" stroke="{}" stroke-width="1.1" stroke-dasharray="2 2" opacity="0.8"/><circle cx="{:.1}" cy="{:.1}" r="4.3" fill="{}" stroke="{}" stroke-width="2.2"/><rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.0}" rx="10" fill="{}" stroke="{}" stroke-width="1"/><text x="{cx:.1}" y="{:.1}" text-anchor="middle" fill="{}" font-size="12" font-weight="600">{}</text></g>"#,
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

    if !no_animate {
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
}

fn render_repo_x_axis(
    svg: &mut String,
    min_date: NaiveDate,
    max_date: NaiveDate,
    y0: f64,
    plot_w: f64,
    pal: &Palette,
) {
    let center_date = min_date.add_days(max_date.days_since(min_date) / 2);
    let y_date = y0 + PLOT_H + 26.0;
    let _ = write!(
        svg,
        r#"<text x="{PLOT_X0:.0}" y="{y_date:.0}" fill="{}" font-size="12">{}</text>"#,
        pal.sub,
        min_date.format_ym()
    );
    if max_date.days_since(min_date) >= 45 {
        let _ = write!(
            svg,
            r#"<text x="{:.1}" y="{y_date:.0}" text-anchor="middle" fill="{}" font-size="12">{}</text>"#,
            PLOT_X0 + plot_w / 2.0,
            pal.sub,
            center_date.format_ym()
        );
    }
    if max_date != min_date {
        let _ = write!(
            svg,
            r#"<text x="{:.0}" y="{y_date:.0}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
            PLOT_X0 + plot_w,
            pal.sub,
            max_date.format_ym()
        );
    }
}

/// Draws a native two-tone pill badge, returning `(clip_path_def, body_svg)`.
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
    let text_y = origin_y + 15.0;
    let label_cx = metrics.label_center_x(origin_x);
    let val_cx = metrics.value_center_x(origin_x);

    let def = format!(
        r#"<clipPath id="{id}"><rect x="{origin_x:.1}" y="{origin_y:.1}" width="{:.0}" height="{badge_h:.0}" rx="{radius:.0}"/></clipPath>"#,
        metrics.total_w
    );
    let icon_part = icon_svg.map_or_else(String::new, |ic| {
        format!(
            r#"<g transform="translate({:.1},{:.1})">{ic}</g>"#,
            origin_x + 8.0,
            origin_y + 5.0
        )
    });
    let body = format!(
        r##"<g clip-path="url(#{id})"><rect x="{origin_x:.1}" y="{origin_y:.1}" width="{:.0}" height="{badge_h:.0}" fill="{left_fill}"/><rect x="{:.1}" y="{origin_y:.1}" width="{:.0}" height="{badge_h:.0}" fill="{right_bg}"/>{icon_part}<text x="{label_cx:.1}" y="{text_y:.1}" text-anchor="middle" fill="{left_text_color}" font-size="12" font-weight="500">{}</text><text x="{val_cx:.1}" y="{text_y:.1}" text-anchor="middle" fill="#ffffff" font-size="12" font-weight="700">{}</text></g><rect x="{origin_x:.1}" y="{origin_y:.1}" width="{:.0}" height="{badge_h:.0}" rx="{radius:.0}" fill="none" stroke="{border_col}" stroke-width="0.8"/>"##,
        metrics.left_w,
        origin_x + metrics.left_w,
        metrics.right_w,
        escape_xml(label),
        escape_xml(value),
        metrics.total_w
    );
    (def, body)
}

/// Computes the unified calendar date span covering the non-empty primary series, optional non-empty secondary series, and all release dates.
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

/// Aligns a non-empty cumulative time series to the unified chart date span `[min_date, max_date]`:
/// - Left edge: prepends `(min_date, 0)` if the first point is after `min_date` and zero-padding applies (always for primary stars; only when starting at `0` for secondary series).
/// - Right edge: extends the latest cumulative value horizontally to `max_date` so dual-axis endpoints never leave trailing gaps.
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

/// Maps non-empty daily sample points proportionally along the calendar timeline to pixel coordinates `(x, y, value)`.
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
) -> Vec<(f64, f64, u64)> {
    let span = max_date.days_since(min_date);
    if span <= 0 {
        let v = last_point(series).value;
        let y = axis.map_y(v as f64, y0, plot_h);
        return vec![(x0, y, v), (x0 + plot_w, y, v)];
    }
    let span_f = span as f64;
    let mut pts: Vec<(f64, f64, u64)> = series
        .as_inner()
        .iter()
        .map(|p| {
            let ratio = ((p.date.days_since(min_date) as f64) / span_f).clamp(0.0, 1.0);
            let x = x0 + ratio * plot_w;
            let y = axis.map_y(p.value as f64, y0, plot_h);
            (x, y, p.value)
        })
        .collect();
    if pts.len() == 1 {
        let (_, y, v) = pts[0];
        pts.push((x0 + plot_w, y, v));
    }
    pts
}

/// Builds step-line SVG `path` commands and returns the exact total path length for CSS `stroke-dashoffset`.
#[must_use]
pub(crate) fn build_step_path(pts: &[(f64, f64, u64)]) -> (String, f64) {
    if pts.is_empty() {
        return (String::new(), 0.0);
    }
    let mut d = format!("M {:.1} {:.1}", pts[0].0, pts[0].1);
    let mut total_len = 0.0_f64;
    for win in pts.windows(2) {
        let (x1, y1, _) = win[0];
        let (x2, y2, _) = win[1];
        total_len += (x2 - x1).abs() + (y2 - y1).abs();
        let _ = write!(d, " H {x2:.1} V {y2:.1}");
    }
    (d, total_len)
}

/// Builds a monotone cubic Hermite Bezier path over a non-uniform timeline using Fritsch-Butland weighted harmonic mean tangents:
/// satisfies the Fritsch-Carlson monotonicity condition (`|m_i| < 3 * |s|`) for any positive step sequence, preventing X backtracking and overshoots on monotonic segments or flat tails.
#[must_use]
fn build_smooth_path(pts: &[(f64, f64, u64)], y_min: f64, y_max: f64) -> String {
    if pts.is_empty() {
        return String::new();
    }
    let n = pts.len();
    let mut d = format!("M {:.1} {:.1}", pts[0].0, pts[0].1);
    if n == 1 {
        return d;
    }

    let mut dx = vec![0.0_f64; n - 1];
    let mut sec = vec![0.0_f64; n - 1];
    for i in 0..(n - 1) {
        let span = pts[i + 1].0 - pts[i].0;
        dx[i] = span;
        sec[i] = if span.abs() > 1e-6 {
            (pts[i + 1].1 - pts[i].1) / span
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
        if s_prev * s_next <= 0.0 {
            tangents[i] = 0.0;
        } else {
            let w1 = 2.0 * dx[i] + dx[i - 1];
            let w2 = dx[i] + 2.0 * dx[i - 1];
            tangents[i] = (w1 + w2) / (w1 / s_prev + w2 / s_next);
        }
    }

    for i in 0..(n - 1) {
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let step = dx[i] / 3.0;
        let c1x = p1.0 + step;
        let c1y = (p1.1 + tangents[i] * step).clamp(y_min, y_max);
        let c2x = p2.0 - step;
        let c2y = (p2.1 - tangents[i + 1] * step).clamp(y_min, y_max);
        let _ = write!(
            d,
            " C {c1x:.1} {c1y:.1}, {c2x:.1} {c2y:.1}, {:.1} {:.1}",
            p2.0, p2.1
        );
    }
    d
}
