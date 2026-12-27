# Changelog

English | [简体中文](CHANGELOG.zh-CN.md)

All notable changes to `fy-starchart` will be documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-27

### Breaking Changes

- **Refined Domain Type Boundaries**: Changed all four color fields on `ColorOverrides` to `Option<HexColor>` and `CountryStat::code` to a `fy-refine`-proven `CountryCode`; added the public `refined` module exposing `HexColor`, `CountryCode`, `RepoId`, `TrimmedName`, `NonEmptyPoints`, and their validation rules and parsers.
- **More Accurate Offline Region Mapping**: Changed `geo::world_map::country_to_region` to return `Option<MapRegion>` instead of `MapRegion`, so unknown country codes are no longer silently mapped to Asia.

### Added

- **White-Box Zero-`unsafe` Refinement Boundaries via `fy-refine 0.3`**: Implemented `HexColor` (`#RGB`/`#RRGGBB`, eliminating SVG attribute injection at the library API boundary), `CountryCode` (ISO 3166-1 alpha-2), `RepoId` (single-pass `owner/repo` split blocking path traversal), `TrimmedName`, and `NonEmptyPoints` using `EqByte`/`NeByte`, `SplitOnceByte`, `IsTrimmed` (`O(1)` leading/trailing whitespace check), `Subset::{first_inner, last_inner}` (bounds-free non-empty slice access), and zero-recheck DST `ToOwned`, paired with user-friendly English error messages.
- **Feature-Gated Architecture**: Added optional `cli` and `fetch` Cargo features (both enabled by default); downstream Rust crates can set `default-features = false` for a pure offline layout and SVG rendering engine with zero `clap`/`ureq`/`rustls` dependencies.
- **Injectable HTTP Endpoints & Backoff Policy**: Added API base URL and retry/delay configuration methods to `HttpClient` along with `cli::run_with_client`, supporting GitHub Enterprise Server / mirrors and pure-stdlib local HTTP/1.1 end-to-end testing.
- **CLI & Composite Action Enhancements**: Added `--animate` to override `no_animate = true` from `fy-starchart.toml`, exposed all common rendering/color/org-exclusion inputs in `action.yml` with strict `mode` validation, and refactored `release.yml` to reuse `star-history.yml` via `workflow_call` to eliminate workflow duplication.

### Fixed

- **Organization Fetching & Cache Robustness**: Fixed whitespace-only `GITHUB_TOKEN` values being treated as authenticated (triggering rate limits), repositories lacking weekly stats skipping paginated `/stargazers` fallback, historical `existing.stars` points being dropped on incremental updates, and rate-limit or transient errors permanently poisoning the `user_locations` cache; added a per-run cap on new user profile lookups.
- **Single-Repo Fetching & Merge Semantics**: Fixed exhausted HTTP 202 retries on `/stargazers/history` not falling back to `/stargazers`, early-year 404 chunks in the npm adapter aborting and discarding later downloads, whitespace-only package lists silently returning zero, leading CSV comments preventing header skipping, and unstripped UTF-8 BOMs; updated `RepoHistory::try_merge_with` to verify repository identity, allow `--secondary none` to explicitly disable the secondary axis, and prune deleted releases.
- **Layout, Rendering, Date, and Geo Accuracy**: Scaled axes and milestones to true series peaks (preventing clipping on non-monotonic or custom series); sorted same-day releases numerically by `SemVer`, included release dates in the chart time bounds, and supported `--max-release-tags 0`; enforced strict ASCII digit and ISO separator checks during date parsing; enforced word boundaries on English substring matches in the offline geo dictionary (eliminating false positives such as `"Indiana"` matching India) and stopped mapping unknown codes to Asia via `Option<MapRegion>`; added ultra-long org name truncation, defensive sorting for unsorted country lists, and true proportional bar widths for Top 2 regions on organization boards.

### Documentation & Tests

- Added runnable Rustdoc examples (doc-tests) for public library entrypoints and expanded the bilingual READMEs with installation instructions, full `fy-starchart.toml` field reference, Composite Action input table, and custom CSV/JSON format documentation.
- Expanded integration tests covering data fetchers, CLI end-to-end flows, the binary entrypoint, refined domain types, and edge-case regressions, raising line coverage above 95%.

## [0.1.2] - 2026-12-26

### Fixed

- **Full Static SVG Renderer Visibility**: Removed base-class `opacity:0`, `transform:scaleX(0)`, and static `stroke-dashoffset` rules from `src/render/css.rs`, moving start/end states into `@keyframes` with `animation: ... both`. Browsers preserve smooth entrance animations while static rasterizers (ImageMagick / librsvg), PDF exports, and non-animated viewers render 100% of all chart layers.
- **`action.yml` Config File Precedence**: Changed config-overridable `action.yml` input defaults to empty strings and passed CLI flags only when explicitly set, restoring `CLI > fy-starchart.toml > CLI defaults` precedence and fixing the `org`-mode default snapshot path override.
- **Backfilled GitHub Release Dates**: Updated `fetch_releases` (`resolve_release_date`) to take `min(published_at, created_at)` so retroactively created GitHub Releases preserve their original tag/commit dates rather than collapsing onto the backfill day.
- **Single-Day Release Pill Alignment**: Aligned single-day repository releases (`min_date == max_date`) to the right plot boundary alongside the endpoint dot.

### Changed

- **Composite Action Binary Caching & Concurrency Guard**: Updated `action.yml` description to match its snapshot/SVG generation scope and added source-hash binary caching via `actions/cache@v6` (skipping toolchain installation and compilation on cache hit); unified `release.yml` and `star-history.yml` under the `star-history` concurrency group with `cancel-in-progress: false`.
- **Docs, Packaging & Tests**: Added ready-to-use GitHub Actions templates to the bilingual READMEs, set `documentation` and `exclude` in `Cargo.toml` to keep `.crate` archives lean, and expanded tests for static CSS invariants, release date resolution, single-day placement, and CLI/config precedence.

## [0.1.1] - 2026-12-26

### Fixed

- **Dual-Axis Endpoint Alignment & Monotone Cubic Smoothing**: Align both primary star and optional secondary cumulative series to the unified `[min_date, max_date]` calendar range (prepending `(min_date, 0)` on the primary series when stars start later, and extending both trailing tails flat to `max_date`); upgrade secondary-axis smoothing to non-uniform Fritsch-Carlson `monotoneX` cubic Hermite interpolation to prevent horizontal backtracking loops across uneven intervals and eliminate overshoot on flat tails.
- **Boundary Release Tag Preservation**: Prevent top-track release pills falling on `min_date` or `max_date` from being silently dropped by clamping pill boxes inside the plot bounds while keeping exact calendar dashed locator lines (`anchor_x`); always preserve full `vX.Y.Z` labels for non-zero patch versions shown in the top track.

### Added

- **Opt-In `--release-source` (`releases` / `tags`)**: Keep published GitHub Releases (`releases`) as the strict default while adding explicit `--release-source tags` support (plus `release_source` in `fy-starchart.toml` and `release-source` in `action.yml`) to resolve `SemVer` Git Tags and their commit dates when needed.
- **Dogfooding & CI Polish**: Added `cargo-llvm-cov` with Codecov OIDC reporting, automated tag-triggered bilingual GitHub Release and `star-history` refresh workflows, dogfooded `fy-starchart`'s own Star History chart, and standardized the four-group README badge order with centered full-width SVG rendering.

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
