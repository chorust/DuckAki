# SQL 接口合同 / 003

继承 [001 SQL 合同](../../001-financial-data-access/contracts/sql.md)和 [002 已交付接口](../../002-adjust-datasets-release/contracts/sql.md)。大宗交易使用本文件给出的接口和专用请求限额。 [数据模型](../data-model.md) · [来源合同](sources.md)

## `aki_stock_daily`

```text
aki_stock_daily(symbol VARCHAR, start_date DATE, end_date DATE,
                source = <VARCHAR>, adjust = <VARCHAR>) → TABLE
```

- 保留 12 列、列序和类型。`source` 必须显式选择。`eastmoney` 行为沿用 002；腾讯已通过真实来源核验并由默认构建开放，使用 `source='tencent'` 选择。
- `adjust` 省略时为 `none`，显式取值限 `none`、`qfq`、`hfq`。显式 NULL、大小写变体或其他值属于无效参数。腾讯以验证后的响应口径写 `adjustment`，错误键对应 `DUCKAKI_SOURCE_DATA`。区间内没有记录且来源确认覆盖范围和标的时返回零行。
- 腾讯补充现有沪深京代码范围。结果按数据模型写入实际来源、统一单位和本次获取时间。来源价格可随取数时点变化。

## `aki_stock_block_trades`

```text
aki_stock_block_trades(symbol VARCHAR, start_date DATE, end_date DATE,
                       source = <VARCHAR>) → TABLE (
    symbol VARCHAR,
    trade_date DATE,
    deal_price DOUBLE,
    volume_shares BIGINT,
    amount DOUBLE,
    premium_ratio DOUBLE,
    buyer_branch VARCHAR,
    seller_branch VARCHAR,
    currency VARCHAR,
    source VARCHAR,
    fetched_at TIMESTAMPTZ
)
```

- 显式 `source='eastmoney'`，仅沪深 A 股代码（小写 `sh`／`sz` + 六位数字，符合现有代码段规则）。存托凭证 `sh689`、B 股、基金、北交所及不匹配前缀在请求前拒绝。通用日线复权参数对此入口无效，由 DuckDB 拒绝未知参数。该交付开关在根 manifest 与四个发布 manifest 中默认启用。
- 每条成交以单独记录返回，字段相同的成交保留重数。不承诺表函数的行序。按 `(symbol, trade_date)` 可与预先选定一个日线来源和口径的结果关联。来源明确零成交时返回零行，保留输出结构。
- 单次扫描使用 30 秒共享预算。报表专用上限为 63 次逻辑请求、累计结果 4,096 条、每次响应头 32 KiB、解码正文 1 MiB。单日仍超过有效单页容量、任何上限达到后仍缺数据或服务端声明根总数超限均使查询失败。 [分区规则](sources.md#东方财富个股大宗交易)

## `aki_stock_list` 与 `aki_datasets`

- 股票列表沿用 `aki_stock_list(source='eastmoney')`。对列表使用 `source='tencent'` 在请求前拒绝。
- 目录字段保持原样。两项均交付后，目录应恰含 `(stock_daily, aki_stock_daily, eastmoney)`、`(stock_daily, aki_stock_daily, tencent)`、`(stock_list, aki_stock_list, eastmoney)` 和 `(stock_block_trades, aki_stock_block_trades, eastmoney)`。两个新增组合各自通过核验再开放。
- `enable_external_access=false` 下目录正常工作。运行 `DESCRIBE` 或普通 `EXPLAIN` 时联网入口只校验参数和宿主访问设置。`EXPLAIN ANALYZE` 会执行查询。执行前复检当前设置，外部访问受限时零请求。

## 参数、结果与失败

| 情况 | 结果 |
| --- | --- |
| 来源缺失、NULL、空或未知，标的非法，日期缺失、无限或倒置，口径非法 | `DUCKAKI_INVALID_ARGUMENT` 或 DuckDB 的参数类型错误，零请求。 |
| 请求 367 日及以上 | `DUCKAKI_LIMIT_EXCEEDED`，零请求。两端同日和 366 日区间有效。 |
| 禁止外部访问或无法读取该设置 | `DUCKAKI_EXTERNAL_ACCESS_DISABLED`，零请求。 |
| HTTP 非 2xx、连接失败、读取中断或全局 deadline 到期 | `DUCKAKI_SOURCE_ACCESS`。 |
| 口径或标的错误、范围矛盾、重复日线键、类型错误、含糊空响应、分段笔数矛盾 | `DUCKAKI_SOURCE_DATA`。 |
| 头、正文、行数、请求数、单日完整读取上限触发 | `DUCKAKI_LIMIT_EXCEEDED`。 |
| 宿主取消 | 查询失败。同步在途响应受剩余 deadline 限制。 |
| 内部不变量或 panic | `DUCKAKI_INTERNAL`，同一连接仍可使用。 |

失败批次零输出。用户可以另起查询显式选择已验证来源。`LIMIT` 不改变完整批验证。可用 `ORDER BY` 明确排序，用 `CREATE TEMP TABLE … AS` 或 Parquet 保存当次结果和获取时间。错误应提供来源和阶段，避免完整查询 URL、响应体或凭据出现在输出。
