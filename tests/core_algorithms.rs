//! Integration and stress tests for core layout algorithms, calendar dates, offline geo dictionary, and incremental snapshot merging.

use std::collections::BTreeMap;

use clap::Parser;
use fy_starchart::cli::{Cli, run, sample_org_history, sample_repo_history};
use fy_starchart::config::{ColorOverrides, FileConfig, ReleaseSource, is_valid_hex_color};
use fy_starchart::date::NaiveDate;
use fy_starchart::fetch::crates_io::reconstruct_cumulative_from_total;
use fy_starchart::fetch::custom::load_custom_series;
use fy_starchart::fetch::github::{
    aggregate_cumulative_series, expand_weekly_history, filter_semver_tags, resolve_release_date,
};
use fy_starchart::geo::aggregate_locations;
use fy_starchart::geo::dict::resolve_iso2;
use fy_starchart::geo::world_map::{HeatTier, MapRegion, compute_region_heat};
use fy_starchart::layout::milestone::{milestone_targets, place_milestones};
use fy_starchart::layout::nice::{LinearAxis, fmt_commas, fmt_num};
use fy_starchart::layout::release::{ReleaseLayoutParams, SemVer, select_releases};
use fy_starchart::layout::text::{
    PillBadgeMetrics, escape_xml, estimate_text_width, fits_single_row_header,
};
use fy_starchart::model::{DailyPoint, ReleaseEvent, RepoHistory, SecondaryKind, SecondarySeries};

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

    // Verify all selected top-track tags increase strictly in X with zero overlap and stay within bounds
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

    // Patch versions are allowed in the top track when total releases <= 4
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
    // Boundary releases landing exactly on min_date or max_date must be preserved and clamped inside the plot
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

    // Single-day repos (min_date == max_date) align releases to the right boundary alongside the endpoint dot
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

#[test]
fn resolve_release_date_prefers_earlier_created_at_for_backfilled_releases() {
    // Backfilled historical release: created_at reflects original tag date, published_at is backfill day
    assert_eq!(
        resolve_release_date(Some("2026-12-26T06:18:09Z"), "2026-11-23T05:18:14Z"),
        Some(NaiveDate::from_ymd(2026, 11, 23).unwrap())
    );
    // Live release: both timestamps fall on the same date
    assert_eq!(
        resolve_release_date(Some("2026-12-26T07:31:41Z"), "2026-12-26T07:31:25Z"),
        Some(NaiveDate::from_ymd(2026, 12, 26).unwrap())
    );
    // Missing published_at falls back to created_at
    assert_eq!(
        resolve_release_date(None, "2026-12-01T00:00:00Z"),
        Some(NaiveDate::from_ymd(2026, 12, 1).unwrap())
    );
    assert_eq!(resolve_release_date(Some("bad"), "also-bad"), None);
}

#[test]
fn cli_init_demo_and_render_config_override_precedence_work() {
    let dir = std::env::temp_dir().join(format!("fy_starchart_cli_e2e_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. init writes template, refuses overwrite without --force, succeeds with --force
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

    // 2. demo writes sample JSON snapshots and all showcase SVGs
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

    // 3. Verify CLI > fy-starchart.toml > default precedence:
    //    config sets header_style = "legend", themes = ["light"], langs = ["zh-CN"], file_prefix = "from-toml";
    //    CLI overrides only --themes dark while all other settings inherit from TOML.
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

    // Extremely steep curve stress test: all milestones cluster in a tight X range; four-way solver must guarantee zero AABB overlap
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

    // Verify crates.io trailing 90-day baseline reconstruction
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

    // Multi-repo cumulative aggregation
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

    // Incremental RepoHistory merge must preserve earlier archived secondary-axis points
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

    let bad_cfg = FileConfig {
        colors: ColorOverrides {
            dark_primary: Some("not-a-color".into()),
            ..ColorOverrides::default()
        },
        ..FileConfig::default()
    };
    assert!(bad_cfg.validate().is_err());

    let _ = std::fs::remove_dir_all(&dir);
}
