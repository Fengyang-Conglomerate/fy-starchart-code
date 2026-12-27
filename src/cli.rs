//! Command-line interface (CLI) and end-to-end workflow orchestration: `repo` / `org` / `render` / `demo` / `init`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::config::{ColorOverrides, FileConfig, HeaderStyle, Lang, ReleaseSource, Theme};
use crate::date::NaiveDate;
use crate::error::{Error, Result};
use crate::fetch::HttpClient;
use crate::fetch::crates_io::fetch_crates_downloads;
use crate::fetch::custom::load_custom_series;
use crate::fetch::github::{fetch_org_history, fetch_repo_history_with_source};
use crate::fetch::npm::fetch_npm_downloads;
use crate::fetch::pypi::fetch_pypi_downloads;
use crate::model::{HistorySnapshot, RepoHistory, SecondaryKind, SecondarySeries};
use crate::refined::parse_hex_color_for_field;
use crate::render::{RenderOptions, render_snapshot_batch};

pub use crate::model::{sample_org_history, sample_repo_history};

/// Top-level CLI arguments for `fy-starchart`.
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

/// Supported subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Fetch and render a single repository star history chart (with optional secondary axis).
    Repo(RepoArgs),
    /// Fetch and render an organization overview board (cumulative stars + offline world heatmap).
    Org(OrgArgs),
    /// Render SVGs completely offline from an existing history JSON snapshot.
    Render(RenderArgs),
    /// Generate offline showcase SVGs (repo single/dual-axis, 80-release stress test, org board).
    Demo(DemoArgs),
    /// Write a starter `fy-starchart.toml` configuration template.
    Init(InitArgs),
}

/// CLI header metric style argument enum.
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

/// CLI release event source argument enum.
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

/// Shared rendering arguments.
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
    /// Incremental history JSON snapshot path (default: `data/history.json`).
    #[arg(long)]
    pub history: Option<PathBuf>,
    /// Release event source (`releases` default, or opt-in `tags`).
    #[arg(long)]
    pub release_source: Option<ReleaseSourceArg>,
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
    /// Incremental org history JSON snapshot path (default: `data/org-history.json`).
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

/// Arguments for the offline `render` subcommand.
#[derive(Debug, Args)]
pub struct RenderArgs {
    /// Existing history JSON snapshot file (repo or org schema).
    #[arg(short, long)]
    pub input: PathBuf,
    /// Shared rendering options.
    #[command(flatten)]
    pub render: CommonRenderArgs,
}

/// Arguments for the offline `demo` subcommand.
#[derive(Debug, Args)]
pub struct DemoArgs {
    /// Output directory for showcase SVGs and sample JSON snapshots.
    #[arg(short, long, default_value = "demo-output")]
    pub output_dir: PathBuf,
    /// Disable pure CSS `@keyframes` animations.
    #[arg(long)]
    pub no_animate: bool,
}

/// Arguments for the `init` configuration template subcommand.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Destination path for starter config file.
    #[arg(short, long, default_value = "fy-starchart.toml")]
    pub output: PathBuf,
    /// Overwrite if the file already exists.
    #[arg(long)]
    pub force: bool,
}

/// Executes a parsed CLI command.
///
/// # Errors
///
/// Returns [`Error`] if config parsing, network fetching, or SVG rendering fails.
pub fn run(cli: Cli) -> Result<()> {
    run_with_client(cli, &HttpClient::new(None))
}

/// Executes a parsed CLI command using a custom [`HttpClient`] (supporting custom API base URLs and backoff settings).
///
/// If `user_agent` is explicitly specified via CLI arguments or config file, it overrides the client's `User-Agent` while preserving endpoints and retry backoff settings.
///
/// # Errors
///
/// Returns [`Error`] if config parsing, network fetching, or SVG rendering fails.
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
    file_prefix: String,
    langs: Vec<Lang>,
    themes: Vec<Theme>,
    options: RenderOptions,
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
    let file_prefix = common
        .file_prefix
        .clone()
        .or_else(|| cfg.file_prefix.clone())
        .unwrap_or_else(|| default_prefix.to_string());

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

fn fetch_optional_secondary(
    client: &HttpClient,
    cfg: &FileConfig,
    args: &RepoArgs,
    fetched: &RepoHistory,
    existing_repo: Option<&RepoHistory>,
) -> Result<Option<SecondarySeries>> {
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
        SecondaryKind::None => Ok(None),
        SecondaryKind::Crates => {
            fetch_crates_downloads(client, &packages, label_en, label_zh).map(Some)
        }
        SecondaryKind::Npm => {
            let start = fetched
                .stars
                .first()
                .map_or_else(NaiveDate::today_utc, |p| p.date);
            fetch_npm_downloads(client, &packages, start, label_en, label_zh).map(Some)
        }
        SecondaryKind::Pypi => {
            let existing_sec = existing_repo.and_then(|r| r.secondary.as_ref());
            fetch_pypi_downloads(client, &packages, existing_sec, label_en, label_zh).map(Some)
        }
        SecondaryKind::Custom => {
            let file = custom_file.ok_or_else(|| {
                Error::InvalidInput("missing --custom-file when secondary kind is 'custom'".into())
            })?;
            load_custom_series(&file, label_en, label_zh).map(Some)
        }
    }
}

fn run_repo(args: &RepoArgs, base_client: &HttpClient) -> Result<()> {
    let cfg = load_optional_config(args.render.config.as_ref())?;
    let repo = args
        .repo
        .clone()
        .or_else(|| cfg.repo.clone())
        .ok_or_else(|| Error::InvalidInput("missing required --repo owner/repo".into()))?;
    let history_path = args
        .history
        .clone()
        .or_else(|| cfg.history.clone())
        .unwrap_or_else(|| PathBuf::from("data/history.json"));

    let resolved = resolve_render_params(&cfg, &args.render, "star-chart")?;
    let ua = args.user_agent.as_deref().or(cfg.user_agent.as_deref());
    let client = base_client.clone().with_user_agent(ua);

    // Load any existing history snapshot first to incrementally preserve earlier archived points
    let existing_repo = if history_path.exists() {
        match HistorySnapshot::load(&history_path)? {
            HistorySnapshot::Repo(r) => Some(r),
            HistorySnapshot::Org(_) => {
                return Err(Error::InvalidInput(format!(
                    "snapshot {} has 'org' schema, expected 'repo'",
                    history_path.display()
                )));
            }
        }
    } else {
        None
    };

    let release_source = args
        .release_source
        .map_or(cfg.release_source, ReleaseSource::from);
    let mut fetched =
        fetch_repo_history_with_source(&client, &repo, args.token.as_deref(), release_source)?;
    fetched.secondary =
        fetch_optional_secondary(&client, &cfg, args, &fetched, existing_repo.as_ref())?;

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
        &resolved.file_prefix,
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
    let org = args
        .org
        .clone()
        .or_else(|| cfg.org.clone())
        .ok_or_else(|| Error::InvalidInput("missing required --org <ORG>".into()))?;
    let history_path = args
        .history
        .clone()
        .or_else(|| cfg.history.clone())
        .unwrap_or_else(|| PathBuf::from("data/org-history.json"));

    let resolved = resolve_render_params(&cfg, &args.render, "org-overview")?;

    let exclude = if args.exclude_repos.is_empty() {
        cfg.exclude_repos.clone()
    } else {
        args.exclude_repos.clone()
    };

    let existing_org = if history_path.exists() {
        match HistorySnapshot::load(&history_path)? {
            HistorySnapshot::Org(o) => Some(o),
            HistorySnapshot::Repo(_) => {
                return Err(Error::InvalidInput(format!(
                    "snapshot {} has 'repo' schema, expected 'org'",
                    history_path.display()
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
        &org,
        args.token.as_deref(),
        &exclude,
        existing_org.as_ref(),
    )?;

    let snapshot = HistorySnapshot::Org(org_hist);
    snapshot.save(&history_path)?;
    let written = render_snapshot_batch(
        &snapshot,
        &resolved.output_dir,
        &resolved.file_prefix,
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
        &resolved.file_prefix,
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

    repo_dual.save(&args.output_dir.join("sample-repo-history.json"))?;
    org_board.save(&args.output_dir.join("sample-org-history.json"))?;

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
repo = "Fengyang-Conglomerate/fy-refine-code"
history = "data/history.json"
output_dir = "charts"
file_prefix = "star-chart"
themes = ["dark", "light"]
langs = ["en", "zh-CN"]
header_style = "badges"
max_release_tags = 6
release_source = "releases"

[secondary]
kind = "crates"
packages = ["fy-refine", "fy-refine-core", "fy-refine-macro"]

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
