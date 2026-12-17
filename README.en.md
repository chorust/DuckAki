# DuckAki

[中文](README.md) | English

**AKShare, but in DuckDB.**

DuckAki is a native DuckDB C API extension written in pure Rust for querying Chinese A-share daily OHLCV market data and symbol lists via standard SQL table functions, joining them with local tables, and materializing results as DuckDB tables or Parquet files—without Python, AKShare, AKTools, or any background service.

[Features](#features) · [Install](#install) · [Usage](#usage) · [Dev](#dev) · [Docs](#docs) · [Limitations](#limitations)

## Features

- **Native extension** — Runs directly in DuckDB using Rust and the DuckDB C API.
- **Standard SQL table functions**: The default delivery includes `aki_datasets()`, `aki_stock_daily()` (fixed 12-column schema with `none` / `qfq` / `hfq` adjustments; Tencent is a qualified explicit source), `aki_stock_list()`, and `aki_stock_block_trades()` for Shanghai/Shenzhen A-share stocks.
- **Host safety boundaries**: Zero network requests during bind; `SET enable_external_access=false` blocks all networked functions (`aki_datasets()` remains available offline); access policy is re-checked at execution; callback panics and errors are isolated with explicit error codes (`DUCKAKI_*`).
- **Community extension and multi-version releases**: listed in the DuckDB community extension repository ([community-extensions#3992](https://github.com/duckdb/community-extensions/pull/3992)), so `INSTALL duckaki FROM community` installs the community-CI-signed build; [GitHub Releases](https://github.com/chorust/DuckAki/releases) additionally provides 16 prebuilt artifacts covering **DuckDB v1.5.4 / v1.5.5 / v1.5.6 / v2.0.0** × **Linux glibc x86_64 / ARM64, macOS Intel / Apple Silicon**.

> **Scope & validation**: The default delivery includes `aki_datasets()`, Eastmoney and explicitly selected Tencent daily bars, `aki_stock_list()`, and individual block trades for supported Shanghai/Shenzhen A-share stocks. Trade rows matched exchange disclosures. A raw `PREMIUM_RATIO: null` was confirmed in the same Eastmoney report for a REIT outside the function’s stock-code range; a complete report scan found no missing nullable values among 335,496 supported stock rows. Offline regressions cover null-to-SQL-NULL handling. ETF and index functions were removed from product scope because raw Eastmoney historical `f56/f57` field evidence could not be verified (see [research notes](specs/002-adjust-datasets-release/research.md)). See [Interface & Data Contract](docs/spec.md), [G2 Source Record](docs/validation/g2-source.md), and [Acceptance Report](docs/validation/acceptance.md).

## Install

Two installation paths: on DuckDB v1.5.6 / v2.0.1 the community repository is the simplest (signed by the DuckDB community CI, a single `INSTALL`); use a GitHub Release when you need Tencent daily bars or individual block trades (v0.3.0), or when your DuckDB is v1.5.4 / v1.5.5 / v2.0.0.

### Community extension

Community builds are produced and signed by the DuckDB community CI from a pinned source commit. They cover **DuckDB v1.5.6 (Variegata) / v2.0.1 (Cyanoptera)** × **Linux glibc x86_64 / ARM64, macOS Intel / Apple Silicon** and do not require `-unsigned` ([community listing](https://duckdb.org/community_extensions/extensions/duckaki)):

```sql
INSTALL duckaki FROM community;
LOAD duckaki;
SELECT * FROM aki_datasets();
```

`INSTALL` caches the extension in the local extension directory, so later sessions only need `LOAD duckaki;`. DuckDB does not autoinstall or autoload community extensions: calling the functions without `INSTALL` / `LOAD` fails with a missing-function error. After a new community build is published, pull it with `FORCE INSTALL duckaki FROM community;`.

The community build is currently pinned to source commit `811dd6d` (`extension_version` in `duckdb_extensions()` reports `811dd6d`) and contains only `aki_datasets()`, the Eastmoney `aki_stock_daily()`, and `aki_stock_list()`. Tencent daily bars and `aki_stock_block_trades()` (v0.3.0) are not in the community build yet.

### GitHub Release

Download the package matching your local DuckDB **version and platform** from [GitHub Releases](https://github.com/chorust/DuckAki/releases). DuckAki uses DuckDB's Unstable C API, so mismatched versions or platforms are rejected at load time. Check your environment first:

```sql
SELECT version();
PRAGMA platform;
```

Release filenames include version and platform suffixes and cannot be passed directly to `INSTALL` via a GitHub URL or ZIP archive. Download the `.duckdb_extension.gz` asset and decompress it to `duckaki.duckdb_extension`:

```bash
DUCKAKI_VERSION=v0.3.0
DUCKDB_VERSION=$(duckdb -list -noheader :memory: "SELECT version();")
PLATFORM=$(duckdb -list -noheader :memory: "PRAGMA platform;")
ASSET="duckaki-${DUCKAKI_VERSION}-duckdb-${DUCKDB_VERSION}-${PLATFORM}.duckdb_extension.gz"

curl -fsSLO "https://github.com/chorust/DuckAki/releases/download/${DUCKAKI_VERSION}/${ASSET}" &&
  gunzip -c "${ASSET}" > duckaki.duckdb_extension
```

GitHub Release artifacts are unsigned; only load extensions from trusted sources. Start the CLI with `-unsigned` (or set `allow_unsigned_extensions=true` in the Python API):

```bash
duckdb -unsigned
```

```sql
INSTALL './duckaki.duckdb_extension';  -- Use FORCE INSTALL if an older version is already installed
LOAD duckaki;
SELECT * FROM aki_datasets();
```

<details>
<summary>Optional: download ZIP and verify SHA256SUMS</summary>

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

If no prebuilt asset matches your DuckDB version or platform, build from source under [Dev](#dev). See [Release Guide](docs/releases.md) for the full release matrix and verification workflow.

## Usage

### List supported datasets offline

```sql
LOAD duckaki;
SELECT * FROM aki_datasets();
```

### Query A-share daily OHLCV and adjusted prices

`aki_stock_daily(symbol, start_date, end_date, source='eastmoney', adjust='none')` returns a fixed 12-column schema. `adjust` accepts `'none'` (default), `'qfq'` (forward-adjusted), or `'hfq'` (backward-adjusted):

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

### Tencent daily bars and individual block trades

Both arrived in v0.3.0. The community build is currently pinned to `811dd6d` and does not include them, so install from the [GitHub Release](#github-release) instead.

Tencent passed live-source qualification and is enabled as an explicit source in default builds. Individual block trades are also enabled by default. Their rows match exchange disclosures; a raw `PREMIUM_RATIO: null` was confirmed for a REIT from the same report, while a full historical scan found no missing nullable fields in supported stock rows. See the [source evidence](docs/validation/g2-source.md#additional-all-market-nullable-scans-2026-12-16).

Tencent uses the existing 12-column `aki_stock_daily` schema and requires explicit `source='tencent'`. `adjust` accepts `'none'`, `'qfq'`, or `'hfq'`:

```sql
SELECT symbol, trade_date, open, high, low, close, volume_shares, amount,
       currency, source, adjustment, fetched_at
FROM aki_stock_daily('sh600000', DATE '2024-01-01', DATE '2024-01-10',
                     source='tencent', adjust='none')
ORDER BY trade_date;
```

Tencent daily bars cover the configured Shanghai, Shenzhen, and Beijing A-share code segments. Prices are CNY per share, volume is in shares or depositary-receipt units, and amount is in CNY. For `sh689`, volume counts depositary receipts, not underlying shares.

Individual block trades use the Eastmoney source and query one Shanghai or Shenzhen A-share symbol over an inclusive date range:

```sql
SELECT *
FROM aki_stock_block_trades('sh600000', DATE '2024-01-01', DATE '2024-01-31',
                            source='eastmoney')
ORDER BY trade_date, symbol;
```

The fixed 11-column result is ordered as `symbol`, `trade_date`, `deal_price`, `volume_shares`, `amount`, `premium_ratio`, `buyer_branch`, `seller_branch`, `currency`, `source`, and `fetched_at`. Deal price is CNY/share, volume is shares, amount is CNY, and premium ratio is signed. Block trades are limited to Shanghai and Shenzhen A-shares; BSE and all other non-SH/SZ A-share instruments are excluded, including `sh689` depositary receipts, B-shares, and funds.

### Query the full A-share stock list

`aki_stock_list(source='eastmoney')` fetches a full-market snapshot (including delisted and suspended symbols). Because paginated fetching takes time, materialize it into a temporary table before running multiple queries:

```sql
CREATE TEMP TABLE stocks AS
SELECT * FROM aki_stock_list(source='eastmoney');

SELECT exchange, count(*) AS cnt
FROM stocks
GROUP BY exchange
ORDER BY exchange;
```

### Join with local tables and export to Parquet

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

More SQL examples (CTAS, JOIN, monthly aggregates, Parquet read/write) are in [docs/examples.sql](docs/examples.sql).

## Dev

Run these commands from the repository root. Building requires Rust, Python 3, and `make`.

```bash
git submodule update --init --recursive

# Set up the virtualenv and dependencies (defaults to TARGET_DUCKDB_VERSION=v1.5.5; includes pytz for TIMESTAMPTZ)
make configure

# Build release artifact (with DuckDB extension metadata)
make release

# Run offline regression suite (Rust unit tests + SQLLogicTest + Python boundary tests)
make test_offline
```

Set `TARGET_DUCKDB_VERSION` to build a release artifact for DuckDB `v1.5.4`, `v1.5.6`, or `v2.0.0`. To reproduce the DuckDB `v2.0.1` community build with the stable `v1.5.6` C API, set `DUCKDB_VERSION` as shown below.

```bash
export DUCKDB_VERSION=v2.0.1
make configure
make release
make test_offline
```

Load the local build directly in DuckDB CLI:

```bash
duckdb -unsigned -c "LOAD './build/release/extension/duckaki/duckaki.duckdb_extension'; SELECT * FROM aki_datasets();"
```

## Docs

| Document | Description |
|---|---|
| [Interface & Data Contract](docs/spec.md) | SQL signatures, 12-column schema, parameter validation, error codes, and limitations |
| [Release Guide](docs/releases.md) | Version/platform matrix, verification, and release workflow |
| [Technical Path](docs/technical-path.md) | C API bindings, bounded HTTP, test isolation, and release requirements |
| [SQL Examples](docs/examples.sql) | CTAS, JOIN, monthly aggregates, and Parquet read/write examples |
| [Feature Spec 001](specs/001-financial-data-access/spec.md) | Functional requirements, error taxonomy, and success criteria |
| [Feature Spec 002](specs/002-adjust-datasets-release/spec.md) | Adjustments, stock list, and multi-version release spec |
| [Acceptance Report](docs/validation/acceptance.md) | Multi-version offline regression and CLI smoke verification records |
| [G1 Host Safety Report](docs/validation/g1-engine.md) | Host safety boundaries, zero-network bind, cancellation, and interrupt evidence |
| [G2 Source Verification](docs/validation/g2-source.md) | Eastmoney HTTPS source verification and parameter evidence |
| [G3 Live Smoke](docs/validation/live-smoke.md) | Full-year 2024 (242 trading days) materialization, join, and aggregation evidence |
| [Distribution & Licensing](docs/validation/distribution.md) | Distribution checklist, upstream code attribution, and data ownership |

## Limitations

- **Symbols & source**: Networked functions require an explicit source. Daily bars support `source='eastmoney'`; Tencent daily bars with `source='tencent'` require their source qualification to pass and the build to enable them. Daily bars cover the configured Shanghai, Shenzhen, and Beijing A-share segments (`sh` 600/601/603/605/688/689, `sz` 000/001/002/003/300/301/302, `bj` 920; legacy BSE prefixes `43/83/87/88` are rejected before any request). `aki_stock_list` supports Eastmoney only. Individual block trades require `source='eastmoney'` and are limited to Shanghai and Shenzhen A-shares; BSE and all other non-SH/SZ A-share instruments are excluded, including `sh689` depositary receipts, B-shares, and funds.
- **Date range**: Daily bars and block trades accept inclusive ranges of at most 366 calendar days. A single day is valid; longer ranges fail before a request with `DUCKAKI_LIMIT_EXCEEDED`.
- **Daily-bar units & adjustments**: Prices are CNY/share and amounts are CNY. Tencent `sh688` and `sh689` raw volume is already expressed in shares or depositary-receipt units; other supported codes are converted from upstream lots (手) × 100. For `sh689`, the volume is a count of depositary receipts, not underlying shares, and price is CNY per receipt. Forward-adjusted (`qfq`) prices are computed upstream and may drift after future corporate actions; materialize to Parquet with `fetched_at` when reproducibility is required.
- **Block-trade fields**: Deal price is CNY/share, volume is shares, and amount is CNY. `premium_ratio` is a signed fraction: `0.01` means a 1% premium and negative values indicate a discount. If the source explicitly omits premium ratio or buyer/seller branch names, those fields remain `NULL`; identical disclosed values on separate trades are not deduplicated.
- **Failures & completeness**: A source-confirmed empty interval returns zero rows with the result schema intact. Access failures, invalid or missing required data, incomplete coverage, or contradictory pagination/split counts fail the entire batch without partial rows; the function does not switch sources automatically. Each block-trade scan is limited to 30 seconds, 63 logical requests, and 4,096 rows; exceeding a limit fails the query.
- **External access control**: When `SET enable_external_access=false` is enabled in DuckDB, networked functions fail in bind/init with `DUCKAKI_EXTERNAL_ACCESS_DISABLED`.
- **License & data ownership**: Code is licensed under [Apache-2.0](LICENSE). Market data is requested directly from the upstream source by the user; extension artifacts contain no market data.

