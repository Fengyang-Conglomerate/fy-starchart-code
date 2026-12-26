# 更新日志

[English](CHANGELOG.md) | 简体中文

本文件记录 `fy-starchart` 各版本的重要变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/)。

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
