# fy-starchart

English | [简体中文](https://github.com/Fengyang-Conglomerate/fy-starchart-code/blob/main/README.zh-CN.md)

[![Crates.io](https://img.shields.io/crates/v/fy-starchart.svg)](https://crates.io/crates/fy-starchart)
[![docs.rs](https://img.shields.io/docsrs/fy-starchart)](https://docs.rs/fy-starchart)
[![Downloads](https://img.shields.io/crates/d/fy-starchart.svg)](https://crates.io/crates/fy-starchart)
[![CI](https://github.com/Fengyang-Conglomerate/fy-starchart-code/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Fengyang-Conglomerate/fy-starchart-code/actions/workflows/ci.yml)
[![Coverage](https://codecov.io/gh/Fengyang-Conglomerate/fy-starchart-code/graph/badge.svg)](https://codecov.io/gh/Fengyang-Conglomerate/fy-starchart-code)
[![MSRV](https://img.shields.io/badge/MSRV-1.88%2B%20(Edition%202024)-orange?logo=rust)](https://blog.rust-lang.org/)
[![Mode](https://img.shields.io/badge/mode-CLI%20%26%20GitHub%20Action-blueviolet)](#quick-start)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![GitHub Stars](https://img.shields.io/github/stars/Fengyang-Conglomerate/fy-starchart-code?style=flat&logo=github)](https://github.com/Fengyang-Conglomerate/fy-starchart-code)

**100% self-hosted GitHub repository and organization star-history SVG chart generator with zero external web service dependencies (Rust CLI + Composite Action).**

---

## Key Features

| Capability | Description |
| :--- | :--- |
| **Fully Self-Hosted** | A single binary fetches data inside GitHub Actions, atomically persists incremental compact TOML/JSON snapshots to a dedicated branch (e.g., `star-history`), and outputs static SVGs with zero third-party links or rate-limit broken images |
| **Ecosystem-Agnostic** | Displays single-axis GitHub Stars by default; optional dual Y-axis integrates `crates.io` (including multi-crate workspace aggregation), `npm` (including `@scope/pkg`), `PyPI`, or any local JSON/CSV custom time series |
| **Deterministic Overlap-Free Layout** | Linear Nice Numbers grid-aligned dual axes, finite `f64` `RationalF64` SVG coordinate guards, deterministic monospace text metrics with native two-tone pill badges, three-tier SemVer funnel + greedy NMS curation for 80+ releases, four-way milestone collision avoidance, and automatic wrapping/truncation for ultra-long repository names |
| **Pure-CSS Animation & Multi-Theme / Multilingual Output** | Zero JS, pure CSS `@keyframes` (with `prefers-reduced-motion` static fallback); batch-generates `en` / `zh-CN` × `dark` / `light` SVGs in one run for seamless GitHub `<picture>` theme adaptation |
| **Organization Dual-Panel Board** | `740 × 320` dual board: cumulative organization star step-area chart on the left, and a fully offline vector world heatmap with top country/region share bars on the right (built-in offline multilingual country/city dictionary, zero external geocoding APIs) |

---

## Installation

### Install the CLI

```bash
cargo install fy-starchart
```

### Use as a Rust Library

The `cli` and `fetch` features are enabled by default. To use only the pure offline layout and SVG rendering engine (with zero `clap`/`ureq`/`rustls` network dependencies), disable default features:

```toml
[dependencies]
# Pure offline layout and SVG rendering engine
fy-starchart = { version = "0.3", default-features = false }
```

---

## Quick Start

### 1. Offline Local Preview (No Token Required)

```bash
cargo run -- demo --output-dir demo-output
```

Generates single-axis repo charts, dual-axis repo charts (with an 80-release overlap stress test), and organization dual-panel boards across all `en` / `zh-CN` × `dark` / `light` variants plus sample TOML snapshots under `demo-output/`.

### 2. Single-Repository Fetch & Render

```bash
# GitHub Stars only (single axis, persisted by default to compact TOML at data/history.toml)
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --history data/history.toml \
  --output-dir charts

# Enable crates.io multi-crate workspace secondary axis
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --secondary crates \
  --packages fy-refine,fy-refine-core,fy-refine-macro \
  --history data/history.toml \
  --output-dir charts

# Opt-in Git Tags fallback for repositories without GitHub Releases
GITHUB_TOKEN=... fy-starchart repo \
  --repo <owner>/<repo> \
  --release-source tags \
  --history data/history.toml \
  --output-dir charts

# Use publication date for repositories managed with release-drafter
GITHUB_TOKEN=... fy-starchart repo \
  --repo <owner>/<repo> \
  --release-date published
```

### 3. Organization Dual-Panel Board

```bash
GITHUB_TOKEN=... fy-starchart org \
  --org Fengyang-Conglomerate \
  --exclude-repos .github \
  --history data/org-history.toml \
  --output-dir charts
```

### 4. Offline Re-Render & Config Initialization

```bash
fy-starchart init --output fy-starchart.toml
fy-starchart render --input data/history.toml --config fy-starchart.toml
```

### 5. Automated Hosting via GitHub Actions (Composite Action)

Add `.github/workflows/star-history.yml` to refresh and commit static SVGs to a dedicated `star-history` branch automatically (the composite action caches the compiled release binary using cross-platform source hashing and OS/glibc ABI isolation via `actions/cache@v6`, reducing repeat runs to a few seconds):

```yaml
name: Star History

on:
  schedule:
    - cron: "15 2 * * *"
  release:
    types: [published]
  workflow_dispatch:

concurrency:
  group: star-history
  cancel-in-progress: false

permissions:
  contents: write

jobs:
  update:
    runs-on: ubuntu-latest
    steps:
      - name: Checkout or initialize star-history branch
        shell: bash
        env:
          GH_TOKEN: ${{ github.token }}
          REPO_URL: https://github.com/${{ github.repository }}.git
        run: |
          git config --global user.name "github-actions[bot]"
          git config --global user.email "41898282+github-actions[bot]@users.noreply.github.com"
          AUTH_B64=$(printf 'x-access-token:%s' "$GH_TOKEN" | base64 | tr -d '\n')
          set +e
          git -c "http.extraHeader=AUTHORIZATION: basic ${AUTH_B64}" ls-remote --exit-code --heads "$REPO_URL" star-history >/dev/null 2>&1
          LS_RC=$?
          set -e
          if [[ "$LS_RC" -eq 0 ]]; then
            git -c "http.extraHeader=AUTHORIZATION: basic ${AUTH_B64}" clone --depth 1 --branch star-history "$REPO_URL" star-history-work
          elif [[ "$LS_RC" -eq 2 ]]; then
            mkdir -p star-history-work
            git -C star-history-work init -b star-history
            git -C star-history-work remote add origin "$REPO_URL"
          else
            exit "$LS_RC"
          fi

      - name: Generate star history charts
        uses: Fengyang-Conglomerate/fy-starchart-code@v0.3.0
        with:
          mode: repo
          secondary: crates
          packages: my-crate
          history-path: star-history-work/data/history.toml
          output-dir: star-history-work/charts
          token: ${{ github.token }}

      - name: Commit and push to star-history branch
        shell: bash
        env:
          GH_TOKEN: ${{ github.token }}
        run: |
          cd star-history-work
          git add data/history.toml charts/
          git diff --cached --quiet && exit 0
          git commit -m "chore(star-history): update charts"
          AUTH_B64=$(printf 'x-access-token:%s' "$GH_TOKEN" | base64 | tr -d '\n')
          git -c "http.extraHeader=AUTHORIZATION: basic ${AUTH_B64}" push origin HEAD:star-history
```

> You may also commit a declarative `fy-starchart.toml` and pass only `config: fy-starchart.toml` in `with:` (explicit inputs override individual config fields; if a style-only config omits `repo`/`org` and `target` is empty, it falls back to the current repository/organization). For organization dual-panel boards, set `mode: org` and supply a read-only PAT for public organization metadata.

---

## Configuration & Interface Reference

### 1. `fy-starchart.toml` Field Reference

Configuration precedence strictly follows **`CLI flags > fy-starchart.toml > built-in defaults`** (use `--animate` on the CLI to override `no_animate = true` in a config file):

| Field | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `repo` | `string` | — | Target repository identifier in strict `owner/repo` format |
| `org` | `string` | — | Target GitHub organization name (`[A-Za-z0-9_-]`, no leading/trailing `-`) |
| `exclude_repos` | `string[]` | `[]` | Repositories to exclude in organization mode (matches repo name or `owner/repo`, case-insensitive) |
| `history` | `path` | `data/history.toml` / `data/org-history.toml` | Path to the incremental history snapshot file (supports `.toml` and `.json`) |
| `output_dir` | `path` | `charts` | Output directory for generated SVGs |
| `file_prefix` | `string` | `star-chart` / `org-overview` | Output filename prefix (disallows `/`, `\`, `..`, NUL, and leading `.`); generates `<prefix>.<lang>.<theme>.svg` |
| `themes` | `string[]` | `["dark", "light"]` | Theme variants to generate (`dark` / `light`) |
| `langs` | `string[]` | `["en", "zh-CN"]` | Language variants to generate (`en` / `zh-CN`, alias `zh`) |
| `header_style` | `string` | `"badges"` | Header style: `badges` (native two-tone pill badges) or `legend` (minimalist line legend) |
| `no_animate` | `bool` | `false` | When `true`, omits `<style>` animations and renders pure static final-frame SVGs |
| `max_release_tags` | `usize` | `6` | Maximum curated release pills shown in the top track; set to `0` to hide top-track pills |
| `release_source` | `string` | `"releases"` | Version source: `releases` (published GitHub Releases) or `tags` (SemVer Git Tags) |
| `release_date` | `string` | `"earliest"` | Release date strategy: `earliest` (earlier of `published_at` and `created_at`, compatible with backfilled releases) or `published` (prefer `published_at`, suited for `release-drafter`) |
| `user_agent` | `string` | Built-in version identifier | Custom HTTP `User-Agent` (recommended to include contact info when querying `crates.io`) |
| `secondary.kind` | `string` | `"none"` | Secondary-axis source: `none` / `crates` / `npm` / `pypi` / `custom` |
| `secondary.packages` | `string[]` | `[]` | Package names for `crates`, `npm` (supports `@scope/pkg`), or `pypi` (auto-deduplicated with multi-package aggregation) |
| `secondary.custom_file` | `path` | — | Local JSON/CSV file path when `secondary.kind = "custom"` |
| `secondary.label_en` / `label_zh` | `string` | Derived from source | Optional custom English / Chinese badge labels for the secondary axis |
| `colors.dark_primary` / `light_primary` | `#RGB` / `#RRGGBB` | Amber Gold | Optional dark/light primary brand color overrides (validated via `fy-refine`, automatically deriving harmonized org world-map heat tiers) |
| `colors.dark_secondary` / `light_secondary` | `#RGB` / `#RRGGBB` | Forest Green | Optional dark/light secondary brand color overrides |

### 2. Composite Action Inputs

All optional inputs left blank automatically fall back to `fy-starchart.toml` or CLI defaults:

| Input | Default | Description |
| :--- | :--- | :--- |
| `mode` | `repo` | Execution mode; strictly validated to be `repo` or `org` |
| `target` | Auto-inferred | Target `owner/repo` or organization name; defaults to the current repository/org when omitted and `repo`/`org` is unset in `config` |
| `config` | `""` | Optional path to `fy-starchart.toml` |
| `secondary` / `packages` / `custom-file` | `""` | Secondary-axis kind, comma-separated package names, or custom time-series file path |
| `secondary-label-en` / `secondary-label-zh` | `""` | Custom English / Chinese labels for the secondary axis |
| `exclude-repos` | `""` | Comma-separated repositories to exclude in organization mode |
| `langs` / `themes` / `header-style` | `""` | Language, theme, and header style overrides |
| `no-animate` | `""` | `true` disables animations; `false` explicitly enables animations |
| `max-release-tags` / `release-source` / `release-date` | `""` | Top-track release pill cap (`0` allowed), release source (`releases` / `tags`), and date strategy (`earliest` / `published`) |
| `dark-primary` / `light-primary` / `dark-secondary` / `light-secondary` | `""` | Brand primary/secondary color overrides (`#RGB` or `#RRGGBB`) |
| `output-dir` / `history-path` / `file-prefix` | `""` | Output directory, incremental snapshot path, and SVG filename prefix |
| `token` | `github.token` | GitHub API token (a read-only org PAT is recommended for organization geographic statistics) |
| `user-agent` / `rust-toolchain` | `""` / `stable` | Custom HTTP `User-Agent` and Rust toolchain used for compilation |

### 3. Custom Secondary Series Formats (`--secondary custom`)

Local custom time-series files automatically support UTF-8 BOMs and three JSON/CSV layouts; each run uses the local file directly as the authoritative source, preserving non-monotonic curves and data corrections:

- **Format A: Bare JSON array**

```json
[
  { "date": "2026-01-01", "value": 120 },
  { "date": "2026-02-01", "value": 480 }
]
```

- **Format B: JSON object wrapper**

```json
{
  "points": [
    { "date": "2026-01-01", "value": 120 },
    { "date": "2026-02-01", "value": 480 }
  ]
}
```

- **Format C: CSV (supports `#` comment lines, blank lines, and optional `date,value` header)**

```csv
# Daily active metric
date,value
2026-01-01,120
2026-02-01,480
```

### 4. Incremental Snapshot Format (`history.toml` / `org-history.toml` & `.json` Compatibility)

- Persisted by default as compact, line-by-line `git diff`-friendly TOML 1.0 (top-level `schema`, `schema_version = 1`, `repo`/`org`, and `updated_at` followed by single-line inline-table series arrays, with empty `user_locations` encoded as `""`), written atomically via a same-directory temporary file + `rename`;
- `HistorySnapshot::load` and `fy-starchart render --input` automatically detect `.toml` and `.json` (probing unknown extensions by leading `{`), and explicit `--history *.json` paths remain 100% supported;
- When a target `.toml` path does not yet exist but a sibling legacy `.json` snapshot is present in the same directory, it is loaded automatically for lossless migration into `.toml`.

---

## Embedding in GitHub README

Use GitHub's native `<picture>` element in `README.md` (English) or `README.zh-CN.md` (Chinese) to automatically match the viewer's dark or light theme, centered and responsive to the full container width:

```html
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/<owner>/<repo>/star-history/charts/star-chart.en.dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/<owner>/<repo>/star-history/charts/star-chart.en.light.svg" />
    <img alt="Star History" width="100%" src="https://raw.githubusercontent.com/<owner>/<repo>/star-history/charts/star-chart.en.light.svg" />
  </picture>
</p>
```

---

## Star History & Download Trends

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Fengyang-Conglomerate/fy-starchart-code/star-history/charts/star-chart.en.dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/Fengyang-Conglomerate/fy-starchart-code/star-history/charts/star-chart.en.light.svg" />
    <img alt="fy-starchart Star History & crates.io Downloads" width="100%" src="https://raw.githubusercontent.com/Fengyang-Conglomerate/fy-starchart-code/star-history/charts/star-chart.en.light.svg" />
  </picture>
</p>

---

## License

Dual-licensed under either of [Apache-2.0](https://github.com/Fengyang-Conglomerate/fy-starchart-code/blob/main/LICENSE-APACHE) or [MIT](https://github.com/Fengyang-Conglomerate/fy-starchart-code/blob/main/LICENSE-MIT) at your option.
