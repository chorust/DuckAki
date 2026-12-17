# DuckAki

中文 | [English](README.en.md)

**AKShare, but in DuckDB.**

DuckAki 是一个纯 Rust 编写的 DuckDB 原生 C API 扩展，支持在 DuckDB 中通过标准 SQL 表函数直接获取 A 股行情与代码列表，并与本地表关联或物化为 DuckDB 表与 Parquet 文件，无需 Python、AKShare、AKTools 或后台服务。

[Features](#features) · [Install](#install) · [Usage](#usage) · [Dev](#dev) · [Docs](#docs) · [Limitations](#limitations)

## Features

- **原生扩展**：使用 Rust 和 DuckDB C API 实现，直接在 DuckDB 中运行。
- **标准 SQL 表函数**：默认交付 `aki_datasets()`、`aki_stock_daily()`（12 列固定结构，支持 `none` / `qfq` / `hfq` 复权；腾讯是已核验的显式来源）、`aki_stock_list()` 与 `aki_stock_block_trades()`。
- **宿主安全边界**：Bind 阶段零网络请求；`SET enable_external_access=false` 会阻断所有联网函数（`aki_datasets()` 保持离线可用）；执行阶段复检访问策略，回调 panic 与错误隔离，返回明确错误码（`DUCKAKI_*`）。
- **社区扩展目录与多版本发布**：已收录进 DuckDB 社区扩展仓库（[community-extensions#3992](https://github.com/duckdb/community-extensions/pull/3992)），`INSTALL duckaki FROM community` 即可安装社区 CI 签名构建；[GitHub Releases](https://github.com/chorust/DuckAki/releases) 另提供 **DuckDB v1.5.4 / v1.5.5 / v1.5.6 / v2.0.0** × **Linux glibc x86_64 / ARM64、macOS Intel / Apple Silicon** 共 16 组预编译产物。

> **范围与验证说明**：默认交付包含 `aki_datasets()`、东方财富与腾讯日线、`aki_stock_list()` 和沪深 A 股大宗交易。大宗交易逐笔已与交易所披露对照；Eastmoney 同一报表中的 `PREMIUM_RATIO` 原始 JSON `null` 已核实。该缺失样本属于 REIT，不属于函数支持的股票代码段；全历史扫描中 335,496 条受支持股票记录没有可空字段缺失值。解析器对 `null` 的处理通过离线回归。ETF 与指数功能已移出产品范围（Eastmoney 历史 `f56/f57` 原始字段证据未核验，详见[研究笔记](specs/002-adjust-datasets-release/research.md)）。完整接口契约见[接口与数据合同](docs/spec.md)，验证记录见[验收报告](docs/validation/acceptance.md)与[G2 来源记录](docs/validation/g2-source.md)。

## Install

两种安装方式：DuckDB v1.5.6 / v2.0.1 上用社区扩展仓库最简单（社区 CI 签名构建，一条 `INSTALL`）；需要腾讯日线、个股大宗交易（v0.3.0），或本机 DuckDB 为 v1.5.4 / v1.5.5 / v2.0.0 时，改用 GitHub Release。

### Community extension

社区构建由 DuckDB 社区 CI 从固定源码提交构建并签名，覆盖 **DuckDB v1.5.6（Variegata）/ v2.0.1（Cyanoptera）** × **Linux glibc x86_64 / ARM64、macOS Intel / Apple Silicon**，不需要 `-unsigned`（[社区目录页面](https://duckdb.org/community_extensions/extensions/duckaki)）：

```sql
INSTALL duckaki FROM community;
LOAD duckaki;
SELECT * FROM aki_datasets();
```

`INSTALL` 的结果缓存在本机扩展目录，后续会话只需 `LOAD duckaki;`。DuckDB 不会自动安装或加载社区扩展，跳过 `INSTALL` / `LOAD` 直接调用会报函数不存在。社区构建更新后，用 `FORCE INSTALL duckaki FROM community;` 重新拉取。

社区构建当前固定在源码提交 `811dd6d`（`duckdb_extensions()` 的 `extension_version` 显示为 `811dd6d`），只包含 `aki_datasets()`、东方财富 `aki_stock_daily()` 和 `aki_stock_list()`；腾讯日线与 `aki_stock_block_trades()`（v0.3.0）尚未进入社区构建。

### GitHub Release

从 [GitHub Releases](https://github.com/chorust/DuckAki/releases) 下载与本机 DuckDB **版本和平台完全匹配**的扩展包。DuckAki 使用 DuckDB Unstable C API，版本或平台不匹配时会被 DuckDB 拒绝加载。先确认本机环境：

```sql
SELECT version();
PRAGMA platform;
```

Release 资产文件名带有版本和平台后缀，不能直接把 GitHub URL 或 ZIP 传给 `INSTALL`；请先下载 `.duckdb_extension.gz` 并解压为标准文件名 `duckaki.duckdb_extension`：

```bash
DUCKAKI_VERSION=v0.3.0
DUCKDB_VERSION=$(duckdb -list -noheader :memory: "SELECT version();")
PLATFORM=$(duckdb -list -noheader :memory: "PRAGMA platform;")
ASSET="duckaki-${DUCKAKI_VERSION}-duckdb-${DUCKDB_VERSION}-${PLATFORM}.duckdb_extension.gz"

curl -fsSLO "https://github.com/chorust/DuckAki/releases/download/${DUCKAKI_VERSION}/${ASSET}" &&
  gunzip -c "${ASSET}" > duckaki.duckdb_extension
```

GitHub Release 产物未签名，请只加载可信来源。CLI 需使用 `-unsigned` 启动（Python API 可设置 `allow_unsigned_extensions=true`）：

```bash
duckdb -unsigned
```

```sql
INSTALL './duckaki.duckdb_extension';  -- 本机已装过旧版时改用 FORCE INSTALL
LOAD duckaki;
SELECT * FROM aki_datasets();
```

<details>
<summary>可选：下载 ZIP 并校验 SHA256SUMS</summary>

```bash
DUCKAKI_VERSION=v0.3.0
DUCKDB_VERSION=$(duckdb -list -noheader :memory: "SELECT version();")
PLATFORM=$(duckdb -list -noheader :memory: "PRAGMA platform;")
ZIP="duckaki-${DUCKAKI_VERSION}-duckdb-${DUCKDB_VERSION}-${PLATFORM}.zip"
BASE="https://github.com/chorust/DuckAki/releases/download/${DUCKAKI_VERSION}"

curl -fsSLO "${BASE}/${ZIP}" &&
curl -fsSLO "${BASE}/SHA256SUMS" &&
if command -v sha256sum >/dev/null 2>&1; then
  grep -F "  ${ZIP}" SHA256SUMS | sha256sum --check -
else
  grep -F "  ${ZIP}" SHA256SUMS | shasum -a 256 --check
fi &&
unzip -p "${ZIP}" duckaki.duckdb_extension > duckaki.duckdb_extension
```

</details>

无匹配版本或平台资产时，可按 [Dev](#dev) 从源码构建。完整发布矩阵与校验说明见 [Release 指南](docs/releases.md)。

## Usage

### 离线查看支持的数据集

```sql
LOAD duckaki;
SELECT * FROM aki_datasets();
```

### 查询 A 股日线与复权数据

`aki_stock_daily(symbol, start_date, end_date, source='eastmoney', adjust='none')` 返回 12 列固定结构，`adjust` 支持 `'none'`（默认）、`'qfq'`（前复权）、`'hfq'`（后复权）：

```sql
SELECT
    symbol,
    trade_date,
    open,
    high,
    low,
    close,
    volume_shares,
    amount,
    currency,
    source,
    adjustment,
    fetched_at
FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney', adjust='qfq')
ORDER BY trade_date ASC;
```

### 腾讯日线与个股大宗交易

两者在 v0.3.0 引入；社区构建当前固定在 `811dd6d`，不含这两个函数，需要从 [GitHub Release](#github-release) 安装。

腾讯日线与个股大宗交易均已通过来源核验并由默认构建开放。个股大宗交易逐笔记录已与交易所披露对照；同一报表的 `PREMIUM_RATIO: null` 已在 REIT 样本上核实，全历史扫描中受支持股票未观察到可空字段缺失值，详见 [G2 来源记录](docs/validation/g2-source.md#additional-all-market-nullable-scans-2026-12-16)。

腾讯日线沿用 `aki_stock_daily` 的 12 列结构，必须显式选择 `source='tencent'`，并可指定 `adjust='none'|'qfq'|'hfq'`：

```sql
SELECT symbol, trade_date, open, high, low, close, volume_shares, amount,
       currency, source, adjustment, fetched_at
FROM aki_stock_daily('sh600000', DATE '2024-01-01', DATE '2024-01-10',
                     source='tencent', adjust='none')
ORDER BY trade_date;
```

腾讯日线支持已配置的沪深北 A 股代码段，价格为人民币元/股、成交量为股或存托凭证份数、成交额为人民币元。`sh689` 是存托凭证，成交量表示凭证份数而非底层股票股数。

个股大宗交易使用东方财富来源，按沪深 A 股代码与闭区间日期逐笔查询：

```sql
SELECT *
FROM aki_stock_block_trades('sh600000', DATE '2024-01-01', DATE '2024-01-31',
                            source='eastmoney')
ORDER BY trade_date, symbol;
```

结果固定 11 列，依次为 `symbol`, `trade_date`, `deal_price`, `volume_shares`, `amount`, `premium_ratio`, `buyer_branch`, `seller_branch`, `currency`, `source`, `fetched_at`。成交价为人民币元/股、成交量为股、成交额为人民币元，折溢价为有符号比例。大宗交易只支持沪深 A 股，不包括北交所、`sh689` 存托凭证、B 股、基金或其他非沪深 A 股证券。

### 查询 A 股全市场代码列表

`aki_stock_list(source='eastmoney')` 拉取全市场快照（含退市与停牌标的）。全量分页拉取耗时较长，建议先物化为临时表复用：

```sql
CREATE TEMP TABLE stocks AS
SELECT * FROM aki_stock_list(source='eastmoney');

SELECT exchange, count(*) AS cnt
FROM stocks
GROUP BY exchange
ORDER BY exchange;
```

### 与本地表关联并导出 Parquet

```sql
CREATE TEMP TABLE watchlist (symbol VARCHAR, target_price DOUBLE);
INSERT INTO watchlist VALUES ('sz000001', 10.0);

SELECT
    w.symbol,
    d.trade_date,
    d.close,
    w.target_price,
    round(w.target_price - d.close, 2) AS price_gap
FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney') d
JOIN watchlist w ON d.symbol = w.symbol;

CREATE TABLE stock_archive AS
SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney');

COPY stock_archive TO 'stock_archive.parquet' (FORMAT PARQUET);
```

更多 SQL 示例（CTAS、JOIN、月度统计、Parquet 读写）见 [docs/examples.sql](docs/examples.sql)。

## Dev

在仓库根目录运行以下命令。构建需要 Rust、Python 3 和 `make`。

```bash
git submodule update --init --recursive

# 配置虚拟环境与依赖（默认 TARGET_DUCKDB_VERSION=v1.5.5，含 Python TIMESTAMPTZ 所需的 pytz）
make configure

# 编译 release 产物（附带 DuckDB extension metadata）
make release

# 运行离线回归测试（Rust 单测 + SQLLogicTest + Python 集成边界测试）
make test_offline
```

构建 DuckDB `v1.5.4`、`v1.5.6` 或 `v2.0.0` 对应的发行产物时，设置 `TARGET_DUCKDB_VERSION`。要复现 DuckDB `v2.0.1` 的社区构建，在下列命令中设置 `DUCKDB_VERSION`，使用 `v1.5.6` 稳定 C API。

```bash
export DUCKDB_VERSION=v2.0.1
make configure
make release
make test_offline
```

本地直接加载构建产物：

```bash
duckdb -unsigned -c "LOAD './build/release/extension/duckaki/duckaki.duckdb_extension'; SELECT * FROM aki_datasets();"
```

## Docs

| 文档 | 内容 |
|---|---|
| [接口与数据合同](docs/spec.md) | SQL 签名、12 列定义、参数校验、错误码与已知限制 |
| [Release 指南](docs/releases.md) | 多版本/多平台矩阵、下载校验与发布流程 |
| [技术路径](docs/technical-path.md) | C API 绑定、有界 HTTP、测试隔离与发布要求 |
| [SQL 完整示例](docs/examples.sql) | CTAS、JOIN、月度统计与 Parquet 读写示例 |
| [Feature Spec 001](specs/001-financial-data-access/spec.md) | 需求规格、错误分类与成功标准 |
| [Feature Spec 002](specs/002-adjust-datasets-release/spec.md) | 复权口径、股票列表与多版本发布规格 |
| [验收报告](docs/validation/acceptance.md) | 多版本离线回归与 CLI 冒烟验证记录 |
| [G1 宿主安全报告](docs/validation/g1-engine.md) | 宿主安全边界、零网络 Bind、取消与中断证据 |
| [G2 真实来源核验](docs/validation/g2-source.md) | 东方财富 HTTPS 来源核验证据与参数依据 |
| [G3 端到端冒烟](docs/validation/live-smoke.md) | 2024 全年 242 交易日物化、关联与聚合验收证据 |
| [发布与许可清单](docs/validation/distribution.md) | 分发检查清单、上游代码与数据归属说明 |

## Limitations

- **标的与来源**：联网函数必须显式指定来源。日线支持 `source='eastmoney'`；腾讯日线 `source='tencent'` 仅在该来源核验通过并由构建开放后可用。日线支持沪深北 A 股代码段（`sh` 600/601/603/605/688/689、`sz` 000/001/002/003/300/301/302、`bj` 920；北交所旧段 `43/83/87/88` 在请求前拒绝）。`aki_stock_list` 仅支持东方财富。个股大宗交易要求 `source='eastmoney'`，仅支持沪深 A 股；排除北交所及其他非沪深 A 股证券，包括 `sh689` 存托凭证、B 股和基金。
- **日期上限**：日线与大宗交易的日期区间均为首尾包含，最多 366 个自然日；单日查询有效，超限在请求前返回 `DUCKAKI_LIMIT_EXCEEDED`。
- **日线单位与复权**：价格为人民币元/股，成交额为人民币元。腾讯 `sh688`、`sh689` 原始成交量已是股数或存托凭证份数；其他支持代码按来源“手”× 100 转为股。`sh689` 的数量是存托凭证份数，不是底层股票股数，价格为人民币元/份。前复权价格由上游计算，会随未来除权除息事件漂移；如需稳定复现请物化为 Parquet 并保留 `fetched_at`。
- **大宗交易字段**：成交价为人民币元/股、成交量为股、成交额为人民币元；`premium_ratio` 是有符号比例，`0.01` 表示溢价 1%，负值表示折价。来源明确未披露时，折溢价和买卖营业部字段保留为 `NULL`；不以去重方式合并相同披露值的多笔成交。
- **失败与完整性**：来源确认有效区间无记录时返回保留结构的零行结果。来源访问失败、必要字段无效或缺失、覆盖不完整或分页/分段计数矛盾时，整批失败，不返回部分结果；不会自动切换来源。大宗交易每次扫描受 30 秒、63 次逻辑请求和 4,096 条记录上限约束，超限返回错误。
- **外部访问控制**：在 DuckDB 中设置 `SET enable_external_access=false` 时，联网函数在 bind/init 阶段直接返回 `DUCKAKI_EXTERNAL_ACCESS_DISABLED`。
- **开源许可与数据归属**：代码采用 [Apache-2.0](LICENSE) 许可。行情数据由用户端直接向数据源请求，扩展产物本身不包含任何行情数据。

