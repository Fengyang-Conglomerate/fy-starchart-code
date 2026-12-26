# fy-starchart

[English](README.md) | 简体中文

[![Crates.io](https://img.shields.io/crates/v/fy-starchart.svg)](https://crates.io/crates/fy-starchart)
[![docs.rs](https://img.shields.io/docsrs/fy-starchart)](https://docs.rs/fy-starchart)
[![Downloads](https://img.shields.io/crates/d/fy-starchart.svg)](https://crates.io/crates/fy-starchart)
[![CI](https://github.com/Fengyang-Conglomerate/fy-starchart-code/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Fengyang-Conglomerate/fy-starchart-code/actions/workflows/ci.yml)
[![Coverage](https://codecov.io/gh/Fengyang-Conglomerate/fy-starchart-code/graph/badge.svg)](https://codecov.io/gh/Fengyang-Conglomerate/fy-starchart-code)
[![MSRV](https://img.shields.io/badge/MSRV-1.88%2B%20(Edition%202024)-orange?logo=rust)](https://blog.rust-lang.org/)
[![Mode](https://img.shields.io/badge/mode-CLI%20%26%20GitHub%20Action-blueviolet)](#快速上手)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#许可证)
[![GitHub Stars](https://img.shields.io/github/stars/Fengyang-Conglomerate/fy-starchart-code?style=flat&logo=github)](https://github.com/Fengyang-Conglomerate/fy-starchart-code)

**100% 自托管、零外部在线服务依赖的 GitHub 仓库与组织星标历史 SVG 图表生成器（Rust CLI + Composite Action）。**

---

## 核心特性

| 能力 | 说明 |
| :--- | :--- |
| **彻底自托管** | 单二进制在 GitHub Actions 中拉取数据、持久化增量快照至独立分支（如 `star-history`）并输出静态 SVG，零第三方外链与限流裂图风险 |
| **语言生态无关** | 默认单轴展示 GitHub Stars；可选双 Y 轴对接 `crates.io`（支持 Workspace 多包聚合）、`npm`、`PyPI` 或任意本地 JSON/CSV 自定义时序 |
| **确定性零重叠排版** | 线性 Nice Numbers 双轴等格对齐、等宽确定性字宽与自绘双段药丸徽章、80+ 版本 SemVer 三级漏斗 + 贪心 NMS 筛选、里程碑四向避让、超长仓库名自动折行 |
| **纯 CSS 动效与多主题多语言** | 零 JS、纯 CSS `@keyframes`（附带 `prefers-reduced-motion` 静态降级）；一次运行批量生成 `en` / `zh-CN` × `dark` / `light` 四份静态文件，配合 `<picture>` 精准适配 GitHub 主题 |
| **组织主页双联看板** | `740 × 320` 双联视图：左区全组织累计 Star 阶梯面积，右区纯离线矢量世界热力图与 Top 国家/地区占比进度条（内置离线中英文国家/城市词典，零外部地理编码 API） |

---

## 快速上手

### 1. 本地离线预览（无需 Token）

```bash
cargo run -- demo --output-dir demo-output
```

将在 `demo-output/` 下一次性生成单仓库单轴、单仓库双轴（80 版本防重叠压测）与组织主页双联看板的 `en`/`zh-CN` × `dark`/`light` 全部 SVG 及示例 JSON 快照。

### 2. 单仓库采集与渲染

```bash
# 仅 GitHub Stars（单轴，默认零外部包源依赖）
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --history data/history.json \
  --output-dir charts

# 开启 crates.io 多包 Workspace 双轴
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --secondary crates \
  --packages fy-refine,fy-refine-core,fy-refine-macro \
  --history data/history.json \
  --output-dir charts

# 若仓库仅打了 Git Tag 而未建 GitHub Release，可显式开启 tags 回退模式
GITHUB_TOKEN=... fy-starchart repo \
  --repo <owner>/<repo> \
  --release-source tags \
  --history data/history.json \
  --output-dir charts
```

### 3. 组织主页双联看板

```bash
GITHUB_TOKEN=... fy-starchart org \
  --org Fengyang-Conglomerate \
  --exclude-repos .github \
  --history data/org-history.json \
  --output-dir charts
```

### 4. 离线重渲染与配置初始化

```bash
fy-starchart init --output fy-starchart.toml
fy-starchart render --input data/history.json --config fy-starchart.toml
```

---

## GitHub README 挂载方式

在 `README.md`（英文）或 `README.zh-CN.md`（中文）中使用 GitHub 原生 `<picture>` 标签自动匹配用户手动选择的明暗主题，并居中铺满容器宽度：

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

## Star 与下载趋势

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Fengyang-Conglomerate/fy-starchart-code/star-history/charts/star-chart.zh-CN.dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/Fengyang-Conglomerate/fy-starchart-code/star-history/charts/star-chart.zh-CN.light.svg" />
    <img alt="fy-starchart Star 与 crates.io 下载趋势" width="100%" src="https://raw.githubusercontent.com/Fengyang-Conglomerate/fy-starchart-code/star-history/charts/star-chart.zh-CN.light.svg" />
  </picture>
</p>

---

## 许可证

双许可协议，任选其一：[Apache-2.0](LICENSE-APACHE) 或 [MIT](LICENSE-MIT)。
