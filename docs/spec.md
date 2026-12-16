# DuckAki Spec (v0.2.0)

状态：**当前产品支持 `aki_datasets()`、`aki_stock_daily()` 和 `aki_stock_list()`**。四个 DuckDB 版本的离线回归、DuckDB v2.0.0 官方 CLI 本机安装/加载和 v1.5.5 版本拒绝检查已记录。16 个版本/平台组合已配置，其他平台尚未逐一构建。用户已将 ETF 与指数功能移出产品范围，因为无法取得 Eastmoney 历史 `f56/f57` 原始字段证据；这些来源映射未核验，也不构成 G2 通过。历史资料见[研究笔记](../specs/002-adjust-datasets-release/research.md)和[G2 记录](validation/g2-source.md)。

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

当前产品只注册 `aki_datasets()`、`aki_stock_daily()` 和 `aki_stock_list()`。

## SQL 表函数接口

当前版本注册 3 个原生表函数：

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

```

## 参数规则与校验边界

1. **必填与命名参数**：
   - `source` 为必须显式指定的命名参数，当前仅支持 `'eastmoney'`。缺失、NULL 或空串均在请求前以 `DUCKAKI_INVALID_ARGUMENT` 拒绝。
   - `adjust` 为可选命名参数，仅适用于 `aki_stock_daily`，默认为 `'none'`。接受 `'none'`、`'qfq'`（前复权）、`'hfq'`（后复权）。大写、空串或其他取值在请求前拒绝。
2. **代码段与市场前缀**：
   - 必须使用 2 位小写字母前缀 + 6 位数字代码。
   - 股票代码段：
     - 上海 (`sh`)：`600`, `601`, `603`, `605`, `688`, `689`
     - 深圳 (`sz`)：`000`, `001`, `002`, `003`, `300`, `301`, `302`
     - 北京 (`bj`)：`920`（旧代码 `43`, `83`, `87`, `88` 已废弃，明确拒绝并提示迁移至 920）
   - 不符合沪深北 A 股股票代码段的输入在请求前以 `DUCKAKI_INVALID_ARGUMENT` 拒绝，零网络请求。
3. **日期区间限制**：
   - `start_date <= end_date`。
   - 单次日线查询自然日跨度不得超过 366 天；超过在请求前以 `DUCKAKI_LIMIT_EXCEEDED` 拒绝。
4. **宿主外部访问约束**：
   - 当 DuckDB 设置 `SET enable_external_access=false;` 时，所有发起网络访问的数据集入口在 bind 阶段及 init 阶段均直接以 `DUCKAKI_EXTERNAL_ACCESS_DISABLED` 拒绝，不发起任何 HTTP 请求。
   - `aki_datasets()` 作为纯本地静态目录，在任何网络禁运状态下保持 100% 可用。

## 异常体系与分类合同

| 错误代码 | 触发场景 | 宿主连接状态 |
|---|---|---|
| `DUCKAKI_INVALID_ARGUMENT` | 代码前缀/段错误、跨入口混用、废弃段、非法口径、日期倒置、缺失必填项 | 完全可用，零网络消耗 |
| `DUCKAKI_LIMIT_EXCEEDED` | 日期跨度超 366 天、单页正文超限、分页数超限 | 完全可用，零网络消耗 |
| `DUCKAKI_EXTERNAL_ACCESS_DISABLED` | 宿主配置禁止外部网络访问 | 完全可用，零网络消耗 |
| `DUCKAKI_SOURCE_ACCESS` | 网络超时、DNS 失败、HTTP 4xx/5xx、重定向 | 完全可用，宿主不崩溃 |
| `DUCKAKI_SOURCE_DATA` | 响应非合法 JSON、代码回显不匹配、列表分页 total 漂移、重复代码、未确认数据缺失标记 | 完全可用，整批失败保护 |
| `DUCKAKI_INTERNAL` | 回调内部脱敏 panic 兜底 | 完全可用，隔离保护 |

## 已知限制与使用建议

1. **复权口径语义**：复权价格由上游计算提供，扩展不自行推导。前复权价格会随未来除权除息事件推移发生漂移，如需持久复现请在拉取后物化至 Parquet 并保存 `fetched_at`。
2. **股票列表覆盖范围**：`aki_stock_list` 获取来源当前快照，包含退市及暂停交易标的，不指示当前交易状态。全量分页拉取需要一定时间，推荐通过 `CREATE TEMP TABLE ... AS SELECT` 一次性物化后反复使用。
3. **单位一致性**：股票成交量按来源“手”换算为股；金额保持来源金额口径。
