# 更新日志

[English](CHANGELOG.md) | 简体中文

本文件记录 `fy-starchart` 各版本的重要变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/)。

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
