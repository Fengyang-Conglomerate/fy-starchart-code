# Changelog

English | [简体中文](CHANGELOG.zh-CN.md)

All notable changes to `fy-starchart` will be documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-26

### Added

- **Core Layout & Collision-Avoidance Engine**:
  - Linear Nice Numbers tick solver (fixed 4 intervals with forced dual-axis horizontal grid alignment) and compact number formatting;
  - Deterministic monospace text-width estimation, adaptive single/two-row headers, native zero-external-link two-tone pill badges, and a minimalist line legend;
  - Three-tier SemVer funnel, 14-day star-velocity inflection weighting, and greedy NMS curation for 80+ releases with subtle X-axis baseline ticks for all releases;
  - Magnitude-adaptive milestone tiering and a four-way AABB collision-avoidance solver.
- **Dual-Theme, Multilingual Pure-CSS Animated SVG Renderer**:
  - Supports single-repository charts (`740 × 298` / auto-wrapped `740 × 316`) and organization dual-panel boards (`740 × 320`);
  - Batch-renders `en` / `zh-CN` × `dark` / `light` static SVGs with pure-CSS `@keyframes` animations, `prefers-reduced-motion` static fallback, and optional primary/secondary brand color overrides.
- **Multi-Ecosystem Data Adapters & Offline Geo Module**:
  - GitHub `/stargazers/history` (with HTTP 202 retries and paginated `/stargazers` fallback), `/releases`, and multi-repo organization aggregation with incremental user `location` caching;
  - Pluggable secondary-axis adapters for `crates.io` (multi-crate workspace aggregation with `<= 1 req/s` polite throttling), `npm`, `PyPI`, and local JSON/CSV custom time series;
  - Offline multilingual ISO 3166-1 country/city dictionary and original simplified vector world heatmap.
- **CLI & Automation Delivery**:
  - Five subcommands (`repo`, `org`, `render`, `demo`, `init`), declarative `fy-starchart.toml` configuration, and a reusable Composite GitHub Action (`action.yml`).
