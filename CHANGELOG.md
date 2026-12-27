# Changelog

English | [简体中文](CHANGELOG.zh-CN.md)

All notable changes to `fy-starchart` will be documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).

## [0.3.0] - 2026-12-27

### Breaking Changes

- **Forward-Compatible Public Enums**: Marked `Error`, `SecondaryKind`, `HistorySnapshot`, `HeaderStyle`, `ReleaseSource`, `ReleaseDateStrategy`, `Theme`, `Lang`, `MapRegion`, and `HeatTier` as `#[non_exhaustive]` to allow non-breaking future variant additions.
- **Unified `Error::Toml` Variant**: Refactored `Error::Toml` into `{ context, source: Box<dyn std::error::Error + Send + Sync> }` to cover both TOML deserialization and serialization errors across config and snapshot files.
- **Stricter Repository ID Validation & Default TOML Snapshots**: `parse_repo_id` now strictly requires `owner/repo` without tolerating leading/trailing slashes; default incremental snapshot paths in the CLI and Composite Action switched to `data/history.toml` (`data/org-history.toml` for org mode), while preserving full `.json` support and automatic lossless migration from legacy `.json` files.
- **Secondary Series Package Metadata & Explicit `npm` 404 Errors**: Added optional `packages: Vec<String>` to `SecondarySeries` to track normalized package lists; `fetch_npm_downloads` now returns `Err(Error::Http)` when every time chunk returns `404` instead of silently reporting `0`.

### Added

- **Finite `f64` SVG Coordinate Safety via `fy-refine 0.4` `RationalF64`**: Upgraded `fy-refine` to `0.4` and added `SvgCoord` (`fy_refine::subset::float::RationalF64`), `SvgPoint`, safe constructors, and zero-allocation formatters in `refined`, applied across path generation and SVG rendering boundaries to rule out `NaN`, `±inf`, and `-0.0` at the type level.
- **Compact TOML 1.0 Snapshot Persistence & Atomic Writes**: Added a readable, diff-friendly TOML snapshot format with single-line inline-table series points and `schema_version = 1`; implemented custom serde encoding for `OrgHistory::user_locations` (storing `None` as `""` in TOML while deserializing both JSON `null` and TOML `""`); `HistorySnapshot::load` auto-detects TOML vs. JSON by extension or leading byte, `HistorySnapshot::save` writes atomically via a same-directory temp file + `rename`, and missing `.toml` targets automatically migrate from sibling `.json` snapshots.
- **White-Box Path & Identifier Refinement Predicates**: Added `OrgName`, `PackageName` (supporting unscoped `crates.io`/`PyPI` names and scoped `npm` `@scope/pkg`), `UnscopedPackageName`, and `FilePrefix` (blocking `/`, `\`, `..`, NUL, control characters, and leading `.`), removing unnecessary clones on serde success paths.
- **Configurable Release Date Strategy**: Added `ReleaseDateStrategy` (`--release-date earliest|published`, `release_date` in `fy-starchart.toml`, and `release-date` in `action.yml`), keeping `earliest` as default for backfilled releases while allowing `release-drafter` repos to opt into `published`.
- **Billion (`B`) Formatting Tier & Harmonized Org Map Palettes**: Extended `fmt_num` with the `B` tier and accurate rounding-carry boundaries; primary color overrides now automatically derive harmonious four-tier world heatmap palettes and hotspot accents.

### Fixed

- **Fetching Resilience, Same-Origin Security & Incremental Merge Semantics**:
  - `fetch_stargazers_fallback` returns `Err(Error::Http)` on HTTP `403` (including rate-limit exhaustion) instead of truncating and overwriting snapshots, clamps sample dates to `today`, and ensures `updated_at >= last_date`;
  - `call_github` verifies pagination targets share the same origin (scheme + authority, rejecting userinfo spoofing) as `github_api_base` before sending authenticated tokens;
  - `cli` and `fetch_pypi_downloads` verify both `existing.secondary.kind == SecondaryKind::Pypi` and matching package lists to prevent cross-source baseline contamination, while preserving existing baselines on empty increments;
  - `RepoHistory::merge_with` replaces `SecondaryKind::Custom` series wholesale to preserve non-monotonic curves and edits idempotently, supports clearing custom labels, and replaces package series when the package list changes instead of locking stale high-water marks;
  - `fetch_org_history` verifies existing snapshot org identity, merges `/stargazers` fallback and login collection into a single pass to avoid double rate-limit usage, and preserves existing country distributions when unauthenticated or incomplete;
  - `fetch_star_history_weekly` increments its iteration counter unconditionally to prevent pagination loops; added page caps to `fetch_releases` and `fetch_org_public_repos`; deduplicated normalized equivalent package names across all three registry adapters; fixed `HttpClient::get_raw` backoff to start at `1x` and honor `Retry-After`; updated `parse_next_link` for RFC 8288 unquoted/case-insensitive `rel=next`; preserved leading blank lines in CSV parsing for accurate error line numbers.
- **Axis Ticks, Release Curation, Date Bounds & Offline Geo Dictionary**:
  - `LinearAxis::nice` skips the `2.5` step factor when `mag == 1.0` to prevent small integer tick rounding skew; fixed `fmt_num` carry boundaries (`999.5 -> 1k`, `999_950 -> 1M`);
  - `filter_semver_tags` parses all tags and applies SemVer-stratified selection (keeping latest, earliest, and major/minor tags) before truncating; `select_releases` tracks a monotonic `max_stable` version so LTS backports do not trigger false major-version promotion;
  - `NaiveDate` enforces year bounds `0..=9999` and uses saturating/clamped arithmetic in `from_unix_days`, `add_days`, and `days_since`;
  - Added context-aware disambiguation between US two-letter state codes and colliding ISO2 country codes (fixing `"Chicago, IL"`, `"Denver, CO"`, `"Indianapolis, IN"`, `"Cupertino, CA"`), removed unreachable branches, fixed bare `"no"` matching Norway, and expanded US cities and world-map country coverage (`GL`, `RO`, `HU`, `GR`, `SK`, `HR`, `RS`, `PK`, `SA`, `PE`, etc.).
- **SVG Layout Safety, CLI Fail-Fast & Engineering Workflows**:
  - Normalized sorting and same-day deduplication at `render_repo`, `render_org`, and `aggregate_cumulative_series` entrypoints; `render_repo` truncates ultra-long repository names, deduplicates X-axis labels (switching same-month spans to `MM-DD`) and overlapping same-day ticks, and skips zero-length Bézier segments; `render_org` filters zero-count countries and displays `<1%` for sub-1% non-zero shares; `escape_xml` strips illegal XML 1.0 control characters; SVG `uid` hashes in the target name to prevent multi-chart ID collisions on the same page;
  - CLI `repo` and `org` fail fast before network requests on snapshot identity mismatches, `--packages`, `--custom-file`, and `--file-prefix`; `init` template switched to generic `owner/repo` and `data/history.toml`;
  - `action.yml` switched to cross-platform source hashing with OS/glibc ABI cache isolation and falls back to the current repo/org when a style-only `config` omits `repo`/`org` and `target` is empty; `star-history.yml` checks `git ls-remote` exit codes strictly, passes auth via `http.extraHeader`, and switches to `data/history.toml`; `ci.yml` adds `--no-default-features --features fetch` checks; `release.yml` syncs `--prerelease` when editing existing releases; removed invalid JSON comments from `README.md`.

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
