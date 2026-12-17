# DuckAki Spec (v0.3.0)

状态：**v0.3.0 默认交付 `aki_datasets()`、东方财富和腾讯来源的 `aki_stock_daily()`、`aki_stock_list()`，以及沪深 A 股 `aki_stock_block_trades()`**。腾讯日线与大宗交易已通过各自的来源核验并启用。大宗交易同一报表的 `PREMIUM_RATIO` JSON `null` 已实证；该样本属于函数不支持的 REIT，支持股票样本未观察到可空字段缺失值。Linux ARM64 的四个 DuckDB 版本均通过默认发布 CLI 冒烟；其他平台尚未逐一构建。ETF 与指数功能因无法取得 Eastmoney 历史 `f56/f57` 原始字段证据而移出产品范围，这些来源映射未核验，也不构成 G2 通过。历史资料见[研究笔记](../specs/002-adjust-datasets-release/research.md)、[G2 记录](validation/g2-source.md)和[验收报告](validation/acceptance.md)。

## 目标与用户场景

让使用 DuckDB 做本地分析的人，以稳定的表结构消费财经数据，减少重复抓取、字段清洗和文件转换。

产品是财经数据 DuckDB 扩展，Rust 数据模块负责请求与规范化。运行时完全独立于 Python 环境，仅通过 DuckDB 原生 SQL 表函数提供接口。

## 支持的 DuckDB 运行时与发布矩阵

DuckAki 配置了 4 个 DuckDB 版本与 4 个目标平台的 16 种发布组合。下表描述发布目标，不代表每个组合都已构建或验收：

| 平台 / DuckDB 版本 | v1.5.4 | v1.5.5 | v1.5.6 | v2.0.0 |
|---|---|---|---|---|
| `linux_amd64` (glibc 2.28) | 目标 | 目标 | 目标 | 目标 |
| `linux_arm64` (glibc 2.28) | 目标 | 目标 | 目标 | 目标 |
| `osx_amd64` (x86_64) | 目标 | 目标 | 目标 | 目标 |
| `osx_arm64` (Apple Silicon) | 本机离线回归 | 本机离线回归 | 本机离线回归 | 本机 CLI 冒烟 |

产物元数据记录目标 DuckDB 版本和平台。已观察到 v2.0.0 产物被 v1.5.5 官方 CLI 拒绝；逐版本元数据检查仍需在相应构建产物上完成。

当前默认注册 4 个函数；`aki_stock_daily` 默认开放 `eastmoney` 与显式选择的 `tencent` 来源，`aki_stock_block_trades` 默认开放 `eastmoney` 来源。

## SQL 表函数接口

当前版本默认注册 4 个原生表函数：

```sql
-- 1. 离线能力目录
aki_datasets() -> TABLE (
    dataset VARCHAR,
    function_name VARCHAR,
    source VARCHAR,
    description VARCHAR
);

-- 2. 沪深北 A 股日线（支持复权）
aki_stock_daily(
    symbol VARCHAR,
    start_date DATE,
    end_date DATE,
    source = <VARCHAR>,
    adjust = 'none' | 'qfq' | 'hfq'
) -> TABLE (
    symbol VARCHAR,
    trade_date DATE,
    open DOUBLE,
    high DOUBLE,
    low DOUBLE,
    close DOUBLE,
    volume_shares BIGINT,
    amount DOUBLE,
    currency VARCHAR,
    source VARCHAR,
    adjustment VARCHAR,
    fetched_at TIMESTAMPTZ
);

-- 3. A 股全市场代码快照列表
aki_stock_list(
    source = <VARCHAR>
) -> TABLE (
    symbol VARCHAR,
    name VARCHAR,
    exchange VARCHAR,
    source VARCHAR,
    fetched_at TIMESTAMPTZ
);

-- 4. 沪深 A 股个股大宗交易（默认构建已启用）
aki_stock_block_trades(
    symbol VARCHAR,
    start_date DATE,
    end_date DATE,
    source = <VARCHAR>
) -> TABLE (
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
);

```

## 参数规则与校验边界

1. **必填与命名参数**：
   - 联网入口的 `source` 均须显式指定，缺失、NULL、空串或该入口不支持的值在请求前以 `DUCKAKI_INVALID_ARGUMENT` 拒绝。
   - 日线支持 `'eastmoney'` 与 `'tencent'`；腾讯来源已通过独立实盘核验并由默认构建开放。股票列表仅支持 `'eastmoney'`。大宗交易仅支持 `'eastmoney'`，受 `delivered-eastmoney-block-trades` 开关控制并默认开放。来源合同只接受已核验的可空字段缺失表示。
   - `adjust` 仅适用于 `aki_stock_daily`，默认为 `'none'`。接受 `'none'`、`'qfq'`（前复权）、`'hfq'`（后复权）。大写、空串或其他取值在请求前拒绝。
2. **代码段与市场前缀**：
   - 必须使用 2 位小写字母前缀 + 6 位数字代码。
   - 日线沪深北 A 股代码段：上海 (`sh`) `600`, `601`, `603`, `605`, `688`, `689`；深圳 (`sz`) `000`, `001`, `002`, `003`, `300`, `301`, `302`；北京 (`bj`) `920`。旧北交所代码 `43`, `83`, `87`, `88` 明确拒绝。
   - 大宗交易仅接受沪深 A 股段，排除北交所和所有其他非沪深 A 股证券，包括 `sh689` 存托凭证、B 股与基金。
   - 不符合对应入口市场和代码段的输入在请求前以 `DUCKAKI_INVALID_ARGUMENT` 拒绝，零网络请求。
3. **日期区间限制**：
   - `start_date <= end_date`，日期两端均包含；同日区间有效。
   - 日线与大宗交易每次查询的自然日跨度均不得超过 366 天；超限在请求前以 `DUCKAKI_LIMIT_EXCEEDED` 拒绝。
4. **宿主外部访问约束**：
   - 当 DuckDB 设置 `SET enable_external_access=false;` 时，所有发起网络访问的数据集入口在 bind 阶段及 init 阶段均直接以 `DUCKAKI_EXTERNAL_ACCESS_DISABLED` 拒绝，不发起任何 HTTP 请求。
   - `aki_datasets()` 作为纯本地静态目录，在任何网络禁运状态下保持 100% 可用。

## 异常体系与分类合同

| 错误代码 | 触发场景 | 宿主连接状态 |
|---|---|---|
| `DUCKAKI_INVALID_ARGUMENT` | 代码前缀/段错误、跨入口混用、废弃段、非法口径、日期倒置、缺失必填项 | 完全可用，零网络消耗 |
| `DUCKAKI_LIMIT_EXCEEDED` | 日期跨度超 366 天、响应正文/行数/请求数超限、大宗交易单日分页容量超限 | 完全可用，零网络消耗或整批失败 |
| `DUCKAKI_EXTERNAL_ACCESS_DISABLED` | 宿主配置禁止外部网络访问 | 完全可用，零网络消耗 |
| `DUCKAKI_SOURCE_ACCESS` | 网络超时、DNS 失败、HTTP 4xx/5xx、重定向 | 完全可用，宿主不崩溃 |
| `DUCKAKI_SOURCE_DATA` | 响应非合法 JSON、身份或口径不匹配、覆盖不完整或矛盾、未知缺失标记、分页/分段总数矛盾 | 完全可用，整批失败保护 |
| `DUCKAKI_INTERNAL` | 回调内部脱敏 panic 兜底 | 完全可用，隔离保护 |

## 已知限制与使用建议

1. **复权口径语义**：复权价格由上游计算提供，扩展不自行推导。前复权价格会随未来除权除息事件推移发生漂移，如需持久复现请在拉取后物化至 Parquet 并保存 `fetched_at`。腾讯必须返回与请求一致的 `none`、`qfq` 或 `hfq` 口径；缺少对应序列、口径冲突或覆盖无法确认时整批失败，不自动回退到其他来源或口径。
2. **股票列表覆盖范围**：`aki_stock_list` 获取来源当前快照，包含退市及暂停交易标的，不指示当前交易状态。全量分页拉取需要一定时间，推荐通过 `CREATE TEMP TABLE ... AS SELECT` 一次性物化后反复使用。
3. **日线单位**：价格为人民币元/股，成交额为人民币元。腾讯 `sh688` 与 `sh689` 原始成交量已是股数或存托凭证份数；其他支持代码按来源“手”× 100 换算为股。`sh689` 为存托凭证代码，`volume_shares` 表示凭证份数而非底层股票股数，价格为人民币元/份。腾讯日线沿用 12 列结构与既有逻辑可空性。
4. **大宗交易范围与字段**：`aki_stock_block_trades` 显式指定 `source='eastmoney'`，只支持单只沪深 A 股；不支持北交所及其他非沪深 A 股证券，包括 B 股、基金和 `sh689` 存托凭证。固定 11 列依次为 `symbol`, `trade_date`, `deal_price`, `volume_shares`, `amount`, `premium_ratio`, `buyer_branch`, `seller_branch`, `currency`, `source`, `fetched_at`。价格为人民币元/股、成交量为股、成交额为人民币元；`premium_ratio` 为有符号比例（`0.01` 表示溢价 1%，负数表示折价）。来源明确未披露的折溢价和营业部字段保留 `NULL`；未知空标记、缺失必需字段或不可信量额使整批失败。同字段值的多笔成交保留独立行。
5. **完整性和资源限制**：日线和大宗交易日期范围首尾包含，最多 366 个自然日。大宗交易单次扫描共享 30 秒取数与校验预算，最多 63 次逻辑请求和 4,096 条记录；无法确认完整覆盖、分页或分段计数矛盾、来源错误及超限均使整批失败，不返回部分结果。仅来源明确确认无行情或无成交时返回保留结构的零行结果。
6. **独立来源资格**：腾讯日线与东方财富大宗交易已通过来源核验并进入默认构建。大宗交易成交值及重复行与沪深交易所披露对照；同一来源报表的 `PREMIUM_RATIO` 原始 JSON `null` 已核实。该 null 样本是函数不支持的 REIT 代码；全历史扫描未在支持的股票代码中发现可空值。
