# DuckAki

中文 | [English](README.en.md)

**AKShare, but in DuckDB.**

DuckAki 是一个纯 Rust 编写的 DuckDB 原生 C API 扩展，支持在 DuckDB 中通过标准 SQL 表函数直接获取 A 股行情与代码列表，并与本地表关联或物化为 DuckDB 表与 Parquet 文件，无需 Python、AKShare、AKTools 或后台服务。

[Features](#features) · [Install](#install) · [Usage](#usage) · [Dev](#dev) · [Docs](#docs) · [Limitations](#limitations)

## Features

- **原生扩展**：使用 Rust 和 DuckDB C API 实现，直接在 DuckDB 中运行。
- **标准 SQL 表函数**：提供 `aki_datasets()`、`aki_stock_daily()`（12 列固定结构，支持 `none` / `qfq` / `hfq` 复权）与 `aki_stock_list()`。
- **宿主安全边界**：Bind 阶段零网络请求；`SET enable_external_access=false` 会阻断所有联网函数（`aki_datasets()` 保持离线可用）；执行阶段复检访问策略，回调 panic 与错误隔离，返回明确错误码（`DUCKAKI_*`）。
- **多版本与多平台发布**：[GitHub Releases](https://github.com/chorust/DuckAki/releases) 提供 **DuckDB v1.5.4 / v1.5.5 / v1.5.6 / v2.0.0** × **Linux glibc x86_64 / ARM64、macOS Intel / Apple Silicon** 共 16 组预编译产物。

> **范围与验证说明**：当前仅注册 `aki_datasets()`、`aki_stock_daily()`、`aki_stock_list()`。ETF 与指数功能已移出产品范围（Eastmoney 历史 `f56/f57` 原始字段证据未核验，详见[研究笔记](specs/002-adjust-datasets-release/research.md)）。完整接口契约见[接口与数据合同](docs/spec.md)，验证记录见[验收报告](docs/validation/acceptance.md)。

## Install

### GitHub Release

从 [GitHub Releases](https://github.com/chorust/DuckAki/releases) 下载与本机 DuckDB **版本和平台完全匹配**的扩展包。DuckAki 使用 DuckDB Unstable C API，版本或平台不匹配时会被 DuckDB 拒绝加载。先确认本机环境：

```sql
SELECT version();
PRAGMA platform;
```

Release 资产文件名带有版本和平台后缀，不能直接把 GitHub URL 或 ZIP 传给 `INSTALL`；请先下载 `.duckdb_extension.gz` 并解压为标准文件名 `duckaki.duckdb_extension`：

```bash
DUCKAKI_VERSION=v0.2.0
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
DUCKAKI_VERSION=v0.2.0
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

- **标的与来源**：联网函数必须显式指定 `source='eastmoney'`。股票代码须为 2 位小写市场前缀 + 6 位数字（`sh` 600/601/603/605/688/689、`sz` 000/001/002/003/300/301/302、`bj` 920；北交所旧段 `43/83/87/88` 在请求前拒绝）。
- **日期上限**：`aki_stock_daily` 单次查询最多 366 个自然日，超限返回 `DUCKAKI_LIMIT_EXCEEDED`。
- **单位与复权**：股票成交量按来源“手”× 100 输出为股；前复权价格由上游计算，会随未来除权除息事件漂移，如需稳定复现请物化为 Parquet 并保留 `fetched_at`。
- **外部访问控制**：在 DuckDB 中设置 `SET enable_external_access=false` 时，联网函数在 bind/init 阶段直接返回 `DUCKAKI_EXTERNAL_ACCESS_DISABLED`。
- **开源许可与数据归属**：代码采用 [Apache-2.0](LICENSE) 许可。行情数据由用户端直接向数据源请求，扩展产物本身不包含任何行情数据。
