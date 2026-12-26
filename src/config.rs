//! Configuration file (`fy-starchart.toml`) and rendering/fetching option types.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::SecondaryKind;

/// Header metric display style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HeaderStyle {
    /// Native two-segment pill badges (default).
    #[default]
    Badges,
    /// Minimalist inline line legend.
    Legend,
}

/// Data source for repository release events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReleaseSource {
    /// Read published GitHub Releases only (`/releases`, default).
    #[default]
    Releases,
    /// Explicitly read `SemVer` Git Tags (`/tags`) and resolve commit dates.
    Tags,
}

/// Chart color theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    /// GitHub dark theme (`#0d1117`).
    Dark,
    /// GitHub light theme (`#ffffff`).
    Light,
}

impl Theme {
    /// Return the filename slug (`dark` or `light`).
    #[must_use]
    pub const fn file_slug(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// Chart output language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    /// English.
    #[serde(rename = "en")]
    En,
    /// Simplified Chinese.
    #[serde(rename = "zh-CN", alias = "zh", alias = "zh-cn")]
    ZhCn,
}

impl Lang {
    /// Return the filename slug (`en` or `zh-CN`).
    #[must_use]
    pub const fn file_slug(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
        }
    }

    /// Return whether this language is Simplified Chinese.
    #[must_use]
    pub const fn is_zh(self) -> bool {
        matches!(self, Self::ZhCn)
    }
}

/// Optional primary and secondary accent color overrides for project branding.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorOverrides {
    /// Primary star accent color in dark mode (e.g., `#f59e0b`).
    pub dark_primary: Option<String>,
    /// Primary star accent color in light mode (e.g., `#d97706`).
    pub light_primary: Option<String>,
    /// Secondary axis and release accent color in dark mode (e.g., `#3fb950`).
    pub dark_secondary: Option<String>,
    /// Secondary axis and release accent color in light mode (e.g., `#2e7d32`).
    pub light_secondary: Option<String>,
}

/// Top-level declarative configuration model for `fy-starchart.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileConfig {
    /// Target repository in `owner/repo` format.
    pub repo: Option<String>,
    /// Target GitHub organization login (for organization overview boards).
    pub org: Option<String>,
    /// Repository names to exclude in organization mode (e.g., `.github`).
    #[serde(default)]
    pub exclude_repos: Vec<String>,
    /// Path to the history snapshot JSON file (default: `data/history.json`).
    pub history: Option<PathBuf>,
    /// Output directory for SVG charts (default: `charts`).
    pub output_dir: Option<PathBuf>,
    /// Output filename prefix (defaults to `star-chart` for repos and `org-overview` for orgs).
    pub file_prefix: Option<String>,
    /// Output themes (default: `[dark, light]`).
    #[serde(default)]
    pub themes: Vec<Theme>,
    /// Output languages (default: `[en, zh-CN]`).
    #[serde(default)]
    pub langs: Vec<Lang>,
    /// Header style (default: `badges`).
    pub header_style: Option<HeaderStyle>,
    /// Disable pure CSS animations (default: `false`; animations include
    /// `prefers-reduced-motion` fallback).
    #[serde(default)]
    pub no_animate: bool,
    /// Maximum number of release pills in the top release track (default: `6`).
    pub max_release_tags: Option<usize>,
    /// Data source for release events (default: `releases`; optional opt-in: `tags`).
    #[serde(default)]
    pub release_source: ReleaseSource,
    /// Secondary axis configuration.
    #[serde(default)]
    pub secondary: SecondaryConfig,
    /// Optional primary/secondary accent color overrides.
    #[serde(default)]
    pub colors: ColorOverrides,
    /// Custom `User-Agent` header (recommended with contact info for `crates.io` requests).
    pub user_agent: Option<String>,
}

/// Secondary axis package-provider configuration section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondaryConfig {
    /// Provider kind (default: `none`).
    #[serde(default)]
    pub kind: SecondaryKind,
    /// Package names (supports multi-package workspace aggregation for `crates.io`, and single or
    /// aggregated packages for `npm`/`pypi`).
    #[serde(default)]
    pub packages: Vec<String>,
    /// Custom time-series file path (required when `kind = "custom"`; supports JSON or CSV).
    pub custom_file: Option<PathBuf>,
    /// Optional custom English badge label.
    pub label_en: Option<String>,
    /// Optional custom Chinese badge label.
    pub label_zh: Option<String>,
}

impl FileConfig {
    /// Load configuration from a TOML file.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if reading the file or parsing TOML fails.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
        toml::from_str(&text).map_err(|source| Error::Toml {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Validate configured hex color strings (`#RGB` or `#RRGGBB`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if any color override is not a valid hex color.
    pub fn validate(&self) -> Result<()> {
        for (field, val) in [
            ("colors.dark_primary", &self.colors.dark_primary),
            ("colors.light_primary", &self.colors.light_primary),
            ("colors.dark_secondary", &self.colors.dark_secondary),
            ("colors.light_secondary", &self.colors.light_secondary),
        ] {
            if let Some(color) = val
                && !is_valid_hex_color(color)
            {
                return Err(Error::InvalidInput(format!(
                    "{field} must be a hex color like #f59e0b, got '{color}'"
                )));
            }
        }
        Ok(())
    }
}

/// Return whether `s` is a valid `#RGB` or `#RRGGBB` hex color.
#[must_use]
pub fn is_valid_hex_color(s: &str) -> bool {
    let Some(hex) = s.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 3 || hex.len() == 6) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}
