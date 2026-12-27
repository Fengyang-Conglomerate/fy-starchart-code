//! Configuration file (`fy-starchart.toml`) and rendering/fetching option types.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::SecondaryKind;
use crate::refined::{HexColor, deserialize_opt_hex_color, parse_repo_id, parse_trimmed_name};

pub use crate::refined::is_valid_hex_color;

/// Header metric display style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HeaderStyle {
    /// Native self-drawn dual-segment pill badges (default).
    #[default]
    Badges,
    /// Minimalist inline line legend.
    Legend,
}

/// Repository release event source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReleaseSource {
    /// Read published GitHub Releases only (`/releases`, default, following standard release practice).
    #[default]
    Releases,
    /// Explicitly read Git Tags (`/tags`) and resolve commit dates (useful for repositories without GitHub Releases).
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
    /// Returns the output filename slug (`dark` / `light`).
    #[must_use]
    pub const fn file_slug(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// Chart language.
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
    /// Returns the output filename slug (`en` / `zh-CN`).
    #[must_use]
    pub const fn file_slug(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
        }
    }

    /// Returns `true` if the language is Simplified Chinese.
    #[must_use]
    pub const fn is_zh(self) -> bool {
        matches!(self, Self::ZhCn)
    }
}

/// Optional primary/secondary accent color overrides (allowing projects to match brand colors; all values are statically verified by `fy-refine` as valid `#RGB` / `#RRGGBB` hex colors).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorOverrides {
    /// Dark-mode primary accent for stars (e.g. `#f59e0b`).
    #[serde(default, deserialize_with = "deserialize_opt_hex_color")]
    pub dark_primary: Option<HexColor>,
    /// Light-mode primary accent for stars (e.g. `#d97706`).
    #[serde(default, deserialize_with = "deserialize_opt_hex_color")]
    pub light_primary: Option<HexColor>,
    /// Dark-mode secondary accent for the secondary axis and releases (e.g. `#3fb950`).
    #[serde(default, deserialize_with = "deserialize_opt_hex_color")]
    pub dark_secondary: Option<HexColor>,
    /// Light-mode secondary accent for the secondary axis and releases (e.g. `#2e7d32`).
    #[serde(default, deserialize_with = "deserialize_opt_hex_color")]
    pub light_secondary: Option<HexColor>,
}

/// Top-level declarative `fy-starchart.toml` configuration model.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileConfig {
    /// Target single repository full name (`owner/repo`).
    pub repo: Option<String>,
    /// Target GitHub organization login (for organization overview boards).
    pub org: Option<String>,
    /// Repository names to exclude in org mode (e.g. `.github`).
    #[serde(default)]
    pub exclude_repos: Vec<String>,
    /// Incremental history JSON snapshot path (default: `data/history.json`).
    pub history: Option<PathBuf>,
    /// Output directory for generated SVGs (default: `charts`).
    pub output_dir: Option<PathBuf>,
    /// Output filename prefix (defaults to `star-chart` for repo mode, `org-overview` for org mode).
    pub file_prefix: Option<String>,
    /// Output themes to render (default: `[dark, light]`).
    #[serde(default)]
    pub themes: Vec<Theme>,
    /// Output languages to render (default: `[en, zh-CN]`).
    #[serde(default)]
    pub langs: Vec<Lang>,
    /// Header metric style (default: `badges`).
    pub header_style: Option<HeaderStyle>,
    /// Disable pure CSS animations (default: `false`, enabling animations with `prefers-reduced-motion` fallback).
    #[serde(default)]
    pub no_animate: bool,
    /// Maximum number of release pills in the top track (default: `6`).
    pub max_release_tags: Option<usize>,
    /// Release event source (default: `releases`, or opt-in `tags`).
    #[serde(default)]
    pub release_source: ReleaseSource,
    /// Secondary axis configuration.
    #[serde(default)]
    pub secondary: SecondaryConfig,
    /// Optional primary/secondary accent color overrides.
    #[serde(default)]
    pub colors: ColorOverrides,
    /// Contact `User-Agent` header used for `crates.io` and other HTTP requests.
    pub user_agent: Option<String>,
}

/// Secondary axis provider configuration section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondaryConfig {
    /// Secondary metric provider kind (default: `none`).
    #[serde(default)]
    pub kind: SecondaryKind,
    /// Package names (`crates.io`, `npm`, and `PyPI` all support single- and multi-package aggregation).
    #[serde(default)]
    pub packages: Vec<String>,
    /// Custom time-series file path (required when `kind = "custom"`; supports JSON or CSV).
    pub custom_file: Option<PathBuf>,
    /// Optional custom English label.
    pub label_en: Option<String>,
    /// Optional custom Chinese label.
    pub label_zh: Option<String>,
}

impl FileConfig {
    /// Loads configuration from a TOML file.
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

    /// Validates boundary constraints on declared configuration fields (repository ID format, non-empty organization name, and non-blank package entries).
    ///
    /// Note: hex color fields are statically verified by [`HexColor`] at construction and deserialization time, so no redundant validation is needed here.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if the repository ID is invalid, the organization name is blank, or `secondary.packages` contains only blank entries.
    pub fn validate(&self) -> Result<()> {
        if let Some(repo) = &self.repo {
            let _ = parse_repo_id(repo)?;
        }
        if let Some(org) = &self.org {
            let _ = parse_trimmed_name("org", org)?;
        }
        if !self.secondary.packages.is_empty()
            && self.secondary.packages.iter().all(|p| p.trim().is_empty())
        {
            return Err(Error::InvalidInput(
                "secondary.packages cannot contain only blank entries".into(),
            ));
        }
        Ok(())
    }
}
