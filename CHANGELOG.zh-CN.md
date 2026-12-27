# 更新日志

[English](CHANGELOG.md) | 简体中文

本文件记录 `fy-starchart` 各版本的重要变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/)。

## [0.2.0] - 2026-12-27

### 破坏性变更

- **领域精化类型边界**：`ColorOverrides` 的四个颜色字段改为 `Option<HexColor>`，`CountryStat::code` 改为经 `fy-refine` 静态证明的 `CountryCode`；新增 `refined` 模块公开 `HexColor` / `CountryCode` / `RepoId` / `TrimmedName` / `NonEmptyPoints` 及其规则与解析入口。
- **离线地理区域返回精度提升**：`geo::world_map::country_to_region` 返回值由 `MapRegion` 改为 `Option<MapRegion>`，未知国家码不再被静默归入亚洲。

### 新增

- **基于 `fy-refine 0.3` 的白盒零 `unsafe` 精化边界**：采用 `EqByte` / `NeByte`、`SplitOnceByte`、`IsTrimmed`（`O(1)` 首尾空白检查）、`Subset::{first_inner, last_inner}`（零越界非空切片访问）与 DST 零重检 `ToOwned` 实现 `HexColor`（`#RGB`/`#RRGGBB`，根除库 API 级 SVG 属性注入）、`CountryCode`（ISO 3166-1 alpha-2）、`RepoId`（`owner/repo` 单遍切分防路径穿越）、`TrimmedName` 与 `NonEmptyPoints`，并附带面向终端用户的自然英文错误映射。
- **特性门控解耦**：新增 `cli` 与 `fetch` 可选 Cargo 特性（默认全开）；下游库可通过 `default-features = false` 获得纯离线排版与 SVG 渲染引擎，零 `clap`/`ureq`/`rustls` 依赖。
- **HTTP 客户端可注入端点与退避策略**：为 `HttpClient` 新增 API 根地址与退避时长配置方法及 `cli::run_with_client`，支持 GitHub Enterprise Server / 镜像源及纯本地标准库 HTTP/1.1 端到端测试。
- **CLI 与 Action 完善**：新增 `--animate` 覆写开关（可反向覆盖配置文件 `no_animate = true`）、`action.yml` 补全全部常用渲染/颜色/组织排除参数并严格校验 `mode`；`release.yml` 复用 `star-history.yml`（`workflow_call`）消除工作流脚本重复。

### 修复

- **组织采集与缓存健壮性**：修复空白 `GITHUB_TOKEN` 被误判为已认证触发限流、缺失周统计的仓库未回退 `/stargazers` 分页、`existing.stars` 历史未保留以及限流/瞬态故障永久污染 `user_locations` 缓存的问题，并增设单次新增用户资料查询上限。
- **单仓采集与合并语义**：修复 `/stargazers/history` 202 耗尽未触发 `/stargazers` 回退、npm 早年分段 404 提前中断丢弃后续年份下载量、纯空白包名列表静默返回 0、CSV 前置注释导致表头跳过失效及未剥离 UTF-8 BOM 的问题；`RepoHistory::try_merge_with` 校验仓库身份一致、支持 `--secondary none` 显式关闭第二轴并清理已删除的 Release。
- **排版、渲染、日期与地理准确性**：坐标轴与里程碑改取全序列真实峰值（避免非单调回落或自定义曲线削顶）；同日 Release 按 `SemVer` 数值排序并纳入时间域边界、支持 `--max-release-tags 0`；日期解析严格校验 ASCII 数字与 ISO 分隔符；离线地理词典对英文子串强制词边界（消除 `"Indiana"` 误判印度等假阳性）且 `country_to_region` 返回 `Option<MapRegion>` 不再将未知代码误归亚洲；组织看板支持超长名称截断、未排序国家防御与按真实占比绘制 Top 2 进度条。

### 文档与测试

- 为库公开入口补充可运行 Rustdoc 示例（Doc-tests），完善 `README.md` 安装方式、`fy-starchart.toml` 字段清单、Action 输入表与自定义 CSV/JSON 格式参考。
- 补齐采集层、CLI 端到端、二进制入口、精化类型与边界回归测试，行覆盖率提升至 95%+。

## [0.1.2] - 2026-12-26

### 修复

- **静态 SVG 渲染器终态完整可见**：移除 `src/render/css.rs` 基础类上的静态 `opacity:0`、`transform:scaleX(0)` 与静态 `stroke-dashoffset`，改为在 `@keyframes` 与 `animation: ... both` 内控制起止状态；浏览器保持原有流畅入场动效，ImageMagick / librsvg / PDF 导出与非动效客户端天然呈现 100% 完整终态图层。
- **修复 `action.yml` 默认值覆盖 `fy-starchart.toml`**：将 `action.yml` 中可由配置文件提供的输入默认值改为空串，仅在显式传入时追加 CLI 参数，恢复 `CLI > fy-starchart.toml > 默认值` 的配置优先级，并修复 `org` 模式快照默认路径被覆盖的问题。
- **修复补建历史 GitHub Release 的时间错位**：`fetch_releases` 同时解析 `published_at` 与 `created_at` 并取较早日期，正常即时发版保持当日不变，补建历史 Release 自动还原原始标签/提交日期，消除历史版本堆叠挤压。
- **首日单日图 Release 药丸右对齐**：当 `min_date == max_date`（仓库创建首日）时将 Release 对齐至右端数据点同侧，避免孤悬左端。

### 改进

- **Composite Action 二进制缓存与并发保护**：`action.yml` 修正描述文案并基于 `Cargo.toml`/`Cargo.lock`/`src/` 哈希经 `actions/cache@v6` 缓存编译后的单二进制，命中时跳过工具链安装与编译；`release.yml` 与 `star-history.yml` 统一共用 `star-history` 并发组（`cancel-in-progress: false`）防止推送竞争。
- **文档与打包元数据完善**：README 补充开箱即用的 GitHub Actions 接入模板；`Cargo.toml` 补充 `documentation` 与 `exclude`，精简 `.crate` 归档体积；扩展配置优先级、日期解析、静态 CSS 与 CLI 端到端测试。

## [0.1.1] - 2026-12-26

### 修复

- **双轴曲线左右端点严格对齐与单调平滑防回折**：统一将主轴 Star 与可选第二轴累计序列对齐至全图统一日历区间 `[min_date, max_date]`——主轴首点晚于 `min_date` 时自动在左端回补 `(min_date, 0)`，双轴末点早于 `max_date` 时自动水平延续至 `max_date`；同时将第二轴平滑曲线升级为非均匀时间轴 Fritsch-Carlson `monotoneX` 单调三次插值，杜绝非均匀采样间隔下的 X 轴回折打结与水平尾部过冲。
- **边界 Release 标签不丢弃**：修复发布日期恰好落在 X 轴起点或终点时，顶栏 Release 药丸因中心越出边界检查而被静默过滤的问题；药丸框现自动贴边钳制于绘图区内，并保留精确日历定位虚线（`anchor_x`）；同时对非零修订号版本统一展示完整 `vX.Y.Z` 标签避免重名。

### 新增

- **显式 `--release-source` 选项（`releases` / `tags`）**：默认严格读取正式 GitHub Releases（`releases`），新增显式回退模式 `--release-source tags`（同步支持 `fy-starchart.toml` 的 `release_source` 与 Action 输入 `release-source`），按需筛选 `SemVer` Git Tags 并解析对应提交日期。
- **自身图表展示与 CI 工程完善**：补充 `cargo-llvm-cov` 与 Codecov OIDC 覆盖率上报、公开仓 `v*` 标签自动双语发版与图表联动工作流、自举 Star History 工作流，并按统一四组顺序整理 README 徽章与居中自适应宽度展示。

## [0.1.0] - 2026-12-26

### 新增

- **核心排版与防碰撞引擎**：
  - 线性 Nice Numbers 刻度算法（固定 4 区间、双轴强制对齐水平网格）与紧凑数字格式化；
  - 全局等宽确定性字宽估算、单/双行顶栏自适应、原生零外链双段药丸徽章与极简线条图例；
  - SemVer 三级漏斗、14 天增速拐点加权与贪心 NMS 80+ 版本防重叠筛选，辅以全量 X 轴底边微细刻度线；
  - 全量级自动升档里程碑与四向 AABB 碰撞避让求解器。
- **双主题多语言纯 CSS 动效 SVG 渲染器**：
  - 支持单仓库图表（`740 × 298` / 自动折行 `740 × 316`）与组织主页双联看板（`740 × 320`）；
  - 批量输出 `en` / `zh-CN` × `dark` / `light` 静态 SVG，内置纯 CSS `@keyframes` 动效与 `prefers-reduced-motion` 静态降级，支持品牌主/辅色覆写。
- **全生态数据源适配器与离线地理模块**：
  - GitHub `/stargazers/history`（含 HTTP 202 重试与 `/stargazers` 分页兜底）、`/releases` 及组织多仓聚合与用户 `location` 增量缓存；
  - 可插拔第二轴适配器：`crates.io`（支持多包 Workspace 聚合与 `<= 1 req/s` 礼貌限速）、`npm`、`PyPI` 及本地 JSON/CSV 自定义时序；
  - 纯离线中英文国家/城市 ISO-3166-1 词典与原创简化矢量世界热力地图。
- **CLI 与自动化交付**：
  - 提供 `repo`、`org`、`render`、`demo`、`init` 五个子命令、声明式 `fy-starchart.toml` 配置及可复用 Composite GitHub Action（`action.yml`）。
