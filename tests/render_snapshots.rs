//! Snapshot tests for deterministic SVG rendering, theme/language matrices, degenerate edge cases, and output purity invariants.

use fy_starchart::cli::{sample_org_history, sample_repo_history};
use fy_starchart::config::{HeaderStyle, Lang, Theme};
use fy_starchart::date::NaiveDate;
use fy_starchart::model::{
    DailyPoint, HistorySnapshot, OrgHistory, ReleaseEvent, RepoHistory, SecondaryKind,
    SecondarySeries,
};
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
            // Strictly forbid any JS, external <image> links, or internal algorithm jargon
            assert!(!svg.contains("<script"));
            assert!(!svg.contains("<image"));
            assert!(!svg.contains("Linear Nice"));
            assert!(!svg.contains("Nice Numbers"));
            assert!(!svg.contains("NaN"));
            // Deterministic repeated rendering must match byte-for-byte
            let svg2 = render_repo(&dual, theme, lang, &opts);
            assert_eq!(svg, svg2);
        }
    }

    // Animation stylesheet must not place static opacity:0 / scaleX(0) / stroke-dashoffset on base classes so static renderers display the full final chart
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

    // Graceful degradation when no public location data is available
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
    // Primary stars start at x=64.0 (2026-11-23) with 0 and extend to x=668.0
    assert!(svg.contains("M 64.0 256.0 H "));
    assert!(svg.contains("H 668.0 V "));
    // Secondary crates.io series extends smoothly to the right edge x=668.0 with aligned endpoint dot
    assert!(svg.contains(r#"<circle cx="668.0" cy=""#));
    // Both boundary release pills render cleanly without being dropped
    assert!(svg.contains(">v0.1<"));
    assert!(svg.contains(">v0.2<"));
    assert!(svg.contains(">releases<"));
}
