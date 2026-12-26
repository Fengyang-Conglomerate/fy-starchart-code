# fy-starchart

English | [简体中文](README.zh-CN.md)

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
| **Fully Self-Hosted** | A single binary fetches data inside GitHub Actions, persists incremental snapshots to a dedicated branch (e.g., `star-history`), and outputs static SVGs with zero third-party links or rate-limit broken images |
| **Ecosystem-Agnostic** | Displays single-axis GitHub Stars by default; optional dual Y-axis integrates `crates.io` (including multi-crate workspace aggregation), `npm`, `PyPI`, or any local JSON/CSV custom time series |
| **Deterministic Overlap-Free Layout** | Linear Nice Numbers grid-aligned dual axes, deterministic monospace text metrics with native two-tone pill badges, three-tier SemVer funnel + greedy NMS curation for 80+ releases, four-way milestone collision avoidance, and automatic wrapping for ultra-long repository names |
| **Pure-CSS Animation & Multi-Theme / Multilingual Output** | Zero JS, pure CSS `@keyframes` (with `prefers-reduced-motion` static fallback); batch-generates `en` / `zh-CN` × `dark` / `light` SVGs in one run for seamless GitHub `<picture>` theme adaptation |
| **Organization Dual-Panel Board** | `740 × 320` dual board: cumulative organization star step-area chart on the left, and a fully offline vector world heatmap with top country/region share bars on the right (built-in offline multilingual country/city dictionary, zero external geocoding APIs) |

---

## Quick Start

### 1. Offline Local Preview (No Token Required)

```bash
cargo run -- demo --output-dir demo-output
```

Generates single-axis repo charts, dual-axis repo charts (with an 80-release overlap stress test), and organization dual-panel boards across all `en` / `zh-CN` × `dark` / `light` variants plus sample JSON snapshots under `demo-output/`.

### 2. Single-Repository Fetch & Render

```bash
# GitHub Stars only (single axis, zero external registry dependencies)
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --history data/history.json \
  --output-dir charts

# Enable crates.io multi-crate workspace secondary axis
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --secondary crates \
  --packages fy-refine,fy-refine-core,fy-refine-macro \
  --history data/history.json \
  --output-dir charts

# Opt-in Git Tags fallback for repositories without GitHub Releases
GITHUB_TOKEN=... fy-starchart repo \
  --repo <owner>/<repo> \
  --release-source tags \
  --history data/history.json \
  --output-dir charts
```

### 3. Organization Dual-Panel Board

```bash
GITHUB_TOKEN=... fy-starchart org \
  --org Fengyang-Conglomerate \
  --exclude-repos .github \
  --history data/org-history.json \
  --output-dir charts
```

### 4. Offline Re-Render & Config Initialization

```bash
fy-starchart init --output fy-starchart.toml
fy-starchart render --input data/history.json --config fy-starchart.toml
```

### 5. Automated Hosting via GitHub Actions (Composite Action)

Add `.github/workflows/star-history.yml` to refresh and commit static SVGs to a dedicated `star-history` branch automatically (the composite action caches the compiled release binary by source hash via `actions/cache@v6`, reducing repeat runs to a few seconds):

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
        run: |
          git config --global user.name "github-actions[bot]"
          git config --global user.email "41898282+github-actions[bot]@users.noreply.github.com"
          if git ls-remote --exit-code --heads "https://x-access-token:${{ github.token }}@github.com/${{ github.repository }}.git" star-history >/dev/null 2>&1; then
            git clone --depth 1 --branch star-history "https://x-access-token:${{ github.token }}@github.com/${{ github.repository }}.git" star-history-work
          else
            mkdir -p star-history-work
            git -C star-history-work init -b star-history
            git -C star-history-work remote add origin "https://x-access-token:${{ github.token }}@github.com/${{ github.repository }}.git"
          fi

      - name: Generate star history charts
        uses: Fengyang-Conglomerate/fy-starchart-code@v0.1.2
        with:
          mode: repo
          secondary: crates
          packages: my-crate
          history-path: star-history-work/data/history.json
          output-dir: star-history-work/charts
          token: ${{ github.token }}

      - name: Commit and push to star-history branch
        shell: bash
        run: |
          cd star-history-work
          git add data/history.json charts/
          git diff --cached --quiet || (git commit -m "chore(star-history): update charts" && git push origin HEAD:star-history)
```

> You may also commit a declarative `fy-starchart.toml` and pass only `config: fy-starchart.toml` in `with:` (explicit inputs override individual config fields). For organization dual-panel boards, set `mode: org` and supply a read-only PAT for public organization metadata.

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

Dual-licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at your option.
