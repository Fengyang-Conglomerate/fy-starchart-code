//! Dual-theme, multilingual SVG rendering engine with pure-CSS animations.

pub mod css;
pub mod org;
pub mod repo;
pub mod theme;

use std::path::{Path, PathBuf};

use crate::config::{ColorOverrides, HeaderStyle, Lang, Theme};
use crate::error::{Error, Result};
use crate::model::{HistorySnapshot, OrgHistory, RepoHistory};

/// Common configuration options for SVG rendering.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Header style (defaults to self-drawn two-tone pill badges, `HeaderStyle::Badges`).
    pub header_style: HeaderStyle,
    /// Disables pure-CSS animations when `true` (defaults to `false`).
    pub no_animate: bool,
    /// Maximum number of curated release tags shown in the top track (defaults to `6`).
    pub max_release_tags: usize,
    /// Optional primary/secondary color overrides.
    pub colors: ColorOverrides,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            header_style: HeaderStyle::Badges,
            no_animate: false,
            max_release_tags: 6,
            colors: ColorOverrides::default(),
        }
    }
}

/// Record of a batch-rendered SVG file written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedFile {
    /// Output language.
    pub lang: Lang,
    /// Output theme.
    pub theme: Theme,
    /// Output file path.
    pub path: PathBuf,
}

/// Batch-renders and writes SVG files across a language x theme matrix (e.g., `star-chart.en.dark.svg`).
///
/// # Errors
///
/// Returns [`Error::Io`] if creating the output directory or writing any SVG file fails.
pub fn render_snapshot_batch(
    snapshot: &HistorySnapshot,
    output_dir: &Path,
    file_prefix: &str,
    langs: &[Lang],
    themes: &[Theme],
    options: &RenderOptions,
) -> Result<Vec<RenderedFile>> {
    std::fs::create_dir_all(output_dir).map_err(|e| Error::io(output_dir, e))?;

    let mut written = Vec::with_capacity(langs.len() * themes.len());
    for &lang in langs {
        for &theme in themes {
            let svg = match snapshot {
                HistorySnapshot::Repo(repo_hist) => {
                    repo::render_repo_svg(repo_hist, theme, lang, options)
                }
                HistorySnapshot::Org(org_hist) => {
                    org::render_org_svg(org_hist, theme, lang, options)
                }
            };
            let filename = format!(
                "{file_prefix}.{}.{}.svg",
                lang.file_slug(),
                theme.file_slug()
            );
            let path = output_dir.join(filename);
            std::fs::write(&path, svg).map_err(|e| Error::io(&path, e))?;
            written.push(RenderedFile { lang, theme, path });
        }
    }
    Ok(written)
}

/// Directly renders a single-repository SVG string.
#[must_use]
pub fn render_repo(
    history: &RepoHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    repo::render_repo_svg(history, theme, lang, options)
}

/// Directly renders an organization dual-panel board SVG string.
#[must_use]
pub fn render_org(
    history: &OrgHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    org::render_org_svg(history, theme, lang, options)
}
