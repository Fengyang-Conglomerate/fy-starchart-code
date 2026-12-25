//! `fy-starchart`: a 100% self-hosted GitHub repository and organization star history SVG chart
//! generator with zero external service dependencies.
//!
//! This crate provides both a programmatic Rust API and the `fy-starchart` CLI with:
//! - **Fully self-hosted workflow**: a single binary handles GitHub and package-registry data
//!   fetching, incremental history snapshot archiving, and static SVG rendering with no external
//!   links or third-party hosted services;
//! - **Deterministic cross-platform layout**: monospace text-width estimation, linear Nice Numbers
//!   dual-axis grid alignment, a three-tier `SemVer` funnel with greedy NMS collision avoidance for
//!   80+ releases, and four-direction milestone placement;
//! - **Native GitHub README compatibility**: pure CSS `@keyframes` animations (with
//!   `prefers-reduced-motion` static fallback) and batch generation across languages and
//!   dark/light themes;
//! - **Offline global heatmap**: built-in offline country/city gazetteer and simplified vector
//!   world map with zero external geocoding API dependencies.

pub mod cli;
pub mod config;
pub mod date;
pub mod error;
pub mod fetch;
pub mod geo;
pub mod layout;
pub mod model;
pub mod render;
