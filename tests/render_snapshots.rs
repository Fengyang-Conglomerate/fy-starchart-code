//! Snapshot tests for deterministic SVG rendering, theme/language matrices, edge-case fallbacks, and layout invariants.

use fy_starchart::config::{HeaderStyle, Lang, Theme};
use fy_starchart::date::NaiveDate;
use fy_starchart::model::{
    CountryStat, DailyPoint, HistorySnapshot, OrgHistory, ReleaseEvent, RepoHistory, SecondaryKind,
    SecondarySeries, sample_org_history, sample_repo_history,
};
use fy_starchart::refined::{parse_country_code, parse_hex_color};
use fy_starchart::render::{RenderOptions, render_org, render_repo, render_snapshot_batch};

#[test]
fn repo_svg_respects_spec_dimensions_palette_i18n_and_purity() {
    let mut dual = sample_repo_history(true);
    dual.repo = "Fengyang-Conglomerate/fy-core".into();
    let opts = RenderOptions::default();

    for theme in [Theme::Dark, Theme::Light] {
        for lang in [Lang::En, Lang::ZhCn] {
            let svg = render_repo(&dual, theme, lang, &opts);
            assert!(svg.starts_with("<svg "));
            assert!(svg.trim_end().ends_with("</svg>"));
            assert!(svg.contains(r#"viewBox="0 0 740 298""#));
            assert!(svg.contains("prefers-reduced-motion:reduce"));
            // Forbid any JS, external <image> tags, or internal algorithm jargon
            assert!(!svg.contains("<script"));
            assert!(!svg.contains("<image"));
            assert!(!svg.contains("Linear Nice"));
            assert!(!svg.contains("Nice Numbers"));
            assert!(!svg.contains("NaN"));
            // Repeated renders must be byte-for-byte deterministic
            let svg2 = render_repo(&dual, theme, lang, &opts);
            assert_eq!(svg, svg2);
        }
    }

    // Animated stylesheets must not hardcode opacity:0 / scaleX(0) / stroke-dashoffset on base classes so static renderers display the full final frame
    for animated_svg in [
        render_repo(&dual, Theme::Dark, Lang::En, &opts),
        render_org(&sample_org_history(), Theme::Light, Lang::ZhCn, &opts),
    ] {
        assert!(animated_svg.contains(" both}"));
        assert!(!animated_svg.contains(".fy-fade{opacity:0"));
        assert!(!animated_svg.contains(".fy-pop{opacity:0"));
        assert!(!animated_svg.contains(".fy-map{opacity:0"));
        assert!(!animated_svg.contains(
            ".fy-bar{transform-box:fill-box;transform-origin:left center;transform:scaleX(0)"
        ));
        assert!(!animated_svg.contains(".fy-draw{stroke-dasharray:"));
    }

    let dark_en = render_repo(&dual, Theme::Dark, Lang::En, &opts);
    assert!(dark_en.contains("#0d1117"));
    assert!(dark_en.contains("#f59e0b"));
    assert!(dark_en.contains("#3fb950"));
    assert!(dark_en.contains(">stars<"));
    assert!(dark_en.contains(">crates.io<"));
    assert!(dark_en.contains(">releases<"));

    let light_zh = render_repo(&dual, Theme::Light, Lang::ZhCn, &opts);
    assert!(light_zh.contains("#ffffff"));
    assert!(light_zh.contains("#d97706"));
    assert!(light_zh.contains("#2e7d32"));
    assert!(light_zh.contains(">星标<"));
    assert!(light_zh.contains(">版本<"));
}

#[test]
fn repo_svg_auto_wraps_ultra_long_repo_name_and_supports_legend_and_static_modes() {
    let mut long_repo = sample_repo_history(true);
    long_repo.repo =
        "Fengyang-Conglomerate/ultra-long-enterprise-repository-name-with-many-segments".into();

    let wrapped = render_repo(&long_repo, Theme::Dark, Lang::En, &RenderOptions::default());
    assert!(wrapped.contains(r#"viewBox="0 0 740 316""#));

    let legend_opts = RenderOptions {
        header_style: HeaderStyle::Legend,
        no_animate: true,
        ..RenderOptions::default()
    };
    let legend_svg = render_repo(
        &sample_repo_history(false),
        Theme::Light,
        Lang::En,
        &legend_opts,
    );
    assert!(!legend_svg.contains("<style>"));
    assert!(!legend_svg.contains("clipPath"));
    assert!(legend_svg.contains("Stars 1.4k"));
}

#[test]
fn repo_svg_handles_zero_star_and_single_point_edge_cases_safely() {
    let today = NaiveDate::from_ymd(2026, 12, 26).unwrap();
    let empty_repo = RepoHistory {
        repo: "Fengyang-Conglomerate/brand-new<repo>&1".into(),
        updated_at: today,
        stars: vec![],
        releases: vec![],
        secondary: None,
    };
    let svg = render_repo(
        &empty_repo,
        Theme::Dark,
        Lang::En,
        &RenderOptions::default(),
    );
    assert!(svg.contains("brand-new&lt;repo&gt;&amp;1"));
    assert!(!svg.contains("NaN"));
    assert!(!svg.contains("inf\""));
    assert!(!svg.contains("Infinity"));

    let single_pt = RepoHistory {
        repo: "owner/one".into(),
        updated_at: today,
        stars: vec![DailyPoint {
            date: today,
            value: 7,
        }],
        releases: vec![],
        secondary: None,
    };
    let svg_one = render_repo(
        &single_pt,
        Theme::Light,
        Lang::ZhCn,
        &RenderOptions::default(),
    );
    assert!(svg_one.contains(">7<"));
    assert!(!svg_one.contains("NaN"));
}

#[test]
fn org_svg_renders_dual_board_and_empty_geo_fallback() {
    let org = sample_org_history();
    let opts = RenderOptions::default();

    let en_dark = render_org(&org, Theme::Dark, Lang::En, &opts);
    assert!(en_dark.contains(r#"viewBox="0 0 740 320""#));
    assert!(en_dark.contains("★ 5,120"));
    assert!(en_dark.contains("12 Repos"));
    assert!(en_dark.contains("9 Regions"));
    assert!(en_dark.contains("CN 38%"));
    assert!(en_dark.contains("US 24%"));
    assert!(en_dark.contains("Updated daily"));
    assert!(!en_dark.contains("NaN"));

    let zh_light = render_org(&org, Theme::Light, Lang::ZhCn, &opts);
    assert!(zh_light.contains("开源星标总览"));
    assert!(zh_light.contains("12 个仓库"));
    assert!(zh_light.contains("每日自动更新"));

    // Gracefully fall back when no public geographic data is available
    let no_geo = OrgHistory {
        countries: vec![],
        ..org
    };
    let fallback = render_org(&no_geo, Theme::Dark, Lang::ZhCn, &opts);
    assert!(fallback.contains("暂无公开地区分布"));
    assert!(!fallback.contains("NaN"));
}

#[test]
fn batch_render_and_snapshot_roundtrip_work() {
    let dir = std::env::temp_dir().join(format!("fy_starchart_batch_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let snap = HistorySnapshot::Repo(sample_repo_history(true));
    let snap_path = dir.join("data/history.json");
    snap.save(&snap_path).unwrap();
    let reloaded = HistorySnapshot::load(&snap_path).unwrap();
    assert_eq!(reloaded, snap);

    let files = render_snapshot_batch(
        &reloaded,
        &dir.join("charts"),
        "star-chart",
        &[Lang::En, Lang::ZhCn],
        &[Theme::Dark, Theme::Light],
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(files.len(), 4);
    for f in &files {
        assert!(f.path.exists());
    }
    assert!(dir.join("charts/star-chart.en.dark.svg").exists());
    assert!(dir.join("charts/star-chart.en.light.svg").exists());
    assert!(dir.join("charts/star-chart.zh-CN.dark.svg").exists());
    assert!(dir.join("charts/star-chart.zh-CN.light.svg").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dual_axis_aligns_skewed_start_and_end_dates_and_renders_boundary_releases() {
    let d_start = NaiveDate::from_ymd(2026, 11, 23).unwrap();
    let d_star = NaiveDate::from_ymd(2026, 11, 30).unwrap();
    let d_dl_end = NaiveDate::from_ymd(2026, 12, 22).unwrap();
    let d_today = NaiveDate::from_ymd(2026, 12, 26).unwrap();

    let skewed = RepoHistory {
        repo: "Fengyang-Conglomerate/fy-refine-code".into(),
        updated_at: d_today,
        stars: vec![
            DailyPoint {
                date: d_star,
                value: 1,
            },
            DailyPoint {
                date: d_today,
                value: 1,
            },
        ],
        releases: vec![
            ReleaseEvent {
                tag: "v0.1.0".into(),
                date: d_start,
                prerelease: false,
            },
            ReleaseEvent {
                tag: "v0.2.0".into(),
                date: d_today,
                prerelease: false,
            },
        ],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: None,
            label_zh: None,
            packages: vec![],
            points: vec![
                DailyPoint {
                    date: d_start,
                    value: 38,
                },
                DailyPoint {
                    date: d_dl_end,
                    value: 50,
                },
            ],
        }),
    };

    let svg = render_repo(&skewed, Theme::Light, Lang::En, &RenderOptions::default());
    // Primary star curve starts at 0 from x=64.0 (2026-11-23) and extends to x=668.0
    assert!(svg.contains("M 64.0 256.0 H "));
    assert!(svg.contains("H 668.0 V "));
    // Secondary crates.io curve extends smoothly to the right edge x=668.0 with its endpoint dot aligned
    assert!(svg.contains(r#"<circle cx="668.0" cy=""#));
    // Both start and end boundary release pills are rendered
    assert!(svg.contains(">v0.1<"));
    assert!(svg.contains(">v0.2<"));
    assert!(svg.contains(">releases<"));
}

#[test]
fn repo_svg_legend_single_and_wrapped_with_dual_axis_and_short_span() {
    let d1 = NaiveDate::from_ymd(2026, 12, 1).unwrap();
    let d2 = NaiveDate::from_ymd(2026, 12, 15).unwrap();

    // 1. Short span (< 45 days, no midpoint tick) + single-row dual-axis legend + custom color overrides
    let short_dual = RepoHistory {
        repo: "org/short".into(),
        updated_at: d2,
        stars: vec![
            DailyPoint {
                date: d1,
                value: 10,
            },
            DailyPoint {
                date: d2,
                value: 60,
            },
        ],
        releases: vec![ReleaseEvent {
            tag: "v0.1.0".into(),
            date: d2,
            prerelease: false,
        }],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: None,
            label_zh: None,
            packages: vec![],
            points: vec![DailyPoint {
                date: d2,
                value: 120,
            }],
        }),
    };
    let mut legend_opts = RenderOptions {
        header_style: HeaderStyle::Legend,
        no_animate: false,
        max_release_tags: 6,
        ..RenderOptions::default()
    };
    legend_opts.colors.dark_primary = Some(parse_hex_color("#112233").unwrap());
    legend_opts.colors.dark_secondary = Some(parse_hex_color("#445566").unwrap());

    let single_row_legend = render_repo(&short_dual, Theme::Dark, Lang::En, &legend_opts);
    assert!(single_row_legend.contains(r#"viewBox="0 0 740 298""#));
    assert!(single_row_legend.contains("#112233"));
    assert!(single_row_legend.contains("#445566"));
    assert!(single_row_legend.contains("crates.io 120"));
    assert!(single_row_legend.contains("1 releases"));

    // 2. Ultra-long repo name + two-row wrapped dual-axis legend + releases
    let mut wrapped_dual = short_dual;
    wrapped_dual.repo =
        "Fengyang-Conglomerate/ultra-long-repository-name-triggering-legend-two-row-wrap".into();
    let wrapped_legend = render_repo(&wrapped_dual, Theme::Light, Lang::ZhCn, &legend_opts);
    assert!(wrapped_legend.contains(r#"viewBox="0 0 740 316""#));
    assert!(wrapped_legend.contains("1 版本"));
    assert!(wrapped_legend.contains("crates.io 120"));

    // 3. SecondaryKind::None with non-empty points should render as single-axis
    let ignored_sec = RepoHistory {
        repo: "org/none-sec".into(),
        updated_at: d2,
        stars: vec![DailyPoint { date: d1, value: 5 }],
        releases: vec![],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::None,
            label_en: None,
            label_zh: None,
            packages: vec![],
            points: vec![DailyPoint {
                date: d1,
                value: 999,
            }],
        }),
    };
    let single_axis = render_repo(
        &ignored_sec,
        Theme::Dark,
        Lang::En,
        &RenderOptions::default(),
    );
    assert!(!single_axis.contains("stroke-dasharray=\"6 4\""));
}

#[test]
fn org_svg_static_mode_long_name_empty_stars_and_country_summary_edges() {
    let today = NaiveDate::from_ymd(2026, 12, 26).unwrap();
    let static_opts = RenderOptions {
        no_animate: true,
        ..RenderOptions::default()
    };

    // 1. Static mode + ultra-long org name (truncated with ellipsis) + empty stars fallback + unsorted country list sorted automatically
    let long_org = OrgHistory {
        org: "an-extremely-long-enterprise-github-organization-identifier-name".into(),
        updated_at: today,
        repo_count: 150,
        stars: vec![],
        countries: vec![
            CountryStat::new(parse_country_code("US").unwrap(), 200),
            CountryStat::new(parse_country_code("CN").unwrap(), 500),
            CountryStat::new(parse_country_code("DE").unwrap(), 80),
            CountryStat::new(parse_country_code("JP").unwrap(), 50),
            CountryStat::new(parse_country_code("SG").unwrap(), 30),
            CountryStat::new(parse_country_code("GB").unwrap(), 20),
            CountryStat::new(parse_country_code("AU").unwrap(), 5),
        ],
        user_locations: std::collections::BTreeMap::new(),
    };
    let svg_static = render_org(&long_org, Theme::Dark, Lang::ZhCn, &static_opts);
    assert!(!svg_static.contains("<style>"));
    assert!(!svg_static.contains("fy-pulse"));
    assert!(!svg_static.contains("fy-bar"));
    assert!(!svg_static.contains("fy-map"));
    assert!(!svg_static.contains("开源星标总览"));
    assert!(svg_static.contains('…'));
    // Although CN is 2nd in input order, rendering sorts by count descending so CN appears leftmost (x=372)
    assert!(svg_static.contains(r##"<text x="372" y="274" fill="#e6edf3" font-size="12">CN "##));
    assert!(svg_static.contains("其他"));
    assert!(!svg_static.contains("NaN"));

    // 2. Single country with 100% share fills the full 92.0px bar width proportionally
    let single_country = OrgHistory {
        org: "solo-org".into(),
        updated_at: today,
        repo_count: 1,
        stars: vec![DailyPoint {
            date: today,
            value: 10,
        }],
        countries: vec![CountryStat::new(parse_country_code("CN").unwrap(), 10)],
        user_locations: std::collections::BTreeMap::new(),
    };
    let svg_solo = render_org(&single_country, Theme::Light, Lang::En, &static_opts);
    assert!(svg_solo.contains("CN 100%"));
    assert!(svg_solo.contains(r#"width="92.0" height="8" rx="4""#));

    // 3. Static org snapshot render with milestones (sample_org_history) covers the no_animate milestone branch
    let sample_static = render_org(&sample_org_history(), Theme::Light, Lang::En, &static_opts);
    assert!(!sample_static.contains("<style>"));
    assert!(sample_static.contains("500★"));
}

#[test]
fn repo_svg_scales_axis_by_true_peak_expands_early_release_bounds_and_supports_zero_release_tags() {
    let d_rel = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d_peak = NaiveDate::from_ymd(2026, 4, 1).unwrap();
    let d_end = NaiveDate::from_ymd(2026, 8, 1).unwrap();

    // Non-monotonic series dropping from peak 500 to latest 120, plus a historical release earlier than the first star
    let hist = RepoHistory {
        repo: "acme/non-monotonic".into(),
        updated_at: d_end,
        stars: vec![
            DailyPoint {
                date: d_peak,
                value: 500,
            },
            DailyPoint {
                date: d_end,
                value: 120,
            },
        ],
        releases: vec![ReleaseEvent {
            tag: "v0.1.0".into(),
            date: d_rel,
            prerelease: false,
        }],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Custom,
            label_en: Some("DAU".into()),
            label_zh: None,
            packages: vec![],
            points: vec![
                DailyPoint {
                    date: d_peak,
                    value: 1_000,
                },
                DailyPoint {
                    date: d_end,
                    value: 200,
                },
            ],
        }),
    };

    let svg = render_repo(&hist, Theme::Dark, Lang::En, &RenderOptions::default());
    // Header badges display the latest values (120 / 200), while axis bounds scale to the true peaks (500 / 1000 -> 800 / 2k)
    assert!(svg.contains(">120<"));
    assert!(svg.contains(">200<"));
    assert!(svg.contains(">800<"));
    assert!(svg.contains(">2k<"));
    // X-axis left bound extends back to the pre-first-star release date 2026-01
    assert!(svg.contains(">2026-01<"));

    // max_release_tags = 0 suppresses top-track release pills
    let no_rel_opts = RenderOptions {
        max_release_tags: 0,
        ..RenderOptions::default()
    };
    let svg_no_rel = render_repo(&hist, Theme::Dark, Lang::En, &no_rel_opts);
    assert!(!svg_no_rel.contains(">v0.1<"));
}

#[test]
fn render_repo_defends_unsorted_and_duplicate_series_without_nan() {
    let d1 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd(2026, 2, 1).unwrap();
    let d3 = NaiveDate::from_ymd(2026, 3, 1).unwrap();

    // Unsorted and duplicate-date inputs must never cause min_date > max_date or SVG NaN/-0.0
    let messy_repo = RepoHistory {
        repo: "acme/messy\x00\x07name".into(),
        updated_at: d3,
        stars: vec![
            DailyPoint {
                date: d3,
                value: 90,
            },
            DailyPoint {
                date: d1,
                value: 10,
            },
            DailyPoint {
                date: d2,
                value: 40,
            },
            DailyPoint {
                date: d2,
                value: 55,
            },
        ],
        releases: vec![
            ReleaseEvent {
                tag: "v0.1.0".into(),
                date: d2,
                prerelease: false,
            },
            ReleaseEvent {
                tag: "v0.1.1".into(),
                date: d2,
                prerelease: false,
            },
        ],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: None,
            label_zh: None,
            packages: vec![],
            points: vec![
                DailyPoint {
                    date: d3,
                    value: 500,
                },
                DailyPoint {
                    date: d1,
                    value: 100,
                },
                DailyPoint {
                    date: d2,
                    value: 250,
                },
                DailyPoint {
                    date: d2,
                    value: 300,
                },
            ],
        }),
    };
    let svg_repo = render_repo(
        &messy_repo,
        Theme::Dark,
        Lang::En,
        &RenderOptions::default(),
    );
    assert!(!svg_repo.contains("NaN"));
    assert!(!svg_repo.contains("inf\""));
    assert!(!svg_repo.contains(" inf "));
    assert!(!svg_repo.contains("Infinity"));
    assert!(!svg_repo.contains("-0.0"));
    assert!(!svg_repo.contains('\x00'));
    assert!(!svg_repo.contains('\x07'));
    assert!(svg_repo.contains("acme/messyname"));
}

#[test]
fn render_org_defends_unsorted_and_duplicate_series_without_nan() {
    let d1 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d3 = NaiveDate::from_ymd(2026, 3, 1).unwrap();
    let messy_org = OrgHistory {
        org: "acme".into(),
        updated_at: d3,
        repo_count: 2,
        stars: vec![
            DailyPoint {
                date: d3,
                value: 80,
            },
            DailyPoint {
                date: d1,
                value: 10,
            },
            DailyPoint {
                date: d1,
                value: 20,
            },
        ],
        countries: vec![],
        user_locations: std::collections::BTreeMap::new(),
    };
    let svg_org = render_org(
        &messy_org,
        Theme::Light,
        Lang::ZhCn,
        &RenderOptions::default(),
    );
    assert!(!svg_org.contains("NaN"));
    assert!(!svg_org.contains("inf\""));
    assert!(!svg_org.contains(" inf "));
    assert!(!svg_org.contains("Infinity"));
    assert!(!svg_org.contains("-0.0"));
    assert!(svg_org.contains("★ 80"));
}

#[test]
fn render_repo_truncates_ultra_long_name_dedups_x_axis_and_isolates_uids() {
    let d1 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd(2026, 2, 20).unwrap(); // 50-day span whose midpoint still falls in 2026-01

    let ultra_long = RepoHistory {
        repo: "ExtremelyLongOrganizationNameForLayoutStressTesting/an-equally-absurdly-long-repository-name-exceeding-ninety-five-characters".into(),
        updated_at: d2,
        stars: vec![
            DailyPoint { date: d1, value: 10 },
            DailyPoint { date: d2, value: 50 },
        ],
        releases: vec![ReleaseEvent {
            tag: "v1.0.0".into(),
            date: d2,
            prerelease: false,
        }],
        secondary: None,
    };

    let badges_svg = render_repo(
        &ultra_long,
        Theme::Dark,
        Lang::En,
        &RenderOptions::default(),
    );
    assert!(badges_svg.contains('…'));
    // 45-59 day spans must not duplicate 2026-01 at the midpoint (only one >2026-01< and one >2026-02<)
    assert_eq!(badges_svg.matches(">2026-01<").count(), 1);
    assert_eq!(badges_svg.matches(">2026-02<").count(), 1);

    let legend_opts = RenderOptions {
        header_style: HeaderStyle::Legend,
        ..RenderOptions::default()
    };
    let legend_svg = render_repo(&ultra_long, Theme::Dark, Lang::En, &legend_opts);
    assert!(legend_svg.contains('…'));
    assert!(legend_svg.contains("1 releases"));

    // Same-month span (2026-05-01..2026-05-25) uses MM-DD instead of repeating 2026-05 on both sides
    let same_month = RepoHistory {
        repo: "acme/same-month".into(),
        updated_at: NaiveDate::from_ymd(2026, 5, 25).unwrap(),
        stars: vec![
            DailyPoint {
                date: NaiveDate::from_ymd(2026, 5, 1).unwrap(),
                value: 3,
            },
            DailyPoint {
                date: NaiveDate::from_ymd(2026, 5, 25).unwrap(),
                value: 8,
            },
        ],
        releases: vec![],
        secondary: None,
    };
    let same_month_svg = render_repo(
        &same_month,
        Theme::Light,
        Lang::En,
        &RenderOptions::default(),
    );
    assert!(same_month_svg.contains(">05-01<"));
    assert!(same_month_svg.contains(">05-25<"));
    assert!(!same_month_svg.contains(">2026-05<"));

    // Distinct target repositories emit distinct SVG IDs to avoid inline collisions on the same page
    let other_repo = RepoHistory {
        repo: "acme/another-repo".into(),
        ..same_month
    };
    let other_svg = render_repo(
        &other_repo,
        Theme::Light,
        Lang::En,
        &RenderOptions::default(),
    );
    let id1 = same_month_svg
        .split("id=\"fy-sg-")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap();
    let id2 = other_svg
        .split("id=\"fy-sg-")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap();
    assert_ne!(id1, id2);
}

#[test]
fn render_org_filters_zero_countries_shows_sub_one_pct_and_harmonizes_custom_colors() {
    let today = NaiveDate::from_ymd(2026, 12, 27).unwrap();
    let org = OrgHistory {
        org: "acme".into(),
        updated_at: today,
        repo_count: 5,
        stars: vec![
            DailyPoint {
                date: today.add_days(-60),
                value: 100,
            },
            DailyPoint {
                date: today,
                value: 500,
            },
        ],
        countries: vec![
            CountryStat::new(parse_country_code("CN").unwrap(), 499),
            CountryStat::new(parse_country_code("US").unwrap(), 1), // 0.2% -> <1%
            CountryStat::new(parse_country_code("DE").unwrap(), 0), // Zero-count entries must not render bars
        ],
        user_locations: std::collections::BTreeMap::new(),
    };

    let mut custom_opts = RenderOptions::default();
    custom_opts.colors.dark_primary = Some(parse_hex_color("#3b82f6").unwrap());
    custom_opts.colors.light_primary = Some(parse_hex_color("#256").unwrap());
    custom_opts.colors.light_secondary = Some(parse_hex_color("#16a34a").unwrap());
    let dark_svg = render_org(&org, Theme::Dark, Lang::En, &custom_opts);
    assert!(dark_svg.contains("CN 100%"));
    assert!(dark_svg.contains("US &lt;1%"));
    assert!(!dark_svg.contains("DE 0%"));
    assert!(!dark_svg.contains("DE &lt;1%"));
    // Primary color override harmonizes map heat tiers with no leftover hardcoded amber shades
    assert!(!dark_svg.contains("#523d15"));
    assert!(!dark_svg.contains("#a36b11"));
    assert!(dark_svg.contains("#3b82f6"));

    let light_svg = render_org(&org, Theme::Light, Lang::ZhCn, &custom_opts);
    assert!(!light_svg.contains("#fde68a"));
    assert!(light_svg.contains("#256"));

    // Batch render entrypoint also rejects path-traversal file_prefix values
    let dir = std::env::temp_dir().join(format!("fy_starchart_bad_pfx_{}", std::process::id()));
    let res = render_snapshot_batch(
        &HistorySnapshot::Org(org),
        &dir,
        "../../escape",
        &[Lang::En],
        &[Theme::Dark],
        &RenderOptions::default(),
    );
    assert!(res.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
