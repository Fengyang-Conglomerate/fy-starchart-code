//! `fy-starchart`: a 100% self-hosted, zero-external-service GitHub repository and organization
//! star history SVG chart generator.
//!
//! This crate provides both a programmatic Rust API and a CLI binary with the following highlights:
//! - **Fully self-hosted**: a single binary fetches GitHub / package registry data, atomically
//!   persists compact TOML/JSON incremental history snapshots, and renders static SVGs with zero
//!   external links or third-party online services;
//! - **Opt-in feature gating**: `cli` and `fetch` are enabled by default; disable default features
//!   (`default-features = false`) when embedding as a pure offline, zero-network layout and SVG
//!   rendering library;
//! - **Static refinement type boundaries**: [`refined::HexColor`], [`refined::CountryCode`],
//!   [`refined::RepoId`], [`refined::OrgName`], [`refined::PackageName`],
//!   [`refined::FilePrefix`], [`refined::NonEmptyPoints`], and finite double-precision
//!   [`refined::SvgCoord`] (`RationalF64`) built on `fy-refine` enforce core invariants at compile
//!   time and type boundaries;
//! - **Deterministic cross-platform layout**: monospace width estimation, Nice Numbers dual-axis
//!   aligned grids, a three-tier `SemVer` funnel + greedy NMS preventing overlap across 80+
//!   releases, and four-direction milestone collision avoidance;
//! - **GitHub README native compatibility**: pure CSS `@keyframes` animations (with
//!   `prefers-reduced-motion` static fallback) and batch generation across languages and
//!   dark/light themes;
//! - **Offline global heatmap**: built-in country/city gazetteer and simplified vector world map
//!   with zero external geocoding API calls.
//!
//! # Quick Start (Offline Rendering API)
//!
//! ```
//! use fy_starchart::config::{Lang, Theme};
//! use fy_starchart::date::NaiveDate;
//! use fy_starchart::model::{DailyPoint, RepoHistory};
//! use fy_starchart::render::{RenderOptions, render_repo};
//!
//! let history = RepoHistory {
//!     repo: "Fengyang-Conglomerate/fy-starchart-code".to_string(),
//!     updated_at: NaiveDate::from_ymd(2026, 12, 26).unwrap(),
//!     stars: vec![
//!         DailyPoint { date: NaiveDate::from_ymd(2026, 10, 1).unwrap(), value: 12 },
//!         DailyPoint { date: NaiveDate::from_ymd(2026, 12, 26).unwrap(), value: 180 },
//!     ],
//!     releases: vec![],
//!     secondary: None,
//! };
//!
//! let svg = render_repo(&history, Theme::Dark, Lang::En, &RenderOptions::default());
//! assert!(svg.starts_with("<svg "));
//! assert!(svg.contains("fy-starchart-code"));
//! ```

#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "cli")]
#[cfg_attr(docsrs, doc(cfg(feature = "cli")))]
pub mod cli;
pub mod config;
pub mod date;
pub mod error;
#[cfg(feature = "fetch")]
#[cfg_attr(docsrs, doc(cfg(feature = "fetch")))]
pub mod fetch;
pub mod geo;
pub mod layout;
pub mod model;
pub mod refined;
pub mod render;
