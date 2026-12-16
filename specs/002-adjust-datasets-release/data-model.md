# Data Model: 股票复权、A股标的列表与 GitHub Release 发布

在 [001 数据模型](../001-financial-data-access/data-model.md) 基础上扩展。当前产品支持 dataset discovery、股票日线和股票列表。001 的通用规则继续适用：同批 `fetched_at` 统一；全部校验通过后才输出；坏行、重复键、非有限值使整批失败；不补造非交易日；结果顺序由用户 `ORDER BY` 决定。SQL 签名与错误见 [contracts/sql.md](contracts/sql.md)，来源映射见 [contracts/eastmoney.md](contracts/eastmoney.md)，发布资产见 [contracts/release.md](contracts/release.md)。用户已撤回 ETF/index 日线范围，因为 Eastmoney 历史 `f56/f57` 原始字段证据不可得；来源映射未核验，历史观察仅保留在 [research.md](research.md)。

## 1. 复权口径 Adjustment

| 值 | 含义 | 来源映射 |
| --- | --- | --- |
| `none` | 不复权（默认） | `fqt=0` |
| `qfq` | 前复权 | `fqt=1` |
| `hfq` | 后复权 | `fqt=2` |

- 只属于股票日线，影响 `open/high/low/close`；`volume_shares`、`amount` 与口径无关（[research R1](research.md#r1-复权口径参数与来源映射)）。
- 输出值等于请求值；来源不返回口径标识，无法从响应核对。
- 有限的零或负价格合法；非有限值仍失败。

## 2. 证券代码 SecurityCode

带前缀的 6 位代码，用于校验和来源映射，不输出为独立实体。

| 前缀 | 支持代码段 | 市场号 |
| --- | --- | --- |
| `sh` | 600/601/603/605/688/689 | 1 |
| `sz` | 000/001/002/003/300/301/302 | 0 |
| `bj` | 920 | 0 |

校验规则：
- 小写前缀 + 恰好 6 位 ASCII 数字；不 trim、不转大小写，且须匹配沪深北 A 股代码段。
- 响应 envelope 的 `code` 必须等于请求的 6 位数字，`market` 必须等于对应市场号。

## 3. 股票日线记录 StockDailyRecord（扩展 001）

列与 001 完全相同（12 列，顺序不变）：

```text
symbol VARCHAR, trade_date DATE, open DOUBLE, high DOUBLE, low DOUBLE, close DOUBLE,
volume_shares BIGINT, amount DOUBLE, currency VARCHAR, source VARCHAR,
adjustment VARCHAR, fetched_at TIMESTAMPTZ
```

变化：
- `symbol` 取值范围扩大到第 2 节股票段。
- `adjustment ∈ {none, qfq, hfq}`，等于请求口径。
- `open/high/low/close` 在 `qfq` 下可为零或负数。
- 唯一键 `(symbol, trade_date, source, adjustment)` 不变。

## 4. Scope update

ETF/index daily data were removed from product scope at the user's direction because Eastmoney historical `f56/f57` raw field evidence was unavailable. No ETF/index mapping or volume conversion was verified; SSE and Eastmoney observations in [research.md](research.md) remain historical research only.

## 5. A 股标的 StockListing

| 列 | 类型 | 约束 |
| --- | --- | --- |
| `symbol` | VARCHAR | `sh`/`sz`/`bj` + 6 位，落在第 2 节股票段 |
| `name` | VARCHAR | 来源名称原样（含 `*ST`、全角、内嵌空格），非空 |
| `exchange` | VARCHAR | `sh` / `sz` / `bj`，等于 `symbol` 前缀 |
| `source` | VARCHAR | `eastmoney` |
| `fetched_at` | TIMESTAMPTZ | 整次分页完成后统一赋值 |

- 唯一键 `(symbol, source)`。
- 是来源某一时点的快照，包含来源仍列出的退市/停止交易股票；不是“当前在市”清单，不含上市日期或状态列。
- 原始行 → 输出的状态流转：

```mermaid
stateDiagram-v2
    [*] --> Paging: 第 1 页取得 total
    Paging --> Paging: 下一页（total 一致，页数/行数/正文未超限）
    Paging --> Failed: 页失败 / total 变化 / 超限 / deadline
    Paging --> Checked: 已取 ceil(total/100) 页
    Checked --> Failed: Σ原始行 ≠ total / 重复键 / 坏字段 / 市场号与段矛盾
    Checked --> Filtered: 剔除非股票段行（排除规则）
    Filtered --> Emitted: 统一 fetched_at 后输出
    Failed --> [*]
    Emitted --> [*]
```

## 6. 能力目录 Capability（结构不变）

`aki_datasets()` 列不变：`dataset, function_name, source, description`。当前产品目录行：

| dataset | function_name | source | description |
| --- | --- | --- | --- |
| stock_daily | aki_stock_daily | eastmoney | 沪深北 A 股历史日线；adjust 可选 none/qfq/hfq；最多 366 自然日 |
| stock_list | aki_stock_list | eastmoney | 沪深北 A 股代码与名称快照；含来源仍列出的退市股票 |

- 目录与入口注册来自同一静态定义。
- 每个已注册入口在目录中恰有一行，反之亦然。

## 7. 发布组合 ReleaseCombo

| 字段 | 说明 |
| --- | --- |
| `duckdb_version` | `v1.5.4` / `v1.5.5` / `v1.5.6` / `v2.0.0`，以及后续明确纳入矩阵的稳定版本 |
| `platform` | `linux_amd64` / `linux_arm64` / `osx_amd64` / `osx_arm64` |
| `crate_version` | `1.10504.0` / `1.10505.0` / `1.10506.1` |
| `runner` / `container` | 见 [research R9](research.md#r9-发布-ci自建矩阵而非复用官方分发工作流) |
| `extension_tag` | 发布 tag（预演为 `v0.0.0-dry-run`） |
| `source_commit` | 40 位 commit SHA |
| `extension_sha256` | `duckaki.duckdb_extension` 的 SHA256 |
| `signed` | 恒为 `false` |
| `verification` | 冒烟各项结果、解包后的官方 CLI 二进制 SHA256、glibc 上限（Linux） |

首发矩阵共 16 个组合，键为 `(duckdb_version, platform)`。入口 ABI 由目标引擎版本决定。1.5.x 使用 V1 入口，v2.0.0 使用原生 V2 入口。扩展元数据中的引擎版本与平台须与组合键一致。

## 8. Release 资产集 ReleaseAssetSet

```mermaid
stateDiagram-v2
    [*] --> Validated: tag 格式/长度/与 Cargo 版本一致
    Validated --> Built: 16 组合构建+回归+冒烟全部通过
    Validated --> Aborted: 任一组合失败
    Built --> Assembled: 矩阵完整、身份一致、哈希一致、生成 SHA256SUMS
    Built --> Aborted: 聚合检查失败
    Assembled --> DryRunDone: workflow_dispatch（不发布）
    Assembled --> Refused: 同名 Release/草稿已存在
    Assembled --> Draft: 创建草稿并上传 34 个资产
    Draft --> Published: 资产核对通过，公开（后缀 tag 为 prerelease）
    Draft --> DraftLeft: 核对失败，保留草稿交维护者
    Aborted --> [*]
    Refused --> [*]
    DryRunDone --> [*]
    DraftLeft --> [*]
    Published --> [*]
```

不变量：`Published` 状态下资产恰为 16 ZIP + 16 gz + `manifest.json` + `SHA256SUMS`；所有 `extension_tag` 相同且等于 Release tag；所有 `source_commit` 相同且等于 tag 指向的提交。
