//! Single-repository SVG renderer: step-area chart, milestone pills, top release track, optional aligned dual Y-axes, and native two-tone pill badges.

use std::fmt::Write as _;

use crate::config::{HeaderStyle, Lang, Theme};
use crate::date::NaiveDate;
use crate::layout::milestone::place_milestones;
use crate::layout::nice::{LinearAxis, fmt_num};
use crate::layout::release::{ReleaseLayoutParams, select_releases};
use crate::layout::text::{
    MONO_FONT_STACK, PillBadgeMetrics, escape_xml, estimate_text_width, fits_single_row_header,
};
use crate::model::{DailyPoint, RepoHistory, SecondaryKind, SecondarySeries};
use crate::render::RenderOptions;
use crate::render::css::repo_animation_style;
use crate::render::theme::{CopyText, Palette};

/// Unified canvas width for single-repository charts (aligned with the organization board).
pub const REPO_CANVAS_W: f64 = 740.0;
const PLOT_X0: f64 = 64.0;
const PLOT_H: f64 = 176.0;
const BOTTOM_PAD: f64 = 42.0;

/// Renders a single-repository SVG string.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn render_repo_svg(
    history: &RepoHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    let pal = Palette::for_theme(theme, &options.colors);
    let copy = CopyText::for_lang(lang);
    let uid = format!("{}-{}", theme.file_slug(), lang.file_slug());

    // Normalize the star series (fall back to a 0-star point for empty repos to prevent division by zero or NaN)
    let stars: Vec<DailyPoint> = if history.stars.is_empty() {
        vec![DailyPoint {
            date: history.updated_at,
            value: 0,
        }]
    } else {
        history.stars.clone()
    };

    let secondary = history
        .secondary
        .as_ref()
        .filter(|s| s.kind != SecondaryKind::None && !s.points.is_empty());
    let has_second = secondary.is_some();

    let star_max = stars.last().map_or(0, |p| p.value);
    let sec_max = secondary.map_or(0, SecondarySeries::latest_value);
    let rel_count = history.releases.len();

    let star_val_str = fmt_num(star_max as f64);
    let sec_val_str = fmt_num(sec_max as f64);
    let rel_val_str = rel_count.to_string();
    let sec_badge_lbl = secondary.map_or("", |s| s.badge_label(lang.is_zh()));

    let star_legend_text = format!("{} {star_val_str}", copy.legend_stars);
    let sec_legend_text = if has_second {
        format!("{sec_badge_lbl} {sec_val_str}")
    } else {
        String::new()
    };
    let rel_legend_text = format!("{rel_count} {}", copy.legend_releases_unit);

    // Measure the right-hand header metric cluster width and decide single-row vs. wrapped layout
    let badge_gap = 8.0_f64;
    let b_star_m = PillBadgeMetrics::measure(copy.badge_stars, &star_val_str, true);
    let b_sec_m = if has_second {
        PillBadgeMetrics::measure(sec_badge_lbl, &sec_val_str, true)
    } else {
        PillBadgeMetrics {
            left_w: 0.0,
            right_w: 0.0,
            total_w: 0.0,
            text_start: 0.0,
        }
    };
    let b_rel_m = PillBadgeMetrics::measure(copy.badge_releases, &rel_val_str, true);
    let badges_cluster_w = b_star_m.total_w
        + if has_second {
            badge_gap + b_sec_m.total_w
        } else {
            0.0
        }
        + if rel_count > 0 {
            badge_gap + b_rel_m.total_w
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

    let cluster_w = match options.header_style {
        HeaderStyle::Badges => badges_cluster_w,
        HeaderStyle::Legend => legend_cluster_w,
    };
    let single_row = fits_single_row_header(&history.repo, cluster_w, REPO_CANVAS_W);

    let y0 = if single_row { 80.0 } else { 98.0 };
    let plot_w = if has_second { 604.0 } else { 644.0 };
    let canvas_h = y0 + PLOT_H + BOTTOM_PAD;

    // Compute the unified calendar date domain and align both cumulative series to [min_date, max_date]
    let (min_date, max_date) = compute_date_bounds(&stars, secondary.map(|s| s.points.as_slice()));
    let aligned_stars = align_series_to_bounds(&stars, min_date, max_date, true);
    let aligned_sec =
        secondary.map(|s| align_series_to_bounds(&s.points, min_date, max_date, false));
    let star_axis = LinearAxis::nice(star_max, 4);
    let sec_axis = LinearAxis::nice(sec_max, 4);

    // Map the star and optional secondary series to canvas pixel points (a single point spans start to end horizontally for clarity)
    let star_pts = map_series_to_points(
        &aligned_stars,
        min_date,
        max_date,
        PLOT_X0,
        plot_w,
        y0,
        PLOT_H,
        &star_axis,
    );
    let sec_pts = aligned_sec.as_deref().map(|pts| {
        map_series_to_points(
            pts, min_date, max_date, PLOT_X0, plot_w, y0, PLOT_H, &sec_axis,
        )
    });

    // Curate release tags and run four-way milestone collision avoidance
    let rel_sel = select_releases(
        &history.releases,
        &aligned_stars,
        ReleaseLayoutParams {
            min_date,
            max_date,
            x0: PLOT_X0,
            plot_w,
            max_tags: options.max_release_tags.max(1),
            min_dx: 76.0,
        },
    );
    let milestones = place_milestones(&star_pts, PLOT_X0, y0, plot_w, PLOT_H);

    // Build SVG paths and compute exact stroke length
    let (star_step_d, star_path_len) = build_step_path(&star_pts);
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

    // Build the header markup and extra <defs> (pill badge clipPaths)
    let mut extra_defs = String::new();
    let mut header_svg = String::new();
    let escaped_repo = escape_xml(&history.repo);

    match options.header_style {
        HeaderStyle::Badges => {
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

            let y_badge = if single_row { 16.0 } else { 42.0 };
            let title_y = if single_row { 31.0 } else { 29.0 };
            let mut x_cursor = if single_row {
                REPO_CANVAS_W - 24.0 - badges_cluster_w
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
                &star_val_str,
                &pal.star_badge_bg,
                &pal.badge_left_bg,
                &pal.badge_left_fg,
                &pal.border,
                Some(&icon_star),
            );
            extra_defs.push_str(&d1);
            header_svg.push_str(&b1);
            x_cursor += b_star_m.total_w + badge_gap;

            if has_second {
                let (d2, b2) = render_pill_badge(
                    &format!("fy-cp-d-{uid}"),
                    x_cursor,
                    y_badge,
                    sec_badge_lbl,
                    &sec_val_str,
                    &pal.sec_badge_bg,
                    &pal.badge_left_bg,
                    &pal.badge_left_fg,
                    &pal.border,
                    Some(&icon_dl),
                );
                extra_defs.push_str(&d2);
                header_svg.push_str(&b2);
                x_cursor += b_sec_m.total_w + badge_gap;
            }

            if rel_count > 0 {
                let (d3, b3) = render_pill_badge(
                    &format!("fy-cp-r-{uid}"),
                    x_cursor,
                    y_badge,
                    copy.badge_releases,
                    &rel_val_str,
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
            if single_row {
                let y_row = 31.0;
                let mut cursor_x = REPO_CANVAS_W - 24.0;
                let _ = write!(
                    header_svg,
                    r#"<text x="24" y="{y_row:.0}" fill="{}" font-size="13.5" font-weight="700">{escaped_repo}</text>"#,
                    pal.fg
                );

                if rel_count > 0 {
                    let rel_x = cursor_x;
                    cursor_x -= rel_item_w + dot_gap;
                    let dot_x = cursor_x;
                    cursor_x -= dot_gap;
                    let _ = write!(
                        header_svg,
                        r#"<text x="{dot_x:.1}" y="{y_row:.0}" text-anchor="middle" fill="{}" font-size="12">·</text><text x="{rel_x:.1}" y="{y_row:.0}" text-anchor="end" fill="{}" font-size="12">{}</text>"#,
                        pal.border,
                        pal.sub,
                        escape_xml(&rel_legend_text)
                    );
                }

                if has_second {
                    let sec_start = cursor_x - sec_item_w;
                    let _ = write!(
                        header_svg,
                        r#"<line x1="{sec_start:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{}" stroke-width="2.2" stroke-dasharray="4 3"/><text x="{:.1}" y="{y_row:.0}" fill="{}" font-size="12">{}</text>"#,
                        y_row - 4.0,
                        sec_start + 14.0,
                        y_row - 4.0,
                        pal.sec_primary,
                        sec_start + 20.0,
                        pal.sub,
                        escape_xml(&sec_legend_text)
                    );
                    cursor_x = sec_start - item_gap;
                }

                let star_start = cursor_x - star_item_w;
                let _ = write!(
                    header_svg,
                    r#"<rect x="{star_start:.1}" y="{:.1}" width="12" height="3.5" rx="1.5" fill="{}"/><text x="{:.1}" y="{y_row:.0}" fill="{}" font-size="12">{}</text>"#,
                    y_row - 6.0,
                    pal.star_primary,
                    star_start + 18.0,
                    pal.sub,
                    escape_xml(&star_legend_text)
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
                        escape_xml(&rel_legend_text)
                    );
                }
                let _ = write!(
                    header_svg,
                    r#"<rect x="24" y="43" width="12" height="3.5" rx="1.5" fill="{}"/><text x="42" y="49" fill="{}" font-size="12">{}</text>"#,
                    pal.star_primary,
                    pal.sub,
                    escape_xml(&star_legend_text)
                );
                if has_second {
                    let sec_x = 24.0 + star_item_w + item_gap;
                    let _ = write!(
                        header_svg,
                        r#"<line x1="{sec_x:.1}" y1="45" x2="{:.1}" y2="45" stroke="{}" stroke-width="2.2" stroke-dasharray="4 3"/><text x="{:.1}" y="49" fill="{}" font-size="12">{}</text>"#,
                        sec_x + 14.0,
                        pal.sec_primary,
                        sec_x + 20.0,
                        pal.sub,
                        escape_xml(&sec_legend_text)
                    );
                }
            }
        }
    }

    // Assemble the complete SVG document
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

    // Horizontal gridlines and left Y-axis ticks (with grid-aligned right Y-axis ticks)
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
        if has_second && let Some(&sec_tick) = sec_axis.ticks.get(idx) {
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

    // Subtle 3px tick marks along the X-axis baseline for every release
    for &rx in &rel_sel.all_ticks {
        let _ = write!(
            svg,
            r#"<line x1="{rx:.1}" y1="{:.1}" x2="{rx:.1}" y2="{:.1}" stroke="{}" stroke-opacity="0.32" stroke-width="1"/>"#,
            y0 + PLOT_H,
            y0 + PLOT_H + 3.0,
            pal.sec_primary
        );
    }

    // Curated release pills on the top track and dashed vertical drop lines
    for (idx, rel) in rel_sel.chosen.iter().enumerate() {
        let delay = 0.35 + (idx as f64) * 0.10;
        let pop_cls = if options.no_animate {
            ""
        } else {
            r#" class="fy-pop""#
        };
        let pop_style = if options.no_animate {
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

    // Primary series: star step-area gradient fill and stroked step polyline
    let fade_area_attr = if options.no_animate {
        ""
    } else {
        r#" class="fy-fade" style="--delay:0.45s""#
    };
    let draw_line_attr = if options.no_animate {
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

    // Optional secondary series: forest-green smooth dashed curve (no heavy area fill)
    if let Some(pts) = sec_pts
        && !pts.is_empty()
    {
        let smooth_d = build_smooth_path(&pts, y0, y0 + PLOT_H);
        let sec_last = pts[pts.len() - 1];
        let sec_fade = if options.no_animate {
            ""
        } else {
            r#" class="fy-fade" style="--delay:0.65s""#
        };
        let sec_dot_fade = if options.no_animate {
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

    // Milestone callout pills
    for (idx, m) in milestones.iter().enumerate() {
        let delay = 0.75 + (idx as f64) * 0.18;
        let cx = m.bx + m.width / 2.0;
        let line_y2 = if m.by > m.y { m.by } else { m.by + m.height };
        let pop_attr = if options.no_animate {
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

    // Subtle breathing pulse halo on the final data point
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

    // Bottom X-axis start/middle/end date labels (YYYY-MM)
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

    svg.push_str("</svg>\n");
    svg
}

/// Renders a native two-tone pill badge, returning `(clip_path_def, body_svg)`.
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

/// Computes the unified start and end calendar dates across primary and optional secondary series.
pub(crate) fn compute_date_bounds(
    primary: &[DailyPoint],
    secondary: Option<&[DailyPoint]>,
) -> (NaiveDate, NaiveDate) {
    let mut min_d = primary[0].date;
    let mut max_d = primary[primary.len() - 1].date;
    if let Some(sec) = secondary
        && !sec.is_empty()
    {
        min_d = min_d.min(sec[0].date);
        max_d = max_d.max(sec[sec.len() - 1].date);
    }
    (min_d, max_d)
}

/// Maps daily data points onto canvas pixel coordinates `(x, y, value)` proportional to calendar time.
/// Aligns a cumulative time series to the unified chart calendar range `[min_date, max_date]`:
/// - Left edge: prepends `(min_date, 0)` when the first point starts after `min_date` and zero-padding
///   applies (always true for primary stars, and for secondary series when the initial value is `0`);
/// - Right edge: extends the latest cumulative value flat to `max_date` so both curves terminate flush
///   at the right plot boundary.
pub(crate) fn align_series_to_bounds(
    series: &[DailyPoint],
    min_date: NaiveDate,
    max_date: NaiveDate,
    pad_left_zero: bool,
) -> Vec<DailyPoint> {
    if series.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(series.len() + 2);
    if series[0].date > min_date && (pad_left_zero || series[0].value == 0) {
        out.push(DailyPoint {
            date: min_date,
            value: 0,
        });
    }
    out.extend_from_slice(series);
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn map_series_to_points(
    series: &[DailyPoint],
    min_date: NaiveDate,
    max_date: NaiveDate,
    x0: f64,
    plot_w: f64,
    y0: f64,
    plot_h: f64,
    axis: &LinearAxis,
) -> Vec<(f64, f64, u64)> {
    if series.is_empty() {
        return Vec::new();
    }
    let span = max_date.days_since(min_date);
    if span <= 0 {
        let v = series[series.len() - 1].value;
        let y = axis.map_y(v as f64, y0, plot_h);
        return vec![(x0, y, v), (x0 + plot_w, y, v)];
    }
    let span_f = span as f64;
    let mut pts: Vec<(f64, f64, u64)> = series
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

/// Builds a stepped SVG `path` string and returns its exact total path length for CSS `stroke-dashoffset`.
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

/// Builds a non-uniform monotone cubic Hermite Bezier path (Fritsch-Carlson `monotoneX`):
/// prevents horizontal backtracking loops across uneven sampling intervals and avoids overshoot
/// on monotonic cumulative series and flat trailing tails.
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
