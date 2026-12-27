//! Dual-theme, bilingual pure-CSS animated SVG rendering engine.
//!
//! # Examples
//!
//! ```
//! use fy_starchart::config::{ColorOverrides, Lang, Theme};
//! use fy_starchart::model::sample_org_history;
//! use fy_starchart::refined::parse_hex_color;
//! use fy_starchart::render::{RenderOptions, render_org};
//!
//! let options = RenderOptions {
//!     no_animate: true,
//!     colors: ColorOverrides {
//!         dark_primary: Some(parse_hex_color("#f59e0b").unwrap()),
//!         ..ColorOverrides::default()
//!     },
//!     ..RenderOptions::default()
//! };
//! let svg = render_org(&sample_org_history(), Theme::Dark, Lang::ZhCn, &options);
//! assert!(svg.contains(r#"viewBox="0 0 740 320""#));
//! assert!(!svg.contains("<style>"));
//! ```

pub mod css;
pub mod org;
pub mod repo;
pub mod theme;

use std::path::{Path, PathBuf};

use crate::config::{ColorOverrides, HeaderStyle, Lang, Theme};
use crate::error::{Error, Result};
use crate::model::{HistorySnapshot, OrgHistory, RepoHistory};
use crate::refined::parse_file_prefix;

/// Common configuration options for SVG rendering.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Header style (defaults to self-drawn two-tone pill badges, `HeaderStyle::Badges`).
    pub header_style: HeaderStyle,
    /// Disables pure-CSS animations when `true` (default `false`).
    pub no_animate: bool,
    /// Maximum number of featured release tags in the header track (default `6`).
    pub max_release_tags: usize,
    /// Optional primary and secondary color overrides.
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

/// Metadata for an SVG file written during batch rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedFile {
    /// Rendered language.
    pub lang: Lang,
    /// Rendered theme.
    pub theme: Theme,
    /// Output file path.
    pub path: PathBuf,
}

/// Renders and writes SVG files across a language x theme matrix (e.g., `star-chart.en.dark.svg`).
///
/// # Errors
///
/// Returns [`Error`] if `file_prefix` is invalid (contains path separators, `..`, NUL, or is empty), or if creating the output directory or writing any SVG file fails.
pub fn render_snapshot_batch(
    snapshot: &HistorySnapshot,
    output_dir: &Path,
    file_prefix: &str,
    langs: &[Lang],
    themes: &[Theme],
    options: &RenderOptions,
) -> Result<Vec<RenderedFile>> {
    let prefix = parse_file_prefix(file_prefix)?;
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
                "{}.{}.{}.svg",
                prefix.as_inner(),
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

/// Renders a single-repository SVG string directly.
#[must_use]
pub fn render_repo(
    history: &RepoHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    repo::render_repo_svg(history, theme, lang, options)
}

/// Renders a dual-panel organization overview SVG string directly.
#[must_use]
pub fn render_org(
    history: &OrgHistory,
    theme: Theme,
    lang: Lang,
    options: &RenderOptions,
) -> String {
    org::render_org_svg(history, theme, lang, options)
}
