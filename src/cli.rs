//! Command-line interface (CLI) and end-to-end workflow orchestration: `repo` / `org` / `render` / `demo` / `init`.

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::config::{
    ColorOverrides, FileConfig, HeaderStyle, Lang, ReleaseDateStrategy, ReleaseSource, Theme,
};
use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::fetch::crates_io::{fetch_crates_downloads, validate_and_dedup_crates};
use crate::fetch::custom::load_custom_series;
use crate::fetch::github::{fetch_org_history, fetch_repo_history_with_options};
use crate::fetch::npm::{fetch_npm_downloads, validate_and_dedup_npm};
use crate::fetch::pypi::{fetch_pypi_downloads, validate_and_dedup_pypi};
use crate::model::{HistorySnapshot, RepoHistory, SecondaryKind, SecondarySeries};
use crate::refined::{
    FilePrefix, parse_file_prefix, parse_hex_color_for_field, parse_org_name, parse_repo_id,
};
use crate::render::{RenderOptions, render_snapshot_batch};

pub use crate::model::{sample_org_history, sample_repo_history};

/// Default incremental snapshot path for single-repository mode (compact TOML format).
pub const DEFAULT_REPO_HISTORY_PATH: &str = "data/history.toml";
/// Default incremental snapshot path for organization board mode (compact TOML format).
pub const DEFAULT_ORG_HISTORY_PATH: &str = "data/org-history.toml";

/// Top-level `fy-starchart` CLI arguments.
#[derive(Debug, Parser)]
#[command(
    name = "fy-starchart",
    version,
    about = "Self-hosted GitHub star history & organization overview SVG chart generator"
)]
pub struct Cli {
    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Command,
}

/// Supported CLI subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Fetch and render a single repository star history chart (with optional secondary axis).
    Repo(RepoArgs),
    /// Fetch and render an organization overview board (cumulative stars + offline world heatmap).
    Org(OrgArgs),
    /// Render SVGs completely offline from an existing history TOML or JSON snapshot.
    Render(RenderArgs),
    /// Generate offline showcase SVGs (repo single/dual-axis, 80-release stress test, org board).
    Demo(DemoArgs),
    /// Write a starter `fy-starchart.toml` configuration template.
    Init(InitArgs),
}

/// CLI header style argument enum.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum HeaderStyleArg {
    /// Native dual-segment pill badges.
    Badges,
    /// Minimalist inline line legend.
    Legend,
}

impl From<HeaderStyleArg> for HeaderStyle {
    fn from(v: HeaderStyleArg) -> Self {
        match v {
            HeaderStyleArg::Badges => Self::Badges,
            HeaderStyleArg::Legend => Self::Legend,
        }
    }
}

/// CLI release source argument enum.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ReleaseSourceArg {
    /// Use published GitHub Releases only (default).
    Releases,
    /// Explicitly resolve `SemVer` Git Tags and their commit dates.
    Tags,
}

impl From<ReleaseSourceArg> for ReleaseSource {
    fn from(v: ReleaseSourceArg) -> Self {
        match v {
            ReleaseSourceArg::Releases => Self::Releases,
            ReleaseSourceArg::Tags => Self::Tags,
        }
    }
}

/// CLI release date strategy argument enum.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ReleaseDateStrategyArg {
    /// Use `min(published_at, created_at)` (default; aligns backfilled historical releases).
    Earliest,
    /// Prefer `published_at` (recommended for repositories using `release-drafter`).
    Published,
}

impl From<ReleaseDateStrategyArg> for ReleaseDateStrategy {
    fn from(v: ReleaseDateStrategyArg) -> Self {
        match v {
            ReleaseDateStrategyArg::Earliest => Self::Earliest,
            ReleaseDateStrategyArg::Published => Self::Published,
        }
    }
}

/// CLI secondary axis provider argument enum.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SecondaryKindArg {
    /// Disable secondary axis (stars only).
    None,
    /// Rust crates.io downloads.
    Crates,
    /// JS/TS npm downloads.
    Npm,
    /// Python `PyPI` downloads.
    Pypi,
    /// Local custom JSON or CSV time-series file.
    Custom,
}

impl From<SecondaryKindArg> for SecondaryKind {
    fn from(v: SecondaryKindArg) -> Self {
        match v {
            SecondaryKindArg::None => Self::None,
            SecondaryKindArg::Crates => Self::Crates,
            SecondaryKindArg::Npm => Self::Npm,
            SecondaryKindArg::Pypi => Self::Pypi,
            SecondaryKindArg::Custom => Self::Custom,
        }
    }
}

/// CLI theme argument enum.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ThemeArg {
    /// GitHub dark theme (`#0d1117`).
    Dark,
    /// GitHub light theme (`#ffffff`).
    Light,
}

impl From<ThemeArg> for Theme {
    fn from(v: ThemeArg) -> Self {
        match v {
            ThemeArg::Dark => Self::Dark,
            ThemeArg::Light => Self::Light,
        }
    }
}

/// CLI language argument enum.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum LangArg {
    /// English (`en`).
    En,
    /// Simplified Chinese (`zh-CN`).
    #[value(name = "zh-CN", alias = "zh", alias = "zh-cn")]
    ZhCn,
}

impl From<LangArg> for Lang {
    fn from(v: LangArg) -> Self {
        match v {
            LangArg::En => Self::En,
            LangArg::ZhCn => Self::ZhCn,
        }
    }
}

/// Shared rendering CLI arguments.
#[derive(Debug, Args)]
pub struct CommonRenderArgs {
    /// Optional TOML config file (e.g. `fy-starchart.toml`).
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Output directory for generated SVG charts.
    #[arg(short, long)]
    pub output_dir: Option<PathBuf>,
    /// Output filename prefix (defaults to `star-chart` or `org-overview`).
    #[arg(long)]
    pub file_prefix: Option<String>,
    /// Comma-separated themes to render (e.g. `dark,light`).
    #[arg(long, value_delimiter = ',')]
    pub themes: Vec<ThemeArg>,
    /// Comma-separated languages to render (e.g. `en,zh-CN`).
    #[arg(long, value_delimiter = ',')]
    pub langs: Vec<LangArg>,
    /// Header metric style (`badges` or `legend`).
    #[arg(long)]
    pub header_style: Option<HeaderStyleArg>,
    /// Disable pure CSS `@keyframes` animations (render static SVGs).
    #[arg(long, conflicts_with = "animate")]
    pub no_animate: bool,
    /// Explicitly enable pure CSS `@keyframes` animations (overrides `no_animate = true` in config).
    #[arg(long, conflicts_with = "no_animate")]
    pub animate: bool,
    /// Maximum number of release pills placed in the top release track.
    #[arg(long)]
    pub max_release_tags: Option<usize>,
    /// Override dark-mode primary accent hex color (e.g. `#f59e0b`).
    #[arg(long)]
    pub dark_primary: Option<String>,
    /// Override light-mode primary accent hex color (e.g. `#d97706`).
    #[arg(long)]
    pub light_primary: Option<String>,
    /// Override dark-mode secondary accent hex color (e.g. `#3fb950`).
    #[arg(long)]
    pub dark_secondary: Option<String>,
    /// Override light-mode secondary accent hex color (e.g. `#2e7d32`).
    #[arg(long)]
    pub light_secondary: Option<String>,
}

/// Arguments for the `repo` subcommand.
#[derive(Debug, Args)]
pub struct RepoArgs {
    /// Target GitHub repository in `owner/repo` format.
    #[arg(long)]
    pub repo: Option<String>,
    /// GitHub API token (reads `GITHUB_TOKEN` env var automatically).
    #[arg(long, env = "GITHUB_TOKEN")]
    pub token: Option<String>,
    /// Incremental history snapshot path (default: `data/history.toml`, supports `.toml` and `.json`).
    #[arg(long)]
    pub history: Option<PathBuf>,
    /// Release event source (`releases` default, or opt-in `tags`).
    #[arg(long)]
    pub release_source: Option<ReleaseSourceArg>,
    /// Release date strategy (`earliest` default, or `published` for `release-drafter` repos).
    #[arg(long)]
    pub release_date: Option<ReleaseDateStrategyArg>,
    /// Secondary axis provider (`none`, `crates`, `npm`, `pypi`, `custom`).
    #[arg(long)]
    pub secondary: Option<SecondaryKindArg>,
    /// Comma-separated package names for `crates`, `npm`, or `pypi` (supports workspace aggregation).
    #[arg(long, value_delimiter = ',')]
    pub packages: Vec<String>,
    /// Local JSON or CSV file path when `--secondary custom`.
    #[arg(long)]
    pub custom_file: Option<PathBuf>,
    /// Optional custom English label for the secondary axis badge.
    #[arg(long)]
    pub secondary_label_en: Option<String>,
    /// Optional custom Chinese label for the secondary axis badge.
    #[arg(long)]
    pub secondary_label_zh: Option<String>,
    /// Custom HTTP User-Agent string (recommended for crates.io with contact URL/email).
    #[arg(long)]
    pub user_agent: Option<String>,
    /// Shared rendering options.
    #[command(flatten)]
    pub render: CommonRenderArgs,
}

/// Arguments for the `org` subcommand.
#[derive(Debug, Args)]
pub struct OrgArgs {
    /// Target GitHub organization login (e.g. `Fengyang-Conglomerate`).
    #[arg(long)]
    pub org: Option<String>,
    /// GitHub API token (PAT/App token with org read access for stargazer locations).
    #[arg(long, env = "GITHUB_TOKEN")]
    pub token: Option<String>,
    /// Incremental org history snapshot path (default: `data/org-history.toml`, supports `.toml` and `.json`).
    #[arg(long)]
    pub history: Option<PathBuf>,
    /// Comma-separated repository names to exclude from organization aggregation.
    #[arg(long, value_delimiter = ',')]
    pub exclude_repos: Vec<String>,
    /// Custom HTTP User-Agent string.
    #[arg(long)]
    pub user_agent: Option<String>,
    /// Shared rendering options.
    #[command(flatten)]
    pub render: CommonRenderArgs,
}

/// Arguments for the `render` offline subcommand.
#[derive(Debug, Args)]
pub struct RenderArgs {
    /// Existing history TOML or JSON snapshot file (repo or org schema).
    #[arg(short, long)]
    pub input: PathBuf,
    /// Shared rendering options.
    #[command(flatten)]
    pub render: CommonRenderArgs,
}

/// Arguments for the `demo` offline showcase subcommand.
#[derive(Debug, Args)]
pub struct DemoArgs {
    /// Output directory for showcase SVGs and sample TOML snapshots.
    #[arg(short, long, default_value = "demo-output")]
    pub output_dir: PathBuf,
    /// Disable pure CSS `@keyframes` animations.
    #[arg(long)]
    pub no_animate: bool,
}

/// Arguments for the `init` config template subcommand.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Destination path for starter config file.
    #[arg(short, long, default_value = "fy-starchart.toml")]
    pub output: PathBuf,
    /// Overwrite if the file already exists.
    #[arg(long)]
    pub force: bool,
}

/// Executes a parsed CLI command using the default HTTP client.
///
/// # Errors
///
/// Returns [`Error`] if configuration parsing, remote fetching, or SVG output fails.
pub fn run(cli: Cli) -> Result<()> {
    run_with_client(cli, &HttpClient::new(None))
}

/// Executes a parsed CLI command using a custom [`HttpClient`] (supporting custom API bases and backoff policies).
///
/// If `user_agent` is explicitly supplied via CLI flags or config, it overrides the client's `User-Agent` while preserving custom endpoints and retry settings.
///
/// # Errors
///
/// Returns [`Error`] if configuration parsing, remote fetching, or SVG output fails.
pub fn run_with_client(cli: Cli, base_client: &HttpClient) -> Result<()> {
    match cli.command {
        Command::Repo(args) => run_repo(&args, base_client),
        Command::Org(args) => run_org(&args, base_client),
        Command::Render(args) => run_render(&args),
        Command::Demo(args) => run_demo(&args),
        Command::Init(args) => run_init(&args),
    }
}

struct ResolvedRender {
    output_dir: PathBuf,
    file_prefix: FilePrefix,
    langs: Vec<Lang>,
    themes: Vec<Theme>,
    options: RenderOptions,
}

enum PreparedSecondary {
    None,
    Crates {
        packages: Vec<String>,
        label_en: Option<String>,
        label_zh: Option<String>,
    },
    Npm {
        packages: Vec<String>,
        label_en: Option<String>,
        label_zh: Option<String>,
    },
    Pypi {
        packages: Vec<String>,
        label_en: Option<String>,
        label_zh: Option<String>,
    },
    CustomLoaded(SecondarySeries),
}

fn load_optional_config(path: Option<&PathBuf>) -> Result<FileConfig> {
    match path {
        Some(p) => {
            let cfg = FileConfig::load(p)?;
            cfg.validate()?;
            Ok(cfg)
        }
        None => Ok(FileConfig::default()),
    }
}

fn dedup_preserve_order<T: Eq + Copy>(items: Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// Resolves the snapshot file path to read:
/// returns `target` directly if it exists; if `target` is a missing `.toml` file with a sibling legacy `.json` file, reads that `.json` for lossless migration.
fn resolve_existing_snapshot_path(target: &Path) -> Option<PathBuf> {
    if target.exists() {
        return Some(target.to_path_buf());
    }
    let is_toml = target
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("toml"));
    if is_toml {
        let legacy_json = target.with_extension("json");
        if legacy_json.exists() {
            eprintln!(
                "Migrating legacy snapshot from {} to {}",
                legacy_json.display(),
                target.display()
            );
            return Some(legacy_json);
        }
    }
    None
}

fn resolve_render_params(
    cfg: &FileConfig,
    common: &CommonRenderArgs,
    default_prefix: &str,
) -> Result<ResolvedRender> {
    let output_dir = common
        .output_dir
        .clone()
        .or_else(|| cfg.output_dir.clone())
        .unwrap_or_else(|| PathBuf::from("charts"));
    let raw_prefix = common
        .file_prefix
        .clone()
        .or_else(|| cfg.file_prefix.clone())
        .unwrap_or_else(|| default_prefix.to_string());
    let file_prefix = parse_file_prefix(&raw_prefix)?;

    let raw_langs: Vec<Lang> = if !common.langs.is_empty() {
        common.langs.iter().copied().map(Lang::from).collect()
    } else if !cfg.langs.is_empty() {
        cfg.langs.clone()
    } else {
        vec![Lang::En, Lang::ZhCn]
    };
    let langs = dedup_preserve_order(raw_langs);

    let raw_themes: Vec<Theme> = if !common.themes.is_empty() {
        common.themes.iter().copied().map(Theme::from).collect()
    } else if !cfg.themes.is_empty() {
        cfg.themes.clone()
    } else {
        vec![Theme::Dark, Theme::Light]
    };
    let themes = dedup_preserve_order(raw_themes);

    let colors = ColorOverrides {
        dark_primary: match &common.dark_primary {
            Some(s) => Some(parse_hex_color_for_field("colors.dark_primary", s)?),
            None => cfg.colors.dark_primary.clone(),
        },
        light_primary: match &common.light_primary {
            Some(s) => Some(parse_hex_color_for_field("colors.light_primary", s)?),
            None => cfg.colors.light_primary.clone(),
        },
        dark_secondary: match &common.dark_secondary {
            Some(s) => Some(parse_hex_color_for_field("colors.dark_secondary", s)?),
            None => cfg.colors.dark_secondary.clone(),
        },
        light_secondary: match &common.light_secondary {
            Some(s) => Some(parse_hex_color_for_field("colors.light_secondary", s)?),
            None => cfg.colors.light_secondary.clone(),
        },
    };

    let no_animate = if common.no_animate {
        true
    } else if common.animate {
        false
    } else {
        cfg.no_animate
    };

    let options = RenderOptions {
        header_style: common
            .header_style
            .map(HeaderStyle::from)
            .or(cfg.header_style)
            .unwrap_or_default(),
        no_animate,
        max_release_tags: common
            .max_release_tags
            .or(cfg.max_release_tags)
            .unwrap_or(6),
        colors,
    };

    Ok(ResolvedRender {
        output_dir,
        file_prefix,
        langs,
        themes,
        options,
    })
}

/// Validates required secondary-axis arguments and package names before any network requests (pre-loads local custom files to fail fast).
fn prepare_secondary_before_fetch(cfg: &FileConfig, args: &RepoArgs) -> Result<PreparedSecondary> {
    let sec_kind = args
        .secondary
        .map_or(cfg.secondary.kind, SecondaryKind::from);
    let packages = if args.packages.is_empty() {
        cfg.secondary.packages.clone()
    } else {
        args.packages.clone()
    };
    let custom_file = args
        .custom_file
        .clone()
        .or_else(|| cfg.secondary.custom_file.clone());
    let label_en = args
        .secondary_label_en
        .clone()
        .or_else(|| cfg.secondary.label_en.clone());
    let label_zh = args
        .secondary_label_zh
        .clone()
        .or_else(|| cfg.secondary.label_zh.clone());

    match sec_kind {
        SecondaryKind::None => Ok(PreparedSecondary::None),
        SecondaryKind::Crates => {
            let _ = validate_and_dedup_crates(&packages)?;
            Ok(PreparedSecondary::Crates {
                packages,
                label_en,
                label_zh,
            })
        }
        SecondaryKind::Npm => {
            let _ = validate_and_dedup_npm(&packages)?;
            Ok(PreparedSecondary::Npm {
                packages,
                label_en,
                label_zh,
            })
        }
        SecondaryKind::Pypi => {
            let _ = validate_and_dedup_pypi(&packages)?;
            Ok(PreparedSecondary::Pypi {
                packages,
                label_en,
                label_zh,
            })
        }
        SecondaryKind::Custom => {
            let file = custom_file.ok_or_else(|| {
                Error::InvalidInput("missing --custom-file when secondary kind is 'custom'".into())
            })?;
            let series = load_custom_series(&file, label_en, label_zh)?;
            Ok(PreparedSecondary::CustomLoaded(series))
        }
    }
}

fn fetch_prepared_secondary(
    client: &HttpClient,
    prepared: PreparedSecondary,
    fetched: &RepoHistory,
    existing_repo: Option<&RepoHistory>,
) -> Result<Option<SecondarySeries>> {
    match prepared {
        PreparedSecondary::None => Ok(None),
        PreparedSecondary::Crates {
            packages,
            label_en,
            label_zh,
        } => fetch_crates_downloads(client, &packages, label_en, label_zh).map(Some),
        PreparedSecondary::Npm {
            packages,
            label_en,
            label_zh,
        } => {
            // Include earliest star and npm dates from the existing snapshot so early downloads are not clipped
            let mut earliest = fetched
                .stars
                .first()
                .map_or_else(NaiveDate::today_utc, |p| p.date);
            if let Some(prev) = existing_repo {
                if let Some(first_star) = prev.stars.first() {
                    earliest = earliest.min(first_star.date);
                }
                if let Some(sec) = prev
                    .secondary
                    .as_ref()
                    .filter(|s| s.kind == SecondaryKind::Npm)
                    && let Some(first_sec) = sec.points.first()
                {
                    earliest = earliest.min(first_sec.date);
                }
            }
            fetch_npm_downloads(client, &packages, earliest, label_en, label_zh).map(Some)
        }
        PreparedSecondary::Pypi {
            packages,
            label_en,
            label_zh,
        } => {
            // Pass existing secondary series only when it is also PyPI to prevent cross-provider baseline contamination
            let existing_pypi = existing_repo
                .and_then(|r| r.secondary.as_ref())
                .filter(|s| s.kind == SecondaryKind::Pypi);
            fetch_pypi_downloads(client, &packages, existing_pypi, label_en, label_zh).map(Some)
        }
        PreparedSecondary::CustomLoaded(series) => Ok(Some(series)),
    }
}

fn run_repo(args: &RepoArgs, base_client: &HttpClient) -> Result<()> {
    let cfg = load_optional_config(args.render.config.as_ref())?;
    let raw_repo = args
        .repo
        .clone()
        .or_else(|| cfg.repo.clone())
        .ok_or_else(|| Error::InvalidInput("missing required --repo owner/repo".into()))?;
    let repo_id = parse_repo_id(&raw_repo)?;
    let history_path = args
        .history
        .clone()
        .or_else(|| cfg.history.clone())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_REPO_HISTORY_PATH));

    let resolved = resolve_render_params(&cfg, &args.render, "star-chart")?;
    let ua = args.user_agent.as_deref().or(cfg.user_agent.as_deref());
    let client = base_client.clone().with_user_agent(ua);

    // Fail-fast: validate existing snapshot schema/identity, secondary inputs, and custom files before network requests
    let existing_repo = if let Some(read_path) = resolve_existing_snapshot_path(&history_path) {
        match HistorySnapshot::load(&read_path)? {
            HistorySnapshot::Repo(r) => {
                if !r.repo.is_empty() && !r.repo.eq_ignore_ascii_case(repo_id.as_inner()) {
                    return Err(Error::InvalidInput(format!(
                        "snapshot {} belongs to '{}', cannot merge data from '{}'",
                        read_path.display(),
                        r.repo,
                        repo_id.as_inner()
                    )));
                }
                Some(r)
            }
            HistorySnapshot::Org(_) => {
                return Err(Error::InvalidInput(format!(
                    "snapshot {} has 'org' schema, expected 'repo'",
                    read_path.display()
                )));
            }
        }
    } else {
        None
    };
    let prepared_secondary = prepare_secondary_before_fetch(&cfg, args)?;

    let release_source = args
        .release_source
        .map_or(cfg.release_source, ReleaseSource::from);
    let release_date = args
        .release_date
        .map_or(cfg.release_date, ReleaseDateStrategy::from);
    let mut fetched = fetch_repo_history_with_options(
        &client,
        repo_id.as_inner(),
        args.token.as_deref(),
        release_source,
        release_date,
    )?;
    fetched.secondary = fetch_prepared_secondary(
        &client,
        prepared_secondary,
        &fetched,
        existing_repo.as_ref(),
    )?;

    let merged = match existing_repo {
        Some(mut prev) => {
            prev.try_merge_with(fetched)?;
            prev
        }
        None => fetched,
    };

    let snapshot = HistorySnapshot::Repo(merged);
    snapshot.save(&history_path)?;
    let written = render_snapshot_batch(
        &snapshot,
        &resolved.output_dir,
        resolved.file_prefix.as_inner(),
        &resolved.langs,
        &resolved.themes,
        &resolved.options,
    )?;

    eprintln!(
        "Saved snapshot to {} and rendered {} SVG file(s) in {}",
        history_path.display(),
        written.len(),
        resolved.output_dir.display()
    );
    Ok(())
}

fn run_org(args: &OrgArgs, base_client: &HttpClient) -> Result<()> {
    let cfg = load_optional_config(args.render.config.as_ref())?;
    let raw_org = args
        .org
        .clone()
        .or_else(|| cfg.org.clone())
        .ok_or_else(|| Error::InvalidInput("missing required --org <ORG>".into()))?;
    let org_name = parse_org_name(&raw_org)?;
    let history_path = args
        .history
        .clone()
        .or_else(|| cfg.history.clone())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_ORG_HISTORY_PATH));

    let resolved = resolve_render_params(&cfg, &args.render, "org-overview")?;

    let exclude = if args.exclude_repos.is_empty() {
        cfg.exclude_repos.clone()
    } else {
        args.exclude_repos.clone()
    };

    // Fail-fast: validate existing snapshot schema and organization identity before network requests
    let existing_org = if let Some(read_path) = resolve_existing_snapshot_path(&history_path) {
        match HistorySnapshot::load(&read_path)? {
            HistorySnapshot::Org(o) => {
                if !o.org.is_empty() && !o.org.eq_ignore_ascii_case(org_name.as_inner()) {
                    return Err(Error::InvalidInput(format!(
                        "snapshot {} belongs to organization '{}', cannot merge data from '{}'",
                        read_path.display(),
                        o.org,
                        org_name.as_inner()
                    )));
                }
                Some(o)
            }
            HistorySnapshot::Repo(_) => {
                return Err(Error::InvalidInput(format!(
                    "snapshot {} has 'repo' schema, expected 'org'",
                    read_path.display()
                )));
            }
        }
    } else {
        None
    };

    let ua = args.user_agent.as_deref().or(cfg.user_agent.as_deref());
    let client = base_client.clone().with_user_agent(ua);

    let org_hist = fetch_org_history(
        &client,
        org_name.as_inner(),
        args.token.as_deref(),
        &exclude,
        existing_org.as_ref(),
    )?;

    let snapshot = HistorySnapshot::Org(org_hist);
    snapshot.save(&history_path)?;
    let written = render_snapshot_batch(
        &snapshot,
        &resolved.output_dir,
        resolved.file_prefix.as_inner(),
        &resolved.langs,
        &resolved.themes,
        &resolved.options,
    )?;

    eprintln!(
        "Saved org snapshot to {} and rendered {} SVG file(s) in {}",
        history_path.display(),
        written.len(),
        resolved.output_dir.display()
    );
    Ok(())
}

fn run_render(args: &RenderArgs) -> Result<()> {
    let cfg = load_optional_config(args.render.config.as_ref())?;
    let snapshot = HistorySnapshot::load(&args.input)?;
    let default_prefix = match snapshot {
        HistorySnapshot::Repo(_) => "star-chart",
        HistorySnapshot::Org(_) => "org-overview",
    };
    let resolved = resolve_render_params(&cfg, &args.render, default_prefix)?;

    let written = render_snapshot_batch(
        &snapshot,
        &resolved.output_dir,
        resolved.file_prefix.as_inner(),
        &resolved.langs,
        &resolved.themes,
        &resolved.options,
    )?;

    eprintln!(
        "Rendered {} SVG file(s) offline from {} into {}",
        written.len(),
        args.input.display(),
        resolved.output_dir.display()
    );
    Ok(())
}

fn run_demo(args: &DemoArgs) -> Result<()> {
    let langs = [Lang::En, Lang::ZhCn];
    let themes = [Theme::Dark, Theme::Light];
    let options = RenderOptions {
        no_animate: args.no_animate,
        ..RenderOptions::default()
    };

    let repo_dual = HistorySnapshot::Repo(sample_repo_history(true));
    let repo_single = HistorySnapshot::Repo(sample_repo_history(false));
    let org_board = HistorySnapshot::Org(sample_org_history());

    repo_dual.save(&args.output_dir.join("sample-repo-history.toml"))?;
    org_board.save(&args.output_dir.join("sample-org-history.toml"))?;

    let mut total = 0_usize;
    total += render_snapshot_batch(
        &repo_dual,
        &args.output_dir,
        "repo-dual-80rel",
        &langs,
        &themes,
        &options,
    )?
    .len();
    total += render_snapshot_batch(
        &repo_single,
        &args.output_dir,
        "repo-single",
        &langs,
        &themes,
        &options,
    )?
    .len();
    total += render_snapshot_batch(
        &org_board,
        &args.output_dir,
        "org-overview",
        &langs,
        &themes,
        &options,
    )?
    .len();

    eprintln!(
        "Generated {total} demo SVG charts in {}",
        args.output_dir.display()
    );
    Ok(())
}

fn run_init(args: &InitArgs) -> Result<()> {
    if args.output.exists() && !args.force {
        return Err(Error::InvalidInput(format!(
            "{} already exists (pass --force to overwrite)",
            args.output.display()
        )));
    }
    let template = r##"# fy-starchart configuration template
repo = "owner/repo"
history = "data/history.toml"
output_dir = "charts"
file_prefix = "star-chart"
themes = ["dark", "light"]
langs = ["en", "zh-CN"]
header_style = "badges"
max_release_tags = 6
release_source = "releases"
# Release date strategy: earliest (default, aligns backfilled releases) or published (suited for release-drafter)
release_date = "earliest"

[secondary]
kind = "none"
# To enable a secondary axis, set kind to "crates" / "npm" / "pypi" / "custom" and fill in:
# packages = ["my-crate"]
# custom_file = "data/metrics.csv"

# Optional primary/secondary accent color overrides:
# [colors]
# dark_primary = "#f59e0b"
# light_primary = "#d97706"
# dark_secondary = "#3fb950"
# light_secondary = "#2e7d32"
"##;
    if let Some(parent) = args.output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
    }
    std::fs::write(&args.output, template).map_err(|e| Error::io(&args.output, e))?;
    eprintln!("Wrote starter configuration to {}", args.output.display());
    Ok(())
}
