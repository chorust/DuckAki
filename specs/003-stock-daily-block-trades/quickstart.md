# Quickstart: 腾讯 A 股日线与个股大宗交易

以下命令在功能实现后，从仓库根目录执行。使用已初始化的 `extension-ci-tools` 子模块、项目 Rust 工具链、Python 与 `make`。联网验收使用与扩展产物匹配的官方 DuckDB CLI。 [构建前置](../../README.md#dev) · [SQL 合同](contracts/sql.md)

## 1. 离线回归与发布冒烟

```bash
make configure TARGET_DUCKDB_VERSION=v1.5.5
make test_offline TARGET_DUCKDB_VERSION=v1.5.5
make test_release_tools
```

对 `v1.5.4`、`v1.5.6`、`v2.0.0` 依次执行同样的 `configure` 和 `test_offline` 命令，每次设置对应的 `TARGET_DUCKDB_VERSION`。社区兼容路径可在另一个顺序运行中执行 `make configure test_offline DUCKDB_VERSION=v2.0.1`。这些命令应验证原有东方财富日线及列表，并用 loopback 夹具验证新入口，测试过程不依赖实盘数据。

回归证据覆盖 366／367 日、非法市场和来源、bind 零请求、执行前禁网复检、三种口径及错误复权键、无数据与错误分类、下载限额和取消。大宗交易另核查子段计数漂移、一天仍多页、同字段成交保留重数、超过一个输出向量时仍完整输出与分段失败零结果。 [来源合同](contracts/sources.md)

对已启用的组合，使用同一运行版本和平台执行 `make release TARGET_DUCKDB_VERSION=v1.5.5`，然后运行现有发布 CLI 冒烟。示例使用本机匹配的 `duckdb`。

```bash
duckaki_cli=$(command -v duckdb)
duckaki_runtime=$("$duckaki_cli" -list -noheader :memory: 'SELECT version();')
duckaki_platform=$("$duckaki_cli" -list -noheader :memory: 'PRAGMA platform;')
python3 scripts/release_tools.py smoke \
  --duckdb-version "$duckaki_runtime" \
  --platform "$duckaki_platform" \
  --cli-path "$duckaki_cli" \
  --extension-path build/release/extension/duckaki/duckaki.duckdb_extension \
  --output-verification verification.json
```

预期冒烟核对全部 `(dataset, source)`、已开放组合的禁网和无效参数错误、版本和平台。若 CLI 版本与示例构建不一致，使用其版本重新构建或选择与产物匹配的 CLI。

## 2. 腾讯日线直源验收

在能访问固定腾讯端点的环境中加载含腾讯入口的核验构建。使用普通发布件时，先运行 `LOAD './build/release/extension/duckaki/duckaki.duckdb_extension';`。核验构建可用 `make build_test_support` 生成，加载点为 `./build/test_support/duckaki.duckdb_extension`，不要设置 loopback 地址。运行 `duckdb -unsigned` 后，在同一会话执行以下查询。

```sql
SELECT 'none' AS requested, * FROM aki_stock_daily('sh600519', DATE '2024-06-18', DATE '2024-06-19', source='tencent', adjust='none')
UNION ALL
SELECT 'qfq' AS requested, * FROM aki_stock_daily('sh600519', DATE '2024-06-18', DATE '2024-06-19', source='tencent', adjust='qfq')
UNION ALL
SELECT 'hfq' AS requested, * FROM aki_stock_daily('sh600519', DATE '2024-06-18', DATE '2024-06-19', source='tencent', adjust='hfq')
ORDER BY requested, trade_date;

SELECT count(*) AS prelisting_rows
FROM aki_stock_daily('sh689009', DATE '2020-10-27', DATE '2020-10-28', source='tencent', adjust='qfq');
```

对照同一时间窗口捕获的响应。预期首个查询每种口径两行，标识、日期、价格与实际响应键匹配，且量额换算正确。第二个查询预期为 0。单独将 `sh688981` 的 2026-02-12 普通 `day` 响应交给复权请求的离线夹具，预期 `DUCKAKI_SOURCE_DATA`。按 [腾讯样本矩阵](research.md#r2-腾讯数据单位与取样)验证其余代码段、交易单位、历史换码、跨年窗口分段和除息时点。实际市场数据尤其是前复权可能变化，记录同次参考值与获取时间。

## 3. 大宗交易与日线关联

使用包含 `delivered-eastmoney-block-trades` 的 `make build_test_support` 核验产物加载并允许访问两个东方财富端点；普通默认构建目前未注册大宗交易入口。实测披露样本由 [两市对照](research.md#r4-大宗交易单位记录重数与零记录)给出。

```sql
CREATE TEMP TABLE block_sample AS
SELECT * FROM aki_stock_block_trades('sh688981', DATE '2026-12-11', DATE '2026-12-11', source='eastmoney');

CREATE TEMP TABLE daily_sample AS
SELECT * FROM aki_stock_daily('sh688981', DATE '2026-12-11', DATE '2026-12-11', source='eastmoney');

SELECT count(*) AS trade_count,
       count(d.trade_date) AS matched_daily_rows,
       count(*) FILTER (WHERE b.deal_price = 119.34 AND b.volume_shares = 18800) AS matching_trades
FROM block_sample b LEFT JOIN daily_sample d USING (symbol, trade_date);

SELECT count(*) AS sz_trades, sum(volume_shares) AS shares, sum(amount) AS cny
FROM aki_stock_block_trades('sz000001', DATE '2026-12-11', DATE '2026-12-11', source='eastmoney');

SELECT count(*) AS no_trades
FROM aki_stock_block_trades('sh601318', DATE '2026-11-13', DATE '2026-11-13', source='eastmoney');
```

预期上海四笔均关联到同日日线，示例价量至少匹配已确认的两笔，逐笔核对营业部和金额。深圳预期两笔，合计 1,378,600 股和 16,681,100 元。无成交查询的计数预期为零。使用测试夹具以较小页容量复现 `sh601318` 的 2026 年 11 月分段，核对完整叶段合计为五笔。若日线来源暂时拒绝访问，记录实查失败，保留关联验收待补证状态。 [分段实验](research.md#r3-东方财富大宗交易的日期市场与完整性)

## 4. 离线发现与来源禁用

```sql
SET enable_external_access=false;
SELECT dataset, function_name, source FROM aki_datasets() ORDER BY dataset, source;
```

当前默认构建的目录应恰含 `stock_daily/eastmoney`、`stock_daily/tencent`、`stock_list/eastmoney` 和 `stock_block_trades/eastmoney` 四行，并在 2 秒内返回。用 test-support 构建确认禁网时腾讯和大宗交易入口均在访问来源前报 `DUCKAKI_EXTERNAL_ACCESS_DISABLED`。记录离线回归结果、来源实查参数、UTC 获取时间、响应哈希、来源和交易所对照及每项资格结论。
