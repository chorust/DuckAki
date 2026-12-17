# Implementation Plan: 腾讯 A 股日线与个股大宗交易

**Branch** `master` | **Feature directory** `003-stock-daily-block-trades` | **Date** 2026-12-16 | **Spec** [规格](spec.md)

**Input** [规格](spec.md)、[上游调研](../../docs/akshare-upstream-review.md)与 [v0.2.0 已交付合同](../../docs/spec.md)。Spec Kit 返回的 `BRANCH` 值为当前功能标识 `003-stock-daily-block-trades`。实际检出的 Git 分支为 `master`。

## Summary

先验证腾讯是否能作为 `aki_stock_daily(..., source='tencent')` 的第二来源，在两套 DuckDB 绑定中复用现有 12 列输出。随后为沪深 A 股增加 `aki_stock_block_trades(..., source='eastmoney')`，按标的及日期区间返回逐笔成交。每项能力独立完成直源核验、离线回归和发布冒烟，再登记到离线目录。

## Technical Context

| 项目 | 方案 |
| --- | --- |
| Language/Version | Rust 1.92.0，edition 2024。 |
| Primary Dependencies | 保留 `ureq` 3.4.2 / rustls、`serde_json`、`chrono`，使用已有 DuckDB C API V1 与 2.0 原生 C API V2 绑定。 |
| Storage | 每次扫描暂存已核验的结果。用户通过现有 DuckDB 表或 Parquet 显式物化。 |
| Testing | Rust 解析和验证单测、SQLLogicTest、Python loopback 集成测试、发布工具单测、与发布物匹配的 DuckDB CLI 冒烟。受控真实来源对照独立执行。 |
| Target Platform | 沿用现有 Linux / macOS 与 DuckDB v1.5.4、v1.5.5、v1.5.6、v2.0.0 发布矩阵，以及以 v1.5.6 稳定 C API 构建的既有 v2.0.1 社区路径。 |
| Project Type | 单个原生 DuckDB 扩展，普通运行仅从固定 HTTPS 端点读取。 |
| Performance Goals | 新入口最多 366 个自然日，全次取数加验证共用 30 秒预算。离线目录在 2 秒内返回。 |
| Constraints | Bind 阶段零请求，执行前复检宿主外部访问设置，保持原有错误类别和回调 panic 隔离。每项能力使用实际来源及批次获取时间，完整批通过后才输出。 |
| Scale/Scope | 一次查一只股票。腾讯计划覆盖现有沪深京代码段，东方财富大宗交易覆盖沪深 A 股。日线最多 366 行，成交记录另设请求数和行数上限。 |

## Constitution Check

**研究前** 检查通过。宪章文件仍为模板。以现有 SQL 合同和本功能规格作为评审依据，核对显式来源、固定结构、宿主禁网、中断、原子输出及兼容性。 [宪章](../../.specify/memory/constitution.md) · [001 SQL 合同](../001-financial-data-access/contracts/sql.md)

**设计后** 检查通过。两个来源路径各自验证身份、口径与完整性。现有东方财富日线及列表的行为保留，两套绑定共用同一数据合同。正常发布构建保留固定端点，loopback 注入只用于测试构建。真实来源资格由可复核证据判定，离线发布流程可重复运行。 [研究](research.md) · [SQL 合同](contracts/sql.md) · [来源合同](contracts/sources.md)

## Project Structure

### Documentation (this feature)

```text
specs/003-stock-daily-block-trades/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
└── contracts/
    ├── sql.md
    └── sources.md
```

### Source Code (repository root)

```text
src/
├── core.rs                # 按入口验证来源、日期、结果及目录组合
├── lib.rs                 # 声明来源模块
├── source_http.rs         # 提取并复用现有有界 HTTP 与截止时间逻辑
├── eastmoney.rs           # 既有日线和标的列表继续使用原解析
├── tencent.rs             # 腾讯日线请求与验证
├── eastmoney_block.rs     # 东方财富大宗交易查询与完整性验证
├── bindings.rs            # V1 绑定
└── bindings_v2.rs         # V2 绑定
release/duckdb/            # 各版本构建的能力配置
scripts/release_tools.py   # 组合目录与入口冒烟
test/sql/                  # SQL 参数、目录及宿主契约
tests/fixtures/            # 可再分发的脱敏或合成响应
tests/integration/         # loopback 请求、执行边界和 SQL 输出
tests/release/             # 发布工具回归
```

**Structure Decision** 以单一 Rust 扩展交付。来源适配器处理单位、响应结构与完整性。共享请求和批次验证留在核心模块，绑定负责参数、宿主访问检查与输出向量。提取现有有界传输时保留东方财富日线与列表各自限额和调用约定。

### Implementation Sequence

1. **腾讯来源资格和日线。** 按 [来源合同](contracts/sources.md) 完成 FR-004、SC-001 记录。复用 `DailyRequest`、`DailyRecord` 和 `FetchBatch`，在核心区分日线来源与列表来源，让 V1/V2 走同一显式分发，保持现有东方财富路径和字段。以受控 fixture 验证复权键、区间裁剪、批次、单位和 host 错误。资格通过后开启腾讯目录组合及实际调用权限。
2. **个股大宗交易。** 核验日期约束、量额及成交重数，补齐 FR-008、SC-002 的两市证据。新增请求及结果模型、东方财富报表读取和两套表函数绑定。测试大于一个结果向量的多批输出及同字段成交重数。资格通过后同时开启入口和目录组合。
3. **兼容性及发布验收。** 目录唯一键转为 `(dataset, source)`。更新 `scripts/release_tools.py` 的预期组合、每个组合对应的禁网与非法参数冒烟及现有调用方断言。依次覆盖 V1/V2 及既有社区兼容路径，更新 README（中英）、现有合同、SQL 示例和来源核验记录。发布路径采用现有离线冒烟。 [验收指南](quickstart.md)

依据现有 `delivered-*` 约定为两项能力设置独立的交付开关。核验之前在 test-support 构建中覆盖两项入口并通过 loopback 测试。每项资格通过后，再同步启用根与适用的发布 manifest，普通构建的目录和调用权限使用同一开关。核验未完成的能力不进入发布件的对外目录。
