# DuckAki v0.2.0 Acceptance Status

## Overall result

The current product supports dataset discovery, stock daily, and stock list. Offline regression results are recorded for macOS arm64 with DuckDB v1.5.4, v1.5.5, v1.5.6, and v2.0.0. The user withdrew ETF/index scope because historical Eastmoney `f56/f57` raw field evidence was unavailable; no source mapping was verified and this was not a G2 pass. See [research notes](../../specs/002-adjust-datasets-release/research.md) and the [G2 record](g2-source.md). The configured 16-target release matrix is not a record of 16 completed builds.

## Quality gates

| Gate | Status | Evidence and limits |
|---|---|---|
| **G1 — host safety** | **PASS, offline** | `make test_offline` on four DuckDB versions; callback panic injection returns sanitized `DUCKAKI_INTERNAL`, and the same connection remains usable. External-access denial covers the network-backed public functions and makes zero fixture-server requests. |
| **G2 — source data** | **PARTIAL** | Historical stock adjustment and stock-list observations are recorded in [research.md](../../specs/002-adjust-datasets-release/research.md); raw responses were not retained. Historical SSE/Eastmoney research remains linked there, but Eastmoney historical `f56/f57` evidence for the withdrawn ETF/index scope was unavailable. No field mapping was verified and no G2 pass is claimed for that scope. |
| **G3 — analytics workflow** | **PASS for the existing offline workflow** | SQL regression covers discovery, daily queries, JOIN, CTAS, Parquet export and offline reread. Historical live workflow evidence remains in [`live-smoke.md`](live-smoke.md); no new Eastmoney full-year run was performed for this feature. |
| **G4 — release path** | **PARTIAL** | 13 release-tool tests pass; the 16 official CLI archives match their configured SHA256 values and each contains a `duckdb` executable. The v2.0.0 macOS arm64 official CLI passed local install/load smoke and rejected the extension under v1.5.5. The other 15 platform/version builds and a GitHub Actions release run were not performed. |

## Offline regression matrix

Each row below records a local macOS arm64 offline regression run using the matching DuckDB Python package. The current product scope is dataset discovery, stock daily, and stock list; the row counts are historical run records.

| DuckDB | Rust unit tests | SQLLogicTest files | Integration tests | Result |
|---|---:|---:|---:|---|
| v1.5.4 | 18 | 4 | 47 | PASS |
| v1.5.5 | 18 | 4 | 47 | PASS |
| v1.5.6 | 18 | 4 | 47 | PASS |
| v2.0.0 | 18 | 4 | 47 | PASS |

The integration suite includes the 2,100-row stock-list case, all-entry external-access denial, invalid-argument zero-request checks, panic sanitization, and same-connection recovery. Fixtures are synthetic and do not serve as market-data evidence.

The rebuilt default v2.0.0 release artifact passed the official CLI smoke after the scope removal. It registered exactly `stock_daily` and `stock_list`; both network functions rejected execution when `enable_external_access=false`. Verification is recorded in [release-check.md](release-check.md).

## Feature requirements

| Requirement | Evidence | Status |
|---|---|---|
| Stock daily adjustment selection (`none`, `qfq`, `hfq`) | `TestUserStory3Adjustments`; URL/parser fixture checks | Implemented; offline verified |
| Adjustment fixture volume/amount invariance and finite negative prices | `TestUserStory3Adjustments` | Synthetic fixture behavior verified; source observations are historical research only |
| A-share symbol ranges and deprecated-code rejection | `test/sql/stock_daily.test`, `test_sql.py` | Offline verified |
| Multi-page stock list, total consistency, filtering and name preservation | `TestUserStory4StockList` | Synthetic fixture behavior verified; historical live sample is in research notes |
| Stock list output across a DuckDB vector boundary | 2,100-row integration case | Offline verified |
| Capability discovery | `test/sql/datasets.test`; release smoke | Current product lists stock daily and stock list alongside the offline capability directory |
| V1/V2 panic sanitization and host recovery | Panic injection integration test on all four versions | Offline verified |

## Release target scope

`release/runtimes.json` defines 4 DuckDB versions × 4 platforms. This work verified the official CLI archive hashes and archive contents for all 16 entries. Offline code regressions ran only on macOS arm64. The official CLI smoke and cross-version refusal drill ran for the DuckDB v2.0.0 macOS arm64 artifact; no public release was published.
