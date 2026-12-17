# Roadmap

状态：**v0.3.0 默认交付 dataset discovery、东方财富和腾讯股票日线、股票列表及沪深 A 股大宗交易**。腾讯与大宗交易来源资格已完成并进入默认组合。大宗交易成交值和重复行已与交易所披露对照；同一来源报表的 `PREMIUM_RATIO` 原始 JSON `null` 已核实。该 null 样本是函数不支持的 REIT 代码；全历史扫描未在支持的股票代码中发现可空值。四个 DuckDB 版本的离线回归已在 macOS arm64 通过；四个版本的 Linux ARM64 默认发布产物也通过官方 CLI 冒烟。当前共对五个版本/平台组合完成发布冒烟（另含 DuckDB v2.0.0 macOS ARM64）；其余平台未在本轮构建。ETF 与指数功能因无法核实 Eastmoney 历史 `f56/f57` 原始字段证据而移出产品范围。历史资料见[G2 记录](validation/g2-source.md)、[验收报告](validation/acceptance.md)和[研究笔记](../specs/002-adjust-datasets-release/research.md)。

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
- [x] **P5a (Feature 003 腾讯日线)**：量额、复权、代码段及边界已通过真实来源核验并默认开放。
- [x] **P5b (Feature 003 个股大宗交易)**：逐笔成交与交易所披露已核对；同一来源报表的 `PREMIUM_RATIO` JSON null 表示已实证，默认交付开启。样本为函数不支持的 REIT 代码；支持股票样本未观察到可空值。
- [x] **P6 社区目录发布**：[community-extensions#3992](https://github.com/duckdb/community-extensions/pull/3992) 已合并，社区 CI 为 DuckDB v1.5.6 / v2.0.1 × linux_amd64 / linux_arm64 / osx_amd64 / osx_arm64 构建并签名分发，`INSTALL duckaki FROM community` 可用。descriptor 固定源码提交 `811dd6d`，社区构建当前只含 `aki_datasets`、东方财富 `aki_stock_daily` 与 `aki_stock_list`。

## 核心接口边界

| 数据集 | 表函数 | 支持参数 | 关键特性 / 计量单位 / 状态 |
|---|---|---|---|
| 能力目录 | `aki_datasets()` | 无 | 默认交付；离线列出已开放组合 |
| 股票日线 | `aki_stock_daily(...)` | `symbol`, `start_date`, `end_date`, `source`, `adjust` | `eastmoney` 与显式选择的 `tencent` 默认交付。沪深北 A 股；量为股；`sh689` 量为存托凭证份数 |
| 股票列表 | `aki_stock_list(...)` | `source` | 默认交付；沪深北全量快照，含退市代码，排除可转债与废弃代码 |
| 个股大宗交易 | `aki_stock_block_trades(...)` | `symbol`, `start_date`, `end_date`, `source` | 默认交付开启；仅沪深 A 股，排除北交所及其他非沪深 A 股证券；价格 CNY/股、量为股、金额 CNY |

## 后续演进方向

| 方向 | 启动条件 | 目标与考虑 |
|---|---|---|
| 第二数据源接入 | 东方财富覆盖缺口或可靠性补充 | 保持现有数据模型一致性；无法对齐则建立独立数据集入口 |
| 缓存与增量同步 | 用户有高频重复拉取或盘后批量拉取需求 | 增量分区写入、前复权历史修订处理、原子事务物化 |
| 社区构建同步 v0.3.0 | 社区用户需要腾讯日线或个股大宗交易 | 更新 descriptor 的 `ref` / `variegata` 与 `version` 后重新提交 PR；当前社区构建的 `extension_version` 显示为提交哈希 `811dd6d` 而非 descriptor 版本 |
