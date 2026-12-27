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
| **彻底自托管** | 单二进制在 GitHub Actions 中拉取数据、以紧凑 TOML/JSON 原子持久化增量快照至独立分支（如 `star-history`）并输出静态 SVG，零第三方外链与限流裂图风险 |
| **语言生态无关** | 默认单轴展示 GitHub Stars；可选双 Y 轴对接 `crates.io`（支持 Workspace 多包聚合）、`npm`（支持 `@scope/pkg`）、`PyPI` 或任意本地 JSON/CSV 自定义时序 |
| **确定性零重叠排版** | 线性 Nice Numbers 双轴等格对齐、有限双精度 `RationalF64` SVG 坐标守卫、等宽确定性字宽与自绘双段药丸徽章、80+ 版本 SemVer 三级漏斗 + 贪心 NMS 筛选、里程碑四向避让、超长仓库名自动折行与截断 |
| **纯 CSS 动效与多主题多语言** | 零 JS、纯 CSS `@keyframes`（附带 `prefers-reduced-motion` 静态降级）；一次运行批量生成 `en` / `zh-CN` × `dark` / `light` 四份静态文件，配合 `<picture>` 精准适配 GitHub 主题 |
| **组织主页双联看板** | `740 × 320` 双联视图：左区全组织累计 Star 阶梯面积，右区纯离线矢量世界热力图与 Top 国家/地区占比进度条（内置离线中英文国家/城市词典，零外部地理编码 API） |

---

## 安装与集成方式

### 安装 CLI 工具

```bash
cargo install fy-starchart
```

### 作为 Rust 库依赖引入

默认开启 `cli` 与 `fetch` 特性；若仅需纯离线排版与 SVG 渲染引擎（零 `clap`/`ureq`/`rustls` 网络依赖），可关闭默认特性：

```toml
[dependencies]
# 纯离线排版与 SVG 渲染引擎
fy-starchart = { version = "0.3", default-features = false }
```

---

## 快速上手

### 1. 本地离线预览（无需 Token）

```bash
cargo run -- demo --output-dir demo-output
```

将在 `demo-output/` 下一次性生成单仓库单轴、单仓库双轴（80 版本防重叠压测）与组织主页双联看板的 `en`/`zh-CN` × `dark`/`light` 全部 SVG 及示例 TOML 快照。

### 2. 单仓库采集与渲染

```bash
# 仅 GitHub Stars（单轴，默认持久化至紧凑 TOML 快照 data/history.toml）
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --history data/history.toml \
  --output-dir charts

# 开启 crates.io 多包 Workspace 双轴
GITHUB_TOKEN=... fy-starchart repo \
  --repo Fengyang-Conglomerate/fy-refine-code \
  --secondary crates \
  --packages fy-refine,fy-refine-core,fy-refine-macro \
  --history data/history.toml \
  --output-dir charts

# 若仓库仅打了 Git Tag 而未建 GitHub Release，可显式开启 tags 回退模式
GITHUB_TOKEN=... fy-starchart repo \
  --repo <owner>/<repo> \
  --release-source tags \
  --history data/history.toml \
  --output-dir charts

# 若仓库使用 release-drafter 提前创建草稿 Release，可显式按正式发布日定位
GITHUB_TOKEN=... fy-starchart repo \
  --repo <owner>/<repo> \
  --release-date published
```

### 3. 组织主页双联看板

```bash
GITHUB_TOKEN=... fy-starchart org \
  --org Fengyang-Conglomerate \
  --exclude-repos .github \
  --history data/org-history.toml \
  --output-dir charts
```

### 4. 离线重渲染与配置初始化

```bash
fy-starchart init --output fy-starchart.toml
fy-starchart render --input data/history.toml --config fy-starchart.toml
```

### 5. GitHub Actions（Composite Action）自动托管

在仓库新增 `.github/workflows/star-history.yml`，即可每日自动拉取并推送静态 SVG 至独立 `star-history` 分支（Action 内置跨平台源码哈希与 OS/glibc 隔离的二进制缓存，二次运行仅需数秒）：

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

> 也可在仓库提交声明式 `fy-starchart.toml`，在 `with:` 中仅传 `config: fy-starchart.toml`（显式传入的其他输入项将按需覆盖配置文件对应字段；若纯样式配置文件未写 `repo`/`org` 且 `target` 留空，将自动回退当前仓库/组织）；组织主页双联看板仅需将 `mode` 设为 `org` 并传入具备本组织公开信息只读权限的 PAT 即可。

---

## 配置与接口参考

### 1. `fy-starchart.toml` 字段清单

配置生效优先级严格遵循 **`CLI 参数 > fy-starchart.toml > 内置默认值`**（其中 `--animate` 可在命令行反向覆盖配置文件中的 `no_animate = true`）：

| 字段 | 类型 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- |
| `repo` | `string` | — | 单仓库目标标识，须满足严格 `owner/repo` 格式 |
| `org` | `string` | — | 组织看板目标名称（仅允许 `[A-Za-z0-9_-]`，首尾不为 `-`） |
| `exclude_repos` | `string[]` | `[]` | 组织模式下排除的仓库名（支持仓库名或 `owner/repo`，忽略大小写） |
| `history` | `path` | `data/history.toml` / `data/org-history.toml` | 增量历史快照路径（支持 `.toml` 与 `.json`） |
| `output_dir` | `path` | `charts` | SVG 输出目录 |
| `file_prefix` | `string` | `star-chart` / `org-overview` | 输出文件名前缀（禁止 `/`、`\`、`..`、NUL 与前导 `.`），生成 `<prefix>.<lang>.<theme>.svg` |
| `themes` | `string[]` | `["dark", "light"]` | 输出主题列表，可选 `dark` / `light` |
| `langs` | `string[]` | `["en", "zh-CN"]` | 输出语言列表，可选 `en` / `zh-CN`（别名 `zh`） |
| `header_style` | `string` | `"badges"` | 顶栏风格：`badges`（原生双段药丸徽章）或 `legend`（极简线条图例） |
| `no_animate` | `bool` | `false` | 设为 `true` 时不注入 `<style>` 动效，输出纯静态终态 SVG |
| `max_release_tags` | `usize` | `6` | 顶栏最多展示的精选 Release 标签数，设为 `0` 可隐藏顶栏标签药丸 |
| `release_source` | `string` | `"releases"` | 版本来源：`releases`（正式 GitHub Releases）或 `tags`（SemVer Git Tags） |
| `release_date` | `string` | `"earliest"` | 正式 Release 日期策略：`earliest`（取 `published_at` 与 `created_at` 较早值，兼容补建历史 Release）或 `published`（优先 `published_at`，适配 `release-drafter`） |
| `user_agent` | `string` | 内置版本标识 | 自定义 HTTP `User-Agent`（请求 `crates.io` 建议附带联系方式） |
| `secondary.kind` | `string` | `"none"` | 第二轴来源：`none` / `crates` / `npm` / `pypi` / `custom` |
| `secondary.packages` | `string[]` | `[]` | `crates`、`npm`（支持 `@scope/pkg`）、`pypi` 的包名列表（自动规范化去重与多包聚合） |
| `secondary.custom_file` | `path` | — | `secondary.kind = "custom"` 时的本地 JSON/CSV 路径 |
| `secondary.label_en` / `label_zh` | `string` | 按包源自动生成 | 可选第二轴自定义英文 / 中文徽章标签 |
| `colors.dark_primary` / `light_primary` | `#RGB` / `#RRGGBB` | 琥珀金 | 可选深/浅色模式主色覆写（经 `fy-refine` 静态色值校验，并自动派生协调的组织地图热力阶梯） |
| `colors.dark_secondary` / `light_secondary` | `#RGB` / `#RRGGBB` | 森林绿 | 可选深/浅色模式辅色覆写 |

### 2. Composite Action 输入参数

所有留空的可选参数均自动回退至 `fy-starchart.toml` 或 CLI 默认值：

| 输入名 | 默认值 | 说明 |
| :--- | :--- | :--- |
| `mode` | `repo` | 运行模式，严格校验仅允许 `repo` 或 `org` |
| `target` | 自动推断 | 目标 `owner/repo` 或组织名；留空且配置文件未指定 `repo`/`org` 时回退当前仓库/组织 |
| `config` | `""` | 可选 `fy-starchart.toml` 路径 |
| `secondary` / `packages` / `custom-file` | `""` | 第二轴类型、逗号分隔包名或自定义时序文件路径 |
| `secondary-label-en` / `secondary-label-zh` | `""` | 第二轴自定义英/中文标签 |
| `exclude-repos` | `""` | 组织模式下逗号分隔的排除仓库列表 |
| `langs` / `themes` / `header-style` | `""` | 语言、主题与顶栏样式覆写 |
| `no-animate` | `""` | `true` 禁用动效，`false` 显式开启动效 |
| `max-release-tags` / `release-source` / `release-date` | `""` | 顶栏 Release 数量上限（允许 `0`）、版本来源（`releases` / `tags`）与日期策略（`earliest` / `published`） |
| `dark-primary` / `light-primary` / `dark-secondary` / `light-secondary` | `""` | 品牌主/辅色覆写（`#RGB` 或 `#RRGGBB`） |
| `output-dir` / `history-path` / `file-prefix` | `""` | 输出目录、增量快照路径与 SVG 文件名前缀 |
| `token` | `github.token` | GitHub API Token（组织地理统计建议传入组织只读 PAT） |
| `user-agent` / `rust-toolchain` | `""` / `stable` | 自定义 HTTP `User-Agent` 与编译用 Rust 工具链 |

### 3. 自定义第二轴数据格式（`--secondary custom`）

本地自定义时序文件自动识别 UTF-8 BOM、JSON 与 CSV 三种写法；每次运行直接以本地文件作为完整权威源，完整保留非单调指标曲线与数值订正：

- **写法 A：JSON 裸数组**

```json
[
  { "date": "2026-01-01", "value": 120 },
  { "date": "2026-02-01", "value": 480 }
]
```

- **写法 B：JSON 对象包装**

```json
{
  "points": [
    { "date": "2026-01-01", "value": 120 },
    { "date": "2026-02-01", "value": 480 }
  ]
}
```

- **写法 C：CSV（支持 `#` 注释行、空行与可选 `date,value` 表头）**

```csv
# 每日活跃指标
date,value
2026-01-01,120
2026-02-01,480
```

### 4. 增量快照格式（`history.toml` / `org-history.toml` 与 `.json` 兼容）

- 默认持久化为紧凑、逐行 `git diff` 友好的标准 TOML 1.0 格式（顶层标量 `schema`、`schema_version = 1`、`repo`/`org`、`updated_at` 置顶，时序数组以单行内联表写出，`user_locations` 空值编码为 `""`），并采用同目录临时文件 + `rename` 原子写盘；
- `HistorySnapshot::load` 与 `fy-starchart render --input` 自动识别 `.toml` 与 `.json`（未知扩展名按首字符 `{` 自动探测），显式指定 `--history *.json` 时继续 100% 读写 JSON；
- 当目标 `.toml` 尚不存在而同目录存在同名遗留 `.json` 快照时，自动读取该 `.json` 作为基线完成无损迁移并落盘 `.toml`。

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
