//! Integration and stress tests for core layout algorithms, dates, geo dictionary, and history merging.

use std::collections::BTreeMap;

#[cfg(feature = "cli")]
use clap::Parser;
#[cfg(feature = "cli")]
use fy_starchart::cli::{Cli, run};
use fy_starchart::config::{FileConfig, ReleaseSource, is_valid_hex_color};
use fy_starchart::date::NaiveDate;
#[cfg(feature = "fetch")]
use fy_starchart::fetch::crates_io::reconstruct_cumulative_from_total;
#[cfg(feature = "fetch")]
use fy_starchart::fetch::custom::load_custom_series;
#[cfg(feature = "fetch")]
use fy_starchart::fetch::github::{
    aggregate_cumulative_series, expand_weekly_history, filter_semver_tags, resolve_release_date,
};
use fy_starchart::geo::aggregate_locations;
use fy_starchart::geo::dict::{resolve_country_code, resolve_iso2};
use fy_starchart::geo::world_map::{HeatTier, MapRegion, compute_region_heat};
use fy_starchart::layout::milestone::{milestone_targets, place_milestones};
use fy_starchart::layout::nice::{LinearAxis, fmt_commas, fmt_num};
use fy_starchart::layout::release::{ReleaseLayoutParams, SemVer, select_releases};
use fy_starchart::layout::text::{
    PillBadgeMetrics, escape_xml, estimate_text_width, fits_single_row_header,
};
use fy_starchart::model::{
    DailyPoint, ReleaseEvent, RepoHistory, SecondaryKind, SecondarySeries, sample_org_history,
    sample_repo_history,
};
use fy_starchart::refined::{
    NonEmptyPoints, first_point, is_valid_country_code, is_valid_repo_id, last_point,
    parse_country_code, parse_hex_color, parse_repo_id, parse_trimmed_name, split_repo_id,
};

#[test]
fn date_roundtrip_across_leap_years() {
    for days in -10_000..=30_000 {
        let d = NaiveDate::from_unix_days(days);
        assert_eq!(d.to_unix_days(), days);
    }
    assert_eq!(
        NaiveDate::from_ymd(2024, 2, 29)
            .expect("leap day")
            .to_string(),
        "2024-02-29"
    );
    assert!(NaiveDate::from_ymd(2025, 2, 29).is_err());
    assert!(NaiveDate::from_ymd(2026, 13, 1).is_err());
    assert_eq!(
        NaiveDate::parse_iso_prefix("2026-12-26T02:49:07Z")
            .expect("iso prefix")
            .format_ym(),
        "2026-12"
    );
}

#[test]
fn nice_linear_axis_invariants_across_magnitudes() {
    for max_val in [
        0_u64, 1, 3, 18, 185, 1_420, 5_120, 18_600, 84_200, 1_420_000,
    ] {
        let axis = LinearAxis::nice(max_val, 4);
        assert_eq!(axis.ticks.len(), 5);
        assert!((axis.ticks[0] - 0.0).abs() < 1e-9);
        assert!(axis.max >= (max_val as f64) * 1.14 - 1e-6);
        assert!((axis.ticks[4] - axis.max).abs() < 1e-6);
        // Strictly equidistant and monotonically increasing
        for win in axis.ticks.windows(2) {
            assert!(((win[1] - win[0]) - axis.step).abs() < 1e-5);
        }
    }

    assert_eq!(fmt_num(0.0), "0");
    assert_eq!(fmt_num(999.0), "999");
    assert_eq!(fmt_num(1_000.0), "1k");
    assert_eq!(fmt_num(1_420.0), "1.4k");
    assert_eq!(fmt_num(84_200.0), "84.2k");
    assert_eq!(fmt_num(1_000_000.0), "1M");
    assert_eq!(fmt_num(1_420_000.0), "1.4M");
    assert_eq!(fmt_commas(5_120), "5,120");
    assert_eq!(fmt_commas(1_234_567), "1,234,567");
}

#[test]
fn text_width_badge_geometry_and_header_wrapping() {
    assert!((estimate_text_width("abc", 12.0) - 21.6).abs() < 1e-6);
    assert!((estimate_text_width("星标", 12.0) - 24.0).abs() < 1e-6);
    assert!((estimate_text_width("1k★", 12.0) - 26.4).abs() < 1e-6);
    assert_eq!(escape_xml("a<b&c>\"'"), "a&lt;b&amp;c&gt;&quot;&#39;");

    let badge = PillBadgeMetrics::measure("stars", "1.4k", true);
    assert_eq!(badge.total_w, badge.left_w + badge.right_w);
    assert!(badge.label_center_x(100.0) > 123.0);
    assert!(badge.value_center_x(100.0) > 100.0 + badge.left_w);

    assert!(fits_single_row_header(
        "Fengyang-Conglomerate/fy-refine",
        260.0,
        740.0
    ));
    assert!(!fits_single_row_header(
        "Fengyang-Conglomerate/an-extremely-long-repository-name-for-wrapping-check",
        320.0,
        740.0
    ));
}

#[test]
fn semver_funnel_and_80_release_nms_zero_overlap() {
    assert_eq!(
        SemVer::parse_loose("v1.2.3-rc.1+build.9"),
        Some(SemVer {
            major: 1,
            minor: 2,
            patch: 3,
            prerelease: true,
        })
    );
    assert_eq!(
        SemVer::parse_loose("0.2"),
        Some(SemVer {
            major: 0,
            minor: 2,
            patch: 0,
            prerelease: false,
        })
    );

    let sample = sample_repo_history(true);
    assert_eq!(sample.releases.len(), 80);

    let min_d = sample.stars.first().unwrap().date;
    let max_d = sample.stars.last().unwrap().date;
    let sel = select_releases(
        &sample.releases,
        &sample.stars,
        ReleaseLayoutParams {
            min_date: min_d,
            max_date: max_d,
            x0: 64.0,
            plot_w: 604.0,
            max_tags: 6,
            min_dx: 76.0,
        },
    );

    assert_eq!(sel.all_ticks.len(), 80);
    assert!((1..=6).contains(&sel.chosen.len()));

    // Verify all selected header tags strictly increase in X with zero overlap and remain within bounds
    for win in sel.chosen.windows(2) {
        let gap = win[1].x - win[0].x;
        let min_needed = f64::midpoint(win[0].width, win[1].width) + 8.0;
        assert!(gap >= 76.0 - 1e-6, "release tags too close: {gap}");
        assert!(
            gap >= min_needed - 1e-6,
            "release pills overlap: {gap} < {min_needed}"
        );
    }
    for rel in &sel.chosen {
        assert!(rel.x - rel.width / 2.0 >= 60.0);
        assert!(rel.x + rel.width / 2.0 <= 672.0);
    }

    // Allow patch releases into top-track pills when total release count <= 4
    let small_rels = vec![
        ReleaseEvent {
            tag: "v0.1.0".into(),
            date: min_d.add_days(20),
            prerelease: false,
        },
        ReleaseEvent {
            tag: "v0.1.1".into(),
            date: min_d.add_days(160),
            prerelease: false,
        },
        ReleaseEvent {
            tag: "v0.1.2".into(),
            date: min_d.add_days(320),
            prerelease: false,
        },
    ];
    let small_sel = select_releases(
        &small_rels,
        &sample.stars,
        ReleaseLayoutParams {
            min_date: min_d,
            max_date: max_d,
            x0: 64.0,
            plot_w: 604.0,
            max_tags: 6,
            min_dx: 76.0,
        },
    );
    assert_eq!(small_sel.chosen.len(), 3);
    assert_eq!(small_sel.chosen[0].label, "v0.1");
    assert_eq!(small_sel.chosen[1].label, "v0.1.1");
    assert_eq!(small_sel.chosen[2].label, "v0.1.2");
}

#[test]
fn boundary_releases_are_clamped_inside_plot_bounds() {
    let sample = sample_repo_history(true);
    let min_d = sample.stars.first().unwrap().date;
    let max_d = sample.stars.last().unwrap().date;
    // Boundary releases (falling exactly on min_date and max_date) must be preserved with pills clamped inside plot bounds
    let edge_rels = vec![
        ReleaseEvent {
            tag: "v0.1.0".into(),
            date: min_d,
            prerelease: false,
        },
        ReleaseEvent {
            tag: "v0.2.1".into(),
            date: max_d,
            prerelease: false,
        },
    ];
    let edge_sel = select_releases(
        &edge_rels,
        &sample.stars,
        ReleaseLayoutParams {
            min_date: min_d,
            max_date: max_d,
            x0: 64.0,
            plot_w: 604.0,
            max_tags: 6,
            min_dx: 76.0,
        },
    );
    assert_eq!(edge_sel.chosen.len(), 2);
    assert_eq!(edge_sel.chosen[0].label, "v0.1");
    assert_eq!(edge_sel.chosen[1].label, "v0.2.1");
    assert!((edge_sel.chosen[0].anchor_x - 64.0).abs() < 1e-6);
    assert!((edge_sel.chosen[1].anchor_x - 668.0).abs() < 1e-6);
    assert!(edge_sel.chosen[0].x - edge_sel.chosen[0].width / 2.0 >= 64.0 - 1e-6);
    assert!(edge_sel.chosen[1].x + edge_sel.chosen[1].width / 2.0 <= 668.0 + 1e-6);

    // Single-day domain (min_date == max_date) should align releases to the right plot edge alongside the data point
    let single_day = vec![ReleaseEvent {
        tag: "v0.1.2".into(),
        date: max_d,
        prerelease: false,
    }];
    let single_sel = select_releases(
        &single_day,
        &[DailyPoint {
            date: max_d,
            value: 1,
        }],
        ReleaseLayoutParams {
            min_date: max_d,
            max_date: max_d,
            x0: 64.0,
            plot_w: 604.0,
            max_tags: 6,
            min_dx: 76.0,
        },
    );
    assert_eq!(single_sel.chosen.len(), 1);
    assert!((single_sel.chosen[0].anchor_x - 668.0).abs() < 1e-6);
    assert!(single_sel.chosen[0].x + single_sel.chosen[0].width / 2.0 <= 668.0 + 1e-6);
}

#[cfg(feature = "fetch")]
#[test]
fn resolve_release_date_prefers_earlier_created_at_for_backfilled_releases() {
    // Backfilled historical release: created_at holds the original tag time while published_at is the backfill time; pick the earlier date
    assert_eq!(
        resolve_release_date(Some("2026-12-26T06:18:09Z"), "2026-11-23T05:18:14Z"),
        Some(NaiveDate::from_ymd(2026, 11, 23).unwrap())
    );
    // Normal timely release: both timestamps fall on the same day
    assert_eq!(
        resolve_release_date(Some("2026-12-26T07:31:41Z"), "2026-12-26T07:31:25Z"),
        Some(NaiveDate::from_ymd(2026, 12, 26).unwrap())
    );
    // Fall back to created_at when published_at is missing
    assert_eq!(
        resolve_release_date(None, "2026-12-01T00:00:00Z"),
        Some(NaiveDate::from_ymd(2026, 12, 1).unwrap())
    );
    assert_eq!(resolve_release_date(Some("bad"), "also-bad"), None);
}

#[cfg(feature = "cli")]
#[test]
fn cli_init_demo_and_render_config_override_precedence_work() {
    let dir = std::env::temp_dir().join(format!("fy_starchart_cli_e2e_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. init creates template, rejects overwrite without --force, allows overwrite with --force
    let cfg_path = dir.join("fy-starchart.toml");
    let init_cli = Cli::try_parse_from([
        "fy-starchart",
        "init",
        "--output",
        cfg_path.to_str().unwrap(),
    ])
    .unwrap();
    run(init_cli).unwrap();
    assert!(cfg_path.exists());

    let init_dup = Cli::try_parse_from([
        "fy-starchart",
        "init",
        "--output",
        cfg_path.to_str().unwrap(),
    ])
    .unwrap();
    assert!(run(init_dup).is_err());

    let init_force = Cli::try_parse_from([
        "fy-starchart",
        "init",
        "--output",
        cfg_path.to_str().unwrap(),
        "--force",
    ])
    .unwrap();
    run(init_force).unwrap();

    // 2. demo generates sample snapshots and all showcase SVGs
    let demo_dir = dir.join("demo");
    let demo_cli = Cli::try_parse_from([
        "fy-starchart",
        "demo",
        "--output-dir",
        demo_dir.to_str().unwrap(),
    ])
    .unwrap();
    run(demo_cli).unwrap();
    let sample_json = demo_dir.join("sample-repo-history.json");
    assert!(sample_json.exists());

    // 3. Verify CLI > fy-starchart.toml > defaults precedence:
    //    Config sets header_style = "legend", themes = ["light"], langs = ["zh-CN"], file_prefix = "from-toml";
    //    CLI overrides only --themes dark, and all remaining fields must be inherited from the config file.
    let custom_cfg = dir.join("custom.toml");
    let render_dir = dir.join("rendered");
    std::fs::write(
        &custom_cfg,
        format!(
            "output_dir = \"{}\"\nfile_prefix = \"from-toml\"\nthemes = [\"light\"]\nlangs = [\"zh-CN\"]\nheader_style = \"legend\"\nno_animate = true\n",
            render_dir.to_str().unwrap().replace('\\', "/")
        ),
    )
    .unwrap();

    let render_cli = Cli::try_parse_from([
        "fy-starchart",
        "render",
        "--input",
        sample_json.to_str().unwrap(),
        "--config",
        custom_cfg.to_str().unwrap(),
        "--themes",
        "dark",
    ])
    .unwrap();
    run(render_cli).unwrap();

    let expected_svg = render_dir.join("from-toml.zh-CN.dark.svg");
    assert!(expected_svg.exists());
    assert!(!render_dir.join("from-toml.zh-CN.light.svg").exists());
    assert!(!render_dir.join("from-toml.en.dark.svg").exists());
    let content = std::fs::read_to_string(&expected_svg).unwrap();
    assert!(!content.contains("<style>"));
    assert!(!content.contains("clipPath"));
    assert!(content.contains("#0d1117"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "fetch")]
#[test]
fn release_source_tag_filtering_and_config_deserialization() {
    let raw = vec![
        ("latest".into(), "aaa".into()),
        ("v0.2.1".into(), "bbb".into()),
        ("v0.2.0-rc.1".into(), "ccc".into()),
        ("backup-2026".into(), "ddd".into()),
        ("v0.1.0".into(), "eee".into()),
    ];
    let filtered = filter_semver_tags(&raw, 2);
    assert_eq!(filtered.len(), 2);
    assert_eq!(filtered[0], ("v0.2.1".into(), "bbb".into(), false));
    assert_eq!(filtered[1], ("v0.2.0-rc.1".into(), "ccc".into(), true));

    let cfg_default: FileConfig = toml::from_str("").expect("default toml");
    assert_eq!(cfg_default.release_source, ReleaseSource::Releases);

    let cfg_tags: FileConfig = toml::from_str(r#"release_source = "tags""#).expect("tags toml");
    assert_eq!(cfg_tags.release_source, ReleaseSource::Tags);
}

#[test]
fn milestone_auto_tiering_and_four_way_collision_avoidance() {
    assert_eq!(milestone_targets(30), Vec::<u64>::new());
    assert_eq!(milestone_targets(185), vec![50, 100, 150]);
    assert_eq!(milestone_targets(1_420), vec![100, 500, 1_000]);
    assert_eq!(milestone_targets(5_120), vec![500, 2_000, 5_000]);
    assert_eq!(
        milestone_targets(18_600),
        vec![1_000, 5_000, 10_000, 15_000]
    );
    let huge = milestone_targets(250_000);
    assert!((3..=4).contains(&huge.len()));
    assert!(huge.iter().all(|&v| v <= 240_000));

    // Steep curve stress test: all milestones cluster in a tight X range; four-way placement must guarantee zero AABB overlap
    let axis = LinearAxis::nice(18_600, 4);
    let steep_pts: Vec<(f64, f64, u64)> = [0_u64, 1_100, 5_200, 10_500, 15_400, 18_600]
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let x = 300.0 + (i as f64) * 8.0;
            let y = axis.map_y(v as f64, 80.0, 176.0);
            (x, y, v)
        })
        .collect();

    let placed = place_milestones(&steep_pts, 64.0, 80.0, 604.0, 176.0);
    assert_ne!(placed.len(), 0);
    for i in 0..placed.len() {
        let a = &placed[i];
        assert!(a.bx >= 68.0 - 1e-6);
        assert!(a.bx + a.width <= 664.0 + 1e-6);
        assert!(a.by >= 84.0 - 1e-6);
        assert!(a.by + a.height <= 252.0 + 1e-6);
        for b in &placed[(i + 1)..] {
            let disjoint = a.bx + a.width + 4.0 < b.bx - 4.0
                || b.bx + b.width + 4.0 < a.bx - 4.0
                || a.by + a.height + 4.0 < b.by - 4.0
                || b.by + b.height + 4.0 < a.by - 4.0;
            assert!(disjoint, "milestone boxes overlapped: {a:?} vs {b:?}");
        }
    }
}

#[test]
fn offline_geo_dictionary_and_world_heatmap_logic() {
    assert_eq!(resolve_iso2("Beijing, China"), Some("CN"));
    assert_eq!(resolve_iso2("中国上海"), Some("CN"));
    assert_eq!(resolve_iso2("San Francisco Bay Area"), Some("US"));
    assert_eq!(resolve_iso2("San Francisco, CA"), Some("US"));
    assert_eq!(resolve_iso2("Toronto, CA"), Some("CA"));
    assert_eq!(resolve_iso2("London, Canada"), Some("CA"));
    assert_eq!(resolve_iso2("London, UK"), Some("GB"));
    assert_eq!(resolve_iso2("Berlin, Germany"), Some("DE"));
    assert_eq!(resolve_iso2("東京都"), Some("JP"));
    assert_eq!(resolve_iso2("Singapore"), Some("SG"));
    assert_eq!(resolve_iso2("Remote / Earth"), None);

    let stats = aggregate_locations([
        "Beijing",
        "Shanghai, China",
        "Shenzhen",
        "San Francisco, CA",
        "Berlin, DE",
        "Unknown Planet",
    ]);
    assert_eq!(stats[0].code, "CN");
    assert_eq!(stats[0].count, 3);
    assert_eq!(stats[1].code, "DE");
    assert_eq!(stats[2].code, "US");

    let org = sample_org_history();
    let heat = compute_region_heat(&org.countries);
    assert_eq!(heat.tiers.get(&MapRegion::AsiaCore), Some(&HeatTier::Peak));
    assert_eq!(heat.hotspots.len(), 3);
    assert_eq!(heat.hotspots[0].region, MapRegion::AsiaCore);
}

#[cfg(feature = "fetch")]
#[test]
fn weekly_history_expansion_and_incremental_merge() {
    let d1 = NaiveDate::from_ymd(2026, 1, 4).unwrap(); // Sunday
    let week_ts = d1.to_unix_days() * 86_400;
    let today = NaiveDate::from_ymd(2026, 1, 15).unwrap();
    let pts = expand_weekly_history(
        &[(week_ts, [0, 3, 2, 0, 5, 0, 0])],
        today,
        Some(10),
        Some(d1),
    );
    assert_eq!(pts.first().unwrap().value, 3);
    assert_eq!(pts.last().unwrap().date, today);
    assert_eq!(pts.last().unwrap().value, 10);

    // Verify crates.io 90-day backward baseline reconstruction
    let mut deltas = BTreeMap::new();
    deltas.insert(NaiveDate::from_ymd(2026, 12, 24).unwrap(), 100);
    deltas.insert(NaiveDate::from_ymd(2026, 12, 25).unwrap(), 150);
    let reconstructed = reconstruct_cumulative_from_total(
        &deltas,
        1_000,
        NaiveDate::from_ymd(2026, 12, 25).unwrap(),
    );
    assert_eq!(reconstructed[0].value, 850);
    assert_eq!(reconstructed[1].value, 1_000);

    // Multi-repo cumulative series aggregation
    let s1 = vec![
        DailyPoint {
            date: NaiveDate::from_ymd(2026, 1, 1).unwrap(),
            value: 10,
        },
        DailyPoint {
            date: NaiveDate::from_ymd(2026, 1, 10).unwrap(),
            value: 30,
        },
    ];
    let s2 = vec![DailyPoint {
        date: NaiveDate::from_ymd(2026, 1, 5).unwrap(),
        value: 20,
    }];
    let agg = aggregate_cumulative_series(&[s1, s2], today);
    assert_eq!(agg.len(), 3);
    assert_eq!(agg[0].value, 10);
    assert_eq!(agg[1].value, 30);
    assert_eq!(agg[2].value, 50);

    // Incremental RepoHistory merge should preserve archived early secondary-axis points
    let early_date = NaiveDate::from_ymd(2025, 1, 1).unwrap();
    let recent_date = NaiveDate::from_ymd(2026, 12, 25).unwrap();
    let mut old = RepoHistory {
        repo: "o/r".into(),
        updated_at: early_date,
        stars: vec![DailyPoint {
            date: early_date,
            value: 5,
        }],
        releases: vec![],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: None,
            label_zh: None,
            points: vec![DailyPoint {
                date: early_date,
                value: 200,
            }],
        }),
    };
    let incoming = RepoHistory {
        repo: "o/r".into(),
        updated_at: recent_date,
        stars: vec![DailyPoint {
            date: recent_date,
            value: 50,
        }],
        releases: vec![],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: None,
            label_zh: None,
            points: vec![DailyPoint {
                date: recent_date,
                value: 9_000,
            }],
        }),
    };
    old.merge_with(incoming);
    let sec_pts = &old.secondary.unwrap().points;
    assert_eq!(sec_pts.len(), 2);
    assert_eq!(sec_pts[0].date, early_date);
    assert_eq!(sec_pts[1].date, recent_date);
}

#[cfg(feature = "fetch")]
#[test]
fn custom_json_and_csv_loaders_and_color_validation() {
    let dir = std::env::temp_dir().join(format!("fy_starchart_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let csv_path = dir.join("pulls.csv");
    std::fs::write(&csv_path, "date,value\n2026-01-01,100\n2026-02-01,450\n").unwrap();
    let csv_series =
        load_custom_series(&csv_path, Some("Docker".into()), Some("拉取".into())).unwrap();
    assert_eq!(csv_series.kind, SecondaryKind::Custom);
    assert_eq!(csv_series.points.len(), 2);
    assert_eq!(csv_series.badge_label(false), "Docker");
    assert_eq!(csv_series.badge_label(true), "拉取");

    // CSV with UTF-8 BOM and leading '#' comment lines still skips the date,value header
    let bom_csv_path = dir.join("bom.csv");
    std::fs::write(
        &bom_csv_path,
        "\u{feff}# generated daily pulls\n\ndate,value\n2026-01-01,10\n2026-01-02,20\n",
    )
    .unwrap();
    let bom_series = load_custom_series(&bom_csv_path, None, None).unwrap();
    assert_eq!(bom_series.points.len(), 2);
    assert_eq!(bom_series.points[1].value, 20);

    let json_path = dir.join("pulls.json");
    std::fs::write(
        &json_path,
        r#"{"points":[{"date":"2026-03-01","value":900},{"date":"2026-01-01","value":100}]}"#,
    )
    .unwrap();
    let json_series = load_custom_series(&json_path, None, None).unwrap();
    assert_eq!(json_series.points[0].value, 100);
    assert_eq!(json_series.points[1].value, 900);

    assert!(is_valid_hex_color("#f59e0b"));
    assert!(is_valid_hex_color("#fff"));
    assert!(!is_valid_hex_color("f59e0b"));
    assert!(!is_valid_hex_color("#zzzzzz"));

    // Invalid color deserialization and config structure validation return descriptive errors
    let bad_color_err = toml::from_str::<FileConfig>("[colors]\ndark_primary = \"not-a-color\"")
        .expect_err("invalid hex color in toml");
    assert!(bad_color_err.to_string().contains("#f59e0b"));

    let bad_repo_cfg = FileConfig {
        repo: Some("bad-repo-without-slash".into()),
        ..FileConfig::default()
    };
    assert!(bad_repo_cfg.validate().is_err());

    let bad_org_cfg = FileConfig {
        org: Some("   ".into()),
        ..FileConfig::default()
    };
    assert!(bad_org_cfg.validate().is_err());

    let mut blank_pkgs_cfg = FileConfig::default();
    blank_pkgs_cfg.secondary.packages = vec![" ".into(), String::new()];
    assert!(blank_pkgs_cfg.validate().is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn date_accessors_errors_and_serde_roundtrip() {
    let today = NaiveDate::today_utc();
    assert!(today.year() >= 2025);
    assert!((1..=12).contains(&today.month()));
    assert!((1..=31).contains(&today.day()));

    // Leap-year and common-year boundaries: 1900 is non-leap, 2000 is leap, 30-day months, day 0 invalid
    assert!(NaiveDate::from_ymd(1900, 2, 29).is_err());
    assert!(NaiveDate::from_ymd(2000, 2, 29).is_ok());
    assert!(NaiveDate::from_ymd(2026, 4, 31).is_err());
    assert!(NaiveDate::from_ymd(2026, 1, 0).is_err());
    assert!(NaiveDate::from_ymd(2026, 0, 1).is_err());

    // Invalid date string parsing errors (including leading '+' signs and malformed ISO suffixes)
    for bad in [
        "2026-1-1",
        "2026/01/01",
        "abcd-01-01",
        "2026-ab-01",
        "2026-01-xy",
        "2026-+1-+1",
        "+202-01-01",
        "short",
    ] {
        assert!(bad.parse::<NaiveDate>().is_err(), "expected err for {bad}");
    }
    assert!(NaiveDate::parse_iso_prefix("2026-01").is_err());
    assert!(NaiveDate::parse_iso_prefix("2026-01-01garbage").is_err());
    assert_eq!(
        NaiveDate::parse_iso_prefix("2026-01-01 12:34:56")
            .expect("space sep")
            .to_string(),
        "2026-01-01"
    );

    // Serde roundtrip and rejection of invalid dates during deserialization
    let d = NaiveDate::from_ymd(2026, 12, 26).unwrap();
    let encoded = serde_json::to_string(&d).unwrap();
    assert_eq!(encoded, "\"2026-12-26\"");
    let decoded: NaiveDate = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, d);
    assert!(serde_json::from_str::<NaiveDate>("\"2026-02-30\"").is_err());
}

#[test]
fn error_display_and_source_chain_and_config_io_errors() {
    use fy_starchart::error::Error;
    use fy_starchart::model::HistorySnapshot;
    use std::error::Error as StdError;

    let dir = std::env::temp_dir().join(format!("fy_starchart_err_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. I/O Error (with and without path)
    let missing = dir.join("missing.toml");
    let io_err = FileConfig::load(&missing).expect_err("missing config");
    assert!(io_err.to_string().contains("I/O error at"));
    assert!(io_err.source().is_some());

    let bare_io = Error::Io {
        path: None,
        source: std::io::Error::other("disk full"),
    };
    assert!(bare_io.to_string().contains("I/O error: disk full"));
    assert!(bare_io.source().is_some());

    // 2. TOML parse error
    let bad_toml = dir.join("broken.toml");
    std::fs::write(&bad_toml, "repo = [unterminated").unwrap();
    let toml_err = FileConfig::load(&bad_toml).expect_err("bad toml");
    assert!(toml_err.to_string().contains("failed to parse config"));
    assert!(toml_err.source().is_some());

    // 3. JSON parse error
    let bad_json = dir.join("broken.json");
    std::fs::write(&bad_json, "{bad-json").unwrap();
    let json_err = HistorySnapshot::load(&bad_json).expect_err("bad json");
    assert!(json_err.to_string().contains("JSON error"));
    assert!(json_err.source().is_some());

    // 4. Http and InvalidInput (no underlying source)
    let http_err = Error::Http {
        url: "https://example.com".into(),
        message: "HTTP 500".into(),
    };
    assert!(http_err.to_string().contains("HTTP request failed"));
    assert!(http_err.source().is_none());

    let input_err = Error::InvalidInput("bad arg".into());
    assert_eq!(input_err.to_string(), "invalid input: bad arg");
    assert!(input_err.source().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn model_secondary_labels_and_org_helpers() {
    use fy_starchart::model::{CountryStat, OrgHistory};

    assert_eq!(SecondaryKind::None.default_label_en(), "");
    assert_eq!(SecondaryKind::Crates.default_label_en(), "crates.io");
    assert_eq!(SecondaryKind::Npm.default_label_en(), "npm");
    assert_eq!(SecondaryKind::Pypi.default_label_en(), "PyPI");
    assert_eq!(SecondaryKind::Custom.default_label_en(), "metric");

    assert_eq!(SecondaryKind::None.default_label_zh(), "");
    assert_eq!(SecondaryKind::Crates.default_label_zh(), "crates.io");
    assert_eq!(SecondaryKind::Npm.default_label_zh(), "npm");
    assert_eq!(SecondaryKind::Pypi.default_label_zh(), "PyPI");
    assert_eq!(SecondaryKind::Custom.default_label_zh(), "指标");

    let empty_sec = SecondarySeries {
        kind: SecondaryKind::Pypi,
        label_en: Some(String::new()),
        label_zh: Some(String::new()),
        points: vec![],
    };
    assert_eq!(empty_sec.badge_label(false), "PyPI");
    assert_eq!(empty_sec.badge_label(true), "PyPI");
    assert_eq!(empty_sec.latest_value(), 0);

    let d2 = NaiveDate::from_ymd(2026, 2, 1).unwrap();
    let org = OrgHistory {
        org: "o".into(),
        updated_at: d2,
        repo_count: 3,
        stars: vec![DailyPoint {
            date: d2,
            value: 99,
        }],
        countries: vec![
            CountryStat::new(parse_country_code("CN").unwrap(), 5),
            CountryStat::new(parse_country_code("US").unwrap(), 0),
        ],
        user_locations: BTreeMap::new(),
    };
    assert_eq!(org.total_stars(), 99);
    assert_eq!(org.region_count(), 1);
}

#[test]
fn model_repo_merge_branches_cover_releases_and_secondary_transitions() {
    let d0 = NaiveDate::from_ymd(2025, 12, 1).unwrap();
    let d1 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd(2026, 2, 1).unwrap();

    let mut repo = RepoHistory {
        repo: "o/r".into(),
        updated_at: d1,
        stars: vec![
            DailyPoint { date: d0, value: 3 },
            DailyPoint {
                date: d1,
                value: 99,
            },
        ],
        releases: vec![ReleaseEvent {
            tag: "v0.1.0".into(),
            date: d1,
            prerelease: false,
        }],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: None,
            label_zh: None,
            points: vec![DailyPoint {
                date: d1,
                value: 100,
            }],
        }),
    };
    assert_eq!(repo.latest_stars(), 99);

    // Cross-repository merge is rejected by try_merge_with
    let other_repo = RepoHistory {
        repo: "other/repo".into(),
        updated_at: d2,
        stars: vec![],
        releases: vec![],
        secondary: None,
    };
    assert!(repo.try_merge_with(other_repo).is_err());

    // Same-kind merge: preserve archived d0 point earlier than incoming window, overwrite [d1, d2] to clear stale spikes, update labels and enforce monotonic totals
    repo.try_merge_with(RepoHistory {
        repo: "O/R".into(),
        updated_at: d2,
        stars: vec![
            DailyPoint {
                date: d1,
                value: 20,
            },
            DailyPoint {
                date: d2,
                value: 42,
            },
        ],
        releases: vec![
            ReleaseEvent {
                tag: "v0.10.0".into(),
                date: d2,
                prerelease: false,
            },
            ReleaseEvent {
                tag: "v0.9.0".into(),
                date: d2,
                prerelease: false,
            },
        ],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: Some("Crates".into()),
            label_zh: Some("包下载".into()),
            points: vec![
                DailyPoint {
                    date: d1,
                    value: 150,
                },
                DailyPoint {
                    date: d2,
                    value: 120,
                },
            ],
        }),
    })
    .unwrap();
    assert_eq!(repo.stars.len(), 3);
    assert_eq!(repo.stars[0], DailyPoint { date: d0, value: 3 });
    assert_eq!(
        repo.stars[1],
        DailyPoint {
            date: d1,
            value: 20
        }
    );
    assert_eq!(repo.latest_stars(), 42);
    // Removed v0.1.0 is dropped, and same-day v0.9.0 sorts before v0.10.0
    assert_eq!(repo.releases.len(), 2);
    assert_eq!(repo.releases[0].tag, "v0.9.0");
    assert_eq!(repo.releases[1].tag, "v0.10.0");
    let sec = repo.secondary.as_ref().unwrap();
    assert_eq!(sec.label_en.as_deref(), Some("Crates"));
    assert_eq!(sec.label_zh.as_deref(), Some("包下载"));
    assert_eq!(sec.points[0].value, 150);
    assert_eq!(sec.points[1].value, 150);
}

#[test]
fn model_repo_merge_switches_and_disables_secondary_axis() {
    let d1 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd(2026, 2, 1).unwrap();
    let mut repo = RepoHistory {
        repo: "o/r".into(),
        updated_at: d1,
        stars: vec![],
        releases: vec![],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Crates,
            label_en: None,
            label_zh: None,
            points: vec![DailyPoint {
                date: d1,
                value: 100,
            }],
        }),
    };

    // Passing a different kind switches the secondary axis; passing None explicitly disables it
    repo.merge_with(RepoHistory {
        repo: "o/r".into(),
        updated_at: d2,
        stars: vec![],
        releases: vec![],
        secondary: Some(SecondarySeries {
            kind: SecondaryKind::Npm,
            label_en: None,
            label_zh: None,
            points: vec![DailyPoint {
                date: d2,
                value: 300,
            }],
        }),
    });
    assert_eq!(repo.secondary.as_ref().unwrap().kind, SecondaryKind::Npm);

    repo.merge_with(RepoHistory {
        repo: "o/r".into(),
        updated_at: d2,
        stars: vec![],
        releases: vec![],
        secondary: None,
    });
    assert_eq!(repo.secondary, None);
}

#[cfg(feature = "fetch")]
#[test]
fn custom_series_all_formats_and_error_paths() {
    let dir = std::env::temp_dir().join(format!("fy_starchart_custom_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Bare JSON array format
    let arr_path = dir.join("arr.json");
    std::fs::write(&arr_path, r#"[{"date":"2026-01-02","value":20}]"#).unwrap();
    let arr = load_custom_series(&arr_path, None, None).unwrap();
    assert_eq!(arr.points.len(), 1);

    // CSV with blank lines and comments (first data line has no header)
    let comments_csv = dir.join("comments.csv");
    std::fs::write(
        &comments_csv,
        "# header note\n\n2026-01-01,10\n2026-01-02,25\n",
    )
    .unwrap();
    let csv_ok = load_custom_series(&comments_csv, None, None).unwrap();
    assert_eq!(csv_ok.points.len(), 2);

    // Error paths: missing file, empty file, empty JSON array, malformed JSON, CSV missing comma, invalid CSV integer, header-only CSV
    assert!(load_custom_series(&dir.join("missing.csv"), None, None).is_err());

    let empty_file = dir.join("empty.csv");
    std::fs::write(&empty_file, "   \n").unwrap();
    assert!(load_custom_series(&empty_file, None, None).is_err());

    let empty_json = dir.join("empty.json");
    std::fs::write(&empty_json, "[]").unwrap();
    assert!(load_custom_series(&empty_json, None, None).is_err());

    let bad_json = dir.join("bad.json");
    std::fs::write(&bad_json, "[{bad").unwrap();
    assert!(load_custom_series(&bad_json, None, None).is_err());

    let no_comma = dir.join("nocomma.csv");
    std::fs::write(&no_comma, "2026-01-01 100\n").unwrap();
    assert!(load_custom_series(&no_comma, None, None).is_err());

    let bad_int = dir.join("badint.csv");
    std::fs::write(&bad_int, "date,value\n2026-01-01,abc\n").unwrap();
    assert!(load_custom_series(&bad_int, None, None).is_err());

    let header_only = dir.join("header_only.csv");
    std::fs::write(&header_only, "date,value\n").unwrap();
    assert!(load_custom_series(&header_only, None, None).is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layout_edge_cases_nice_milestone_and_release() {
    let zero_axis = LinearAxis {
        max: 0.0,
        step: 0.0,
        ticks: vec![0.0],
    };
    assert!((zero_axis.map_y(10.0, 80.0, 100.0) - 180.0).abs() < 1e-6);

    assert_eq!(place_milestones(&[], 64.0, 80.0, 600.0, 176.0).len(), 0);
    let head_exceed = vec![(64.0, 100.0, 200), (664.0, 90.0, 200)];
    assert_eq!(
        place_milestones(&head_exceed, 64.0, 80.0, 600.0, 176.0).len(),
        0
    );

    assert_eq!(SemVer::parse_loose("v1.2.3.4"), None);
    assert_eq!(
        SemVer::parse_loose("V2.0.0"),
        Some(SemVer {
            major: 2,
            minor: 0,
            patch: 0,
            prerelease: false,
        })
    );

    let d0 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d1 = NaiveDate::from_ymd(2026, 6, 1).unwrap();
    let empty_sel = select_releases(
        &[],
        &[],
        ReleaseLayoutParams {
            min_date: d0,
            max_date: d1,
            x0: 64.0,
            plot_w: 600.0,
            max_tags: 6,
            min_dx: 76.0,
        },
    );
    assert_eq!(empty_sel.chosen.len(), 0);
    assert_eq!(empty_sel.all_ticks.len(), 0);

    let exotic_rels = vec![
        ReleaseEvent {
            tag: "v0.1.0-alpha.beta.gamma".into(),
            date: d0,
            prerelease: true,
        },
        ReleaseEvent {
            tag: "custom-release-tag-very-long".into(),
            date: d0.add_days(60),
            prerelease: false,
        },
        ReleaseEvent {
            tag: "v1.0.0".into(),
            date: d1,
            prerelease: false,
        },
    ];
    let late_stars = vec![DailyPoint {
        date: d0.add_days(30),
        value: 50,
    }];
    let sel = select_releases(
        &exotic_rels,
        &late_stars,
        ReleaseLayoutParams {
            min_date: d0,
            max_date: d1,
            x0: 64.0,
            plot_w: 600.0,
            max_tags: 2,
            min_dx: 76.0,
        },
    );
    assert_eq!(sel.chosen.len(), 2);
    assert!(sel.chosen.iter().any(|r| r.label.ends_with('…')));

    let narrow_sel = select_releases(
        &exotic_rels[..1],
        &late_stars,
        ReleaseLayoutParams {
            min_date: d0,
            max_date: d1,
            x0: 64.0,
            plot_w: 20.0,
            max_tags: 6,
            min_dx: 76.0,
        },
    );
    assert!((narrow_sel.chosen[0].x - 74.0).abs() < 1e-6);
}

#[test]
fn release_same_day_semver_ordering_and_zero_max_tags() {
    let d0 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d1 = NaiveDate::from_ymd(2026, 6, 1).unwrap();
    let rels = vec![
        ReleaseEvent {
            tag: "v0.10.0".into(),
            date: d1,
            prerelease: false,
        },
        ReleaseEvent {
            tag: "v0.9.0".into(),
            date: d1,
            prerelease: false,
        },
    ];
    let unsorted_stars = vec![
        DailyPoint {
            date: d1,
            value: 100,
        },
        DailyPoint {
            date: d0,
            value: 10,
        },
    ];

    // max_tags = 0 hides all top-track release pills while retaining bottom baseline ticks
    let zero_max = select_releases(
        &rels,
        &unsorted_stars,
        ReleaseLayoutParams {
            min_date: d0,
            max_date: d1,
            x0: 64.0,
            plot_w: 600.0,
            max_tags: 0,
            min_dx: 76.0,
        },
    );
    assert_eq!(zero_max.chosen.len(), 0);
    assert_eq!(zero_max.all_ticks.len(), 2);

    // Same-day releases sort numerically by SemVer (v0.9.0 < v0.10.0), so the latest chosen tag is v0.10.0
    let same_day_sel = select_releases(
        &rels,
        &unsorted_stars,
        ReleaseLayoutParams {
            min_date: d0,
            max_date: d1,
            x0: 64.0,
            plot_w: 600.0,
            max_tags: 1,
            min_dx: 76.0,
        },
    );
    assert_eq!(same_day_sel.chosen.len(), 1);
    assert_eq!(same_day_sel.chosen[0].tag, "v0.10.0");
}

#[cfg(feature = "fetch")]
#[test]
fn history_expansion_and_aggregation_edge_cases() {
    let d0 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d1 = NaiveDate::from_ymd(2026, 6, 1).unwrap();

    let single_day_empty = expand_weekly_history(&[], d1, Some(5), Some(d1));
    assert_eq!(single_day_empty.len(), 1);
    assert_eq!(single_day_empty[0].value, 5);

    let span_empty = expand_weekly_history(&[], d1, Some(5), Some(d0));
    assert_eq!(span_empty.len(), 2);
    assert_eq!(span_empty[0].value, 0);
    assert_eq!(span_empty[1].value, 5);

    let week_ts = d1.to_unix_days() * 86_400;
    let same_day = expand_weekly_history(&[(week_ts, [2, 0, 0, 0, 0, 0, 0])], d1, Some(9), None);
    assert_eq!(same_day.last().unwrap().date, d1);
    assert_eq!(same_day.last().unwrap().value, 9);

    let empty_agg = aggregate_cumulative_series(&[], d1);
    assert_eq!(empty_agg, vec![DailyPoint { date: d1, value: 0 }]);

    let flat_agg = aggregate_cumulative_series(
        &[vec![
            DailyPoint {
                date: d0,
                value: 10,
            },
            DailyPoint {
                date: d1,
                value: 10,
            },
        ]],
        d1,
    );
    assert_eq!(flat_agg.last().unwrap().date, d1);

    let empty_crates = reconstruct_cumulative_from_total(&BTreeMap::new(), 42, d1);
    assert_eq!(
        empty_crates,
        vec![DailyPoint {
            date: d1,
            value: 42
        }]
    );
}

#[test]
fn geo_dictionary_broad_country_and_city_coverage() {
    assert_eq!(resolve_iso2(""), None);
    assert_eq!(resolve_iso2("   "), None);

    for (raw, expected) in [
        ("Hong Kong", "HK"),
        ("Taiwan", "TW"),
        ("Macau", "MO"),
        ("Mexico", "MX"),
        ("Ireland", "IE"),
        ("France", "FR"),
        ("Netherlands", "NL"),
        ("Switzerland", "CH"),
        ("Sweden", "SE"),
        ("Norway", "NO"),
        ("Finland", "FI"),
        ("Denmark", "DK"),
        ("Poland", "PL"),
        ("Spain", "ES"),
        ("Italy", "IT"),
        ("Portugal", "PT"),
        ("Belgium", "BE"),
        ("Austria", "AT"),
        ("Czechia", "CZ"),
        ("Ukraine", "UA"),
        ("Russia", "RU"),
        ("South Korea", "KR"),
        ("India", "IN"),
        ("Australia", "AU"),
        ("New Zealand", "NZ"),
        ("Brazil", "BR"),
        ("Argentina", "AR"),
        ("Chile", "CL"),
        ("Colombia", "CO"),
        ("Indonesia", "ID"),
        ("Vietnam", "VN"),
        ("Thailand", "TH"),
        ("Malaysia", "MY"),
        ("Philippines", "PH"),
        ("Israel", "IL"),
        ("Turkey", "TR"),
        ("UAE", "AE"),
        ("South Africa", "ZA"),
        ("Egypt", "EG"),
        ("Nigeria", "NG"),
    ] {
        assert_eq!(resolve_iso2(raw), Some(expected), "exact country: {raw}");
    }

    for (raw, expected) in [
        ("Taipei", "TW"),
        ("Dublin", "IE"),
        ("Paris", "FR"),
        ("Amsterdam", "NL"),
        ("Zurich", "CH"),
        ("Stockholm", "SE"),
        ("Oslo", "NO"),
        ("Helsinki", "FI"),
        ("Copenhagen", "DK"),
        ("Warsaw", "PL"),
        ("Madrid", "ES"),
        ("Milan", "IT"),
        ("Lisbon", "PT"),
        ("Brussels", "BE"),
        ("Vienna", "AT"),
        ("Prague", "CZ"),
        ("Kyiv", "UA"),
        ("Moscow", "RU"),
        ("Tokyo", "JP"),
        ("Seoul", "KR"),
        ("Bengaluru", "IN"),
        ("Sydney", "AU"),
        ("Auckland", "NZ"),
        ("Jakarta", "ID"),
        ("Hanoi", "VN"),
        ("Bangkok", "TH"),
        ("Kuala Lumpur", "MY"),
        ("Manila", "PH"),
        ("Sao Paulo", "BR"),
        ("Buenos Aires", "AR"),
        ("Santiago", "CL"),
        ("Bogota", "CO"),
        ("Tel Aviv", "IL"),
        ("Istanbul", "TR"),
        ("Dubai", "AE"),
        ("Cape Town", "ZA"),
        ("Cairo", "EG"),
        ("Lagos", "NG"),
        ("Vancouver", "CA"),
    ] {
        assert_eq!(resolve_iso2(raw), Some(expected), "exact city: {raw}");
    }

    // English word-boundary false-positive prevention and additional common place checks
    assert_eq!(resolve_iso2("Indiana"), Some("US"));
    assert_eq!(resolve_iso2("Indianapolis"), Some("US"));
    assert_eq!(resolve_iso2("San Jose, Costa Rica"), Some("CR"));
    assert_eq!(resolve_iso2("Indochina"), None);
    assert_eq!(
        resolve_country_code("Beijing, China").map(fy_starchart::refined::CountryCodeStr::as_inner),
        Some("CN")
    );
}

#[test]
fn world_map_regions_and_four_heat_tiers() {
    use fy_starchart::geo::world_map::country_to_region;
    use fy_starchart::model::CountryStat;

    for (code, region) in [
        ("US", Some(MapRegion::NorthAmerica)),
        ("BR", Some(MapRegion::SouthAmerica)),
        ("CR", Some(MapRegion::SouthAmerica)),
        ("GL", Some(MapRegion::Greenland)),
        ("GB", Some(MapRegion::UkIreland)),
        ("DE", Some(MapRegion::Europe)),
        ("ZA", Some(MapRegion::Africa)),
        ("JP", Some(MapRegion::Japan)),
        ("SG", Some(MapRegion::SoutheastAsia)),
        ("AU", Some(MapRegion::Oceania)),
        ("CN", Some(MapRegion::AsiaCore)),
        ("ZZ", None),
    ] {
        assert_eq!(country_to_region(code), region, "region for {code}");
    }

    let heat = compute_region_heat(&[
        CountryStat::new(parse_country_code("CN").unwrap(), 100),
        CountryStat::new(parse_country_code("US").unwrap(), 50),
        CountryStat::new(parse_country_code("DE").unwrap(), 15),
        CountryStat::new(parse_country_code("AU").unwrap(), 2),
        CountryStat::new(parse_country_code("ZZ").unwrap(), 999),
    ]);
    assert_eq!(heat.tiers.get(&MapRegion::AsiaCore), Some(&HeatTier::Peak));
    assert_eq!(
        heat.tiers.get(&MapRegion::NorthAmerica),
        Some(&HeatTier::High)
    );
    assert_eq!(heat.tiers.get(&MapRegion::Europe), Some(&HeatTier::Mid));
    assert_eq!(heat.tiers.get(&MapRegion::Oceania), Some(&HeatTier::Base));
}

#[test]
fn refined_domain_types_enforce_invariants_with_friendly_errors() {
    // HexColor: accepts valid #RGB / #RRGGBB while blocking attribute injection and non-hex characters
    let c3 = parse_hex_color("#AbC").unwrap();
    assert_eq!(c3, "#AbC");
    let c6 = parse_hex_color("#f59e0b").unwrap();
    assert_eq!(c6, "#f59e0b");
    assert!(parse_hex_color("red\" onload=\"alert(1)").is_err());
    assert!(parse_hex_color("#12345").is_err());

    // CountryCode: strictly two uppercase ASCII letters; serde deserialization rejects dirty data
    assert!(is_valid_country_code("CN"));
    assert!(!is_valid_country_code("cn"));
    assert!(!is_valid_country_code("CHN"));
    assert_eq!(parse_country_code(" jp ").unwrap(), "JP");
    assert!(parse_country_code("1A").is_err());
    assert!(
        serde_json::from_str::<fy_starchart::model::CountryStat>(r#"{"code":"bad","count":1}"#)
            .is_err()
    );

    // RepoId: exactly two valid path segments while blocking '.' / '..' traversal
    assert!(is_valid_repo_id("Fengyang-Conglomerate/fy-starchart-code"));
    assert!(!is_valid_repo_id("owner/.."));
    assert!(!is_valid_repo_id("./repo"));
    assert!(!is_valid_repo_id("owner/repo?q=1"));
    assert!(!is_valid_repo_id("owner/a/b"));
    let repo = parse_repo_id(" /acme/my.repo_1/ ").unwrap();
    assert_eq!(split_repo_id(repo.as_view()), ("acme", "my.repo_1"));
    assert!(parse_repo_id("acme/..").is_err());

    // TrimmedName: rejects pure ASCII and Unicode whitespace
    assert_eq!(parse_trimmed_name("org", " acme ").unwrap(), "acme");
    assert!(parse_trimmed_name("org", " \u{3000} ").is_err());

    // NonEmptyPoints: statically rejects empty slices and safely accesses first/last points
    assert!(NonEmptyPoints::try_from_ref(&[]).is_err());
    let d1 = NaiveDate::from_ymd(2026, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd(2026, 1, 2).unwrap();
    let pts = [
        DailyPoint { date: d1, value: 1 },
        DailyPoint { date: d2, value: 9 },
    ];
    let non_empty = NonEmptyPoints::try_from_ref(&pts).unwrap();
    assert_eq!(first_point(non_empty), pts[0]);
    assert_eq!(last_point(non_empty), pts[1]);
}
