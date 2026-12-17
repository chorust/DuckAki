# Data Model: 腾讯 A 股日线与个股大宗交易

## A 股标的

`symbol` 是小写市场前缀与六位字符串代码的组合。保留前导零。日线沿用 [002 代码范围](../002-adjust-datasets-release/contracts/sql.md#aki_stock_daily扩展)，大宗交易取该范围中的沪深 A 股代码，`sh689` 存托凭证属于日线范围。腾讯跨换码历史以请求的现行代码呈现，交易所旧代码只用于来源对照。旧北交所代码、市场前缀和代码段不匹配的代码在请求前拒绝。

## 请求与批次

| 实体 | 字段 | 验证 |
| --- | --- | --- |
| 日线请求 | `symbol`, `start_date`, `end_date`, `source`, `adjust` | 来源由日线入口验证。两端为有限日期，含首尾共 1–366 个自然日。口径默认为 `none`。 |
| 大宗交易请求 | `symbol`, `start_date`, `end_date`, `source` | 来源固定选择 `eastmoney`，标的是沪深 A 股。日期规则与日线相同。 |
| 读取批次 | 已验证请求、规范化记录、批次完成时间 | 同批 `fetched_at` 一致。任一限制、字段、覆盖或身份验证失败时丢弃整个批次。来源确认无数据时批次记录数为零。 |

## 股票日线

沿用 [001 的列名、顺序与逻辑可空性](../001-financial-data-access/contracts/sql.md#aki_stock_daily)。新增来源值 `tencent`。每批 `(symbol, trade_date, source, adjustment)` 唯一。OHLC 为有限数，允许复权下有限零值及负值。腾讯原始数量按各代码段规范化到股数。`689` 为存托凭证，`volume_shares` 表示凭证份数，价格是每份凭证的人民币价格。`volume_shares` 和 `amount` 的逻辑可空性沿用既有 schema。腾讯只在来源证据允许的缺失情形返回 NULL。其余情况下量额缺失或无法验证会使整批失败。 [腾讯来源合同](contracts/sources.md#腾讯-a-股日线)

## 大宗交易记录

字段按下表顺序返回。`DATE` 取北京时间所属交易日。可空字段仅接受已核验的未披露表示。

| 字段 | 类型 | 可空 | 含义 |
| --- | --- | --- | --- |
| `symbol` | `VARCHAR` | 否 | 与日线可关联的带市场前缀代码。 |
| `trade_date` | `DATE` | 否 | 交易所交易日。 |
| `deal_price` | `DOUBLE` | 否 | 有限正成交价，人民币元每股。 |
| `volume_shares` | `BIGINT` | 否 | 正整数股数，按股披露。 |
| `amount` | `DOUBLE` | 否 | 有限正成交额，人民币元，保留来源的披露精度。 |
| `premium_ratio` | `DOUBLE` | 是 | 有符号有限比例。`0.01` 表示溢价 1%，`-0.01` 表示折价 1%。 |
| `buyer_branch` | `VARCHAR` | 是 | 来源披露的买方营业部或席位名称。 |
| `seller_branch` | `VARCHAR` | 是 | 来源披露的卖方营业部或席位名称。 |
| `currency` | `VARCHAR` | 否 | `CNY`。 |
| `source` | `VARCHAR` | 否 | `eastmoney`。 |
| `fetched_at` | `TIMESTAMPTZ` | 否 | 本批取数及验证完成时间。 |

`(symbol, trade_date)` 对日线是关联键，对逐笔成交可重复。每条来源记录对应一行，即使整行投影字段相同。源端未确认稳定成交标识，因此公开结果没有成交 ID，也没有跨快照可用的去重键。

## 来源核验与能力目录

| 实体 | 字段 | 约束 |
| --- | --- | --- |
| 来源核验记录 | 数据集、来源、端点、输入、UTC 获取时间、响应摘要及哈希、样本覆盖、交易所对照、结论 | 每个新增组合独立得出通过或失败。响应证据按数据来源许可受控留存。 |
| 能力目录行 | `dataset`, `function_name`, `source`, `description` | `(dataset, source)` 唯一。静态登记的能力须与发布构建中可实际调用的能力一致。暂时来源不可达不改变目录。 |
