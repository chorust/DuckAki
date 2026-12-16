# Roadmap

状态：**当前产品交付 dataset discovery、股票日线和股票列表 (v0.2.0)**。四个 DuckDB 版本的离线回归已在 macOS arm64 通过，发布工具覆盖 16 个配置组合并完成官方 CLI archive 哈希校验。除 osx_arm64 的 DuckDB v2.0.0 官方 CLI 冒烟外，其他平台尚未构建。用户已将 ETF 与指数功能移出产品范围，因为无法取得 Eastmoney 历史 `f56/f57` 原始字段证据；来源映射未核验。历史资料见[G2 记录](validation/g2-source.md)和[研究笔记](../specs/002-adjust-datasets-release/research.md)。

## 历史与当前交付

- [x] **P0 工程基线**：固定 Rust 1.92.0、DuckDB 1.5.5、extension-ci-tools 子模块。
- [x] **P1 (US1/US2)**：`aki_stock_daily` 12 列输出、手到股换算、日期过滤、统一 fetched_at、8 类错误分类、G1 宿主安全。
- [x] **P2 (US3/US4)**：`aki_datasets` 离线目录（<2s，0 请求）、SQL 关联、CTAS 物化与按月汇总。
- [x] **P3 (US5)**：本地 Parquet 导出与离线重读、G3 全量 2024 冒烟验证。
- [x] **P4 implementation (002-adjust-datasets-release)**：
  - [x] **DuckDB 2.0+ 原生 C API V2 迁移**：通过 `duckdb-neo` 和 `duckdb-loadable-macros` 实现 `duckaki_init_c_api_v2`，支持 v2.0.0 客户端及 `duckdb` 2.0 Python/CLI。
  - [x] **16 组合发布矩阵与自动化**：基于 `release/runtimes.json` 和 `scripts/release_tools.py` 自动化 tag 校验、matrix 生成、CI smoke、打包与完整发布校验（`release.yml`）。
  - [x] **股票复权行情实现**：`aki_stock_daily` 支持 `adjust := 'none'|'qfq'|'hfq'`，接受有限负价；离线 synthetic fixture 覆盖参数映射及量额不变性。历史来源观察见 `specs/002-adjust-datasets-release/research.md`。
  - [x] **全 A 股标的列表**：实现 `aki_stock_list(source='eastmoney')` 多页顺序拉取、total 完整性校验、非股票段与废弃段过滤、名称保留。
  - [x] **宿主 panic 隔离兜底**：V1/V2 表函数回调捕获 unwind 并转为脱敏 `DUCKAKI_INTERNAL`；测试注入确认同一连接可继续查询。

## 核心接口边界

| 数据集 | 表函数 | 支持参数 | 关键特性 / 计量单位 |
|---|---|---|---|
| 能力目录 | `aki_datasets()` | 无 | 列出当前支持的股票日线与股票列表 |
| 股票日线 | `aki_stock_daily(...)` | `symbol`, `start_date`, `end_date`, `source`, `adjust` | 沪深北 A 股；量为股（`volume_shares`）；支持复权 |
| 股票列表 | `aki_stock_list(...)` | `source` | 沪深北全量快照；含退市代码；排除可转债与废弃代码 |

## 后续演进方向

| 方向 | 启动条件 | 目标与考虑 |
|---|---|---|
| 第二数据源接入 | 东方财富覆盖缺口或可靠性补充 | 保持现有数据模型一致性；无法对齐则建立独立数据集入口 |
| 缓存与增量同步 | 用户有高频重复拉取或盘后批量拉取需求 | 增量分区写入、前复权历史修订处理、原子事务物化 |
| 扩展发布至 DuckDB 社区目录 | 外部用户有 `INSTALL duckaki FROM community` 需求 | 准备 community 仓库 PR、descriptor 配置与跨平台 CI 对齐 |
