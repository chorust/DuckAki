# DuckAki v0.2.0 Acceptance Status

## Overall result

The current product supports dataset discovery, stock daily, stock list, and qualified Shanghai/Shenzhen A-share block trades. Offline regressions cover DuckDB v1.5.4, v1.5.5, v1.5.6, and v2.0.0 on macOS arm64. The user withdrew ETF/index scope because historical Eastmoney `f56/f57` raw field evidence was unavailable; no source mapping was verified and this was not a G2 pass. See [research notes](../../specs/002-adjust-datasets-release/research.md) and the [G2 record](g2-source.md). The configured 16-target release matrix is not a record of 16 completed builds.

## Quality gates

| Gate | Status | Evidence and limits |
|---|---|---|
| **G1 — host safety** | **PASS, offline** | `make test_offline` on four DuckDB versions; callback panic injection returns sanitized `DUCKAKI_INTERNAL`, and the same connection remains usable. External-access denial covers the network-backed public functions and makes zero fixture-server requests. |
| **G2 — source data** | **PARTIAL** | Historical stock adjustment and stock-list observations are recorded in [research.md](../../specs/002-adjust-datasets-release/research.md); raw responses were not retained. Historical SSE/Eastmoney research remains linked there, but Eastmoney historical `f56/f57` evidence for the withdrawn ETF/index scope was unavailable. No field mapping was verified and no G2 pass is claimed for that scope. |
| **G3 — analytics workflow** | **PASS for the existing offline workflow** | SQL regression covers discovery, daily queries, JOIN, CTAS, Parquet export and offline reread. Historical live workflow evidence remains in [`live-smoke.md`](live-smoke.md); no new Eastmoney full-year run was performed for this feature. |
| **G4 — release path** | **PARTIAL** | The 16 official CLI archives match their configured SHA256 values. Four Linux ARM64 default artifacts passed matching official CLI smoke; the DuckDB v2.0.0 macOS ARM64 smoke and cross-version refusal drill also passed. Eleven other version/platform builds and a GitHub Actions release run were not performed; no public release was published. |

## Offline regression matrix

Each row below records a local macOS arm64 offline regression run using the matching DuckDB Python package. The current product scope is dataset discovery, stock daily, stock list, and block trades; the row counts are historical run records.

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
| Capability discovery | `test/sql/datasets.test`; release smoke | Current default lists Eastmoney/Tencent stock daily, Eastmoney stock list, and Eastmoney block trades |
| V1/V2 panic sanitization and host recovery | Panic injection integration test on all four versions | Offline verified |

## Feature 003 verification (2026-12-16, Linux arm64)

### Offline regressions

All runs used the matching DuckDB Python package and the `test-support` extension. Each passed 43 Rust unit tests, all 5 SQLLogicTest files, and all 68 integration tests.

| Host | Configure and test command | Result |
|---|---|---|
| DuckDB v1.5.4 | `make configure test_offline TARGET_DUCKDB_VERSION=v1.5.4` | PASS |
| DuckDB v1.5.5 | `make test_offline TARGET_DUCKDB_VERSION=v1.5.5` | PASS |
| DuckDB v1.5.6 | `make configure test_offline TARGET_DUCKDB_VERSION=v1.5.6` | PASS |
| DuckDB v2.0.0 | `make configure test_offline TARGET_DUCKDB_VERSION=v2.0.0` | PASS |
| DuckDB v2.0.1 community path | `make configure test_offline DUCKDB_VERSION=v2.0.1` | PASS; built with the v1.5.6 stable C API |

`make test_release_tools` passed all 18 tests. The regression scenarios cover explicit source binding, 366/367-day bounds, all-or-nothing failures, cancellation, 63 logical block-trade requests, 4,096 output rows, response limits, invalid or unknown empty markers, duplicate transactions, and offline catalog access.

### Release feature combinations

In an isolated `ovnfs` checkout, both default feature switches were varied in the root and v1.5.5 release manifests. All four v1.5.5 `linux_arm64` CLI smokes passed. Each smoke matched the CLI binary SHA-256 and verified the registered catalog, external-access denial, and invalid-argument gates.

| Tencent daily | Eastmoney block trades | Registered catalog rows | Smoke |
|---|---|---:|---|
| Disabled | Disabled | 2 | PASS |
| Enabled | Disabled | 3 | PASS |
| Disabled | Enabled | 3 | PASS |
| Enabled | Enabled | 4 | PASS |

### Default Linux ARM64 release smokes

Each current-default artifact registers four combinations: Eastmoney daily, Tencent daily, Eastmoney stock list, and Eastmoney block trades. All seven release smoke gates passed: pinned CLI binary hash, CLI version/platform, extension version, local install/load, registered datasets, external-access denial, and invalid arguments. Extension version: `811dd6d`.

| DuckDB | CLI binary SHA-256 | Extension SHA-256 | Smoke |
|---|---|---|---|
| v1.5.4 | `513b573b5ad3a94ad2c0668b1ccefb5f281b6f7aa2a5e2ff057825473848e69a` | `773ce4328bda086c3675a39c46d383aebef59bda9a5b5e8f1df697eac18911dd` | PASS |
| v1.5.5 | `9882c99a9804407de82c0edb1816d7667733d37d771a98eb23ad5f6a8d37acb1` | `dee8a47edb235d3622acc95569b3fe574f7e25eb346ba8a4bd7d0b0e87ff4d17` | PASS |
| v1.5.6 | `c0ac0b79e243ee312b3af29c34ac0b94e518aa44c4345036d5d96c1c042c9d48` | `b584b817b33825e331b4023c2719f85297b118698f38a1790eabd28ded664c01` | PASS |
| v2.0.0 | `f4c681bcf41a5c43dcf9a354703fe5bded9e2265282d1915d6d99637cd1e1f29` | `41cd9d0100026613c3fc3c26c8235d803d643b0b9a4895c099e405bb94dadcfd` | PASS |


The pinned v2.0.0 Linux ARM64 CLI archive SHA-256 is `859e1875d2a9515fbb4bf8871061437a14af82320da68c753f094c4b776348fe`; its extracted binary matched `f4c681bcf41a5c43dcf9a354703fe5bded9e2265282d1915d6d99637cd1e1f29`. The current-default v2.0.0 artifact registers all four combinations and passed the gates listed above. The root manifest and all four versioned release manifests now include `delivered-eastmoney-block-trades` in `default`.

Normal v1.5.5 and v2.0.0 release artifacts, built without `test-support`, returned one Tencent daily row and two block-trade rows while `DUCKAKI_TEST_TENCENT_ENDPOINT` and `DUCKAKI_TEST_BLOCK_TRADE_ENDPOINT` pointed to `http://127.0.0.1:1`. This confirms these production binaries ignored those test overrides. Eastmoney daily/list test endpoint resolvers are likewise compiled only under `test-support`; a supplemental v1 Eastmoney daily live request ended with a TLS peer-close `DUCKAKI_SOURCE_ACCESS`, so that query did not verify a returned daily row.

### Live-source status

Tencent passed its six code-segment, three-adjustment, pre-listing, code-transition, and 366-day coverage qualification; it is enabled by default. Evidence and response hashes: [G2 source record](g2-source.md#feature-003-live-source-qualification-2026-12-16).

Eastmoney block-trade rows matched Shanghai and Shenzhen disclosures, including duplicate trades, the verified empty response, and the 144-record split-window sample. A complete 339,348-row historical report scan found three `PREMIUM_RATIO: null` rows, all for unsupported infrastructure REITs; 335,496 supported-stock rows had no absent, null, empty/whitespace, `-`, or `--` value in any nullable field. Offline fixtures verify JSON `null` maps to SQL `NULL` and unknown empty markers fail. T023 passed under the agreed provider-field qualification gate; buyer/seller live missing encodings and supported-stock missing-value cases remain unobserved. T024 enabled block trades by default in all five manifests and passed four-version Linux ARM64 release smoke. See the [G2 source evidence](g2-source.md#feature-003-live-source-qualification-2026-12-16) and [missing-value research note](eastmoney-block-trade-missing-values-research.md).

## Release target scope

`release/runtimes.json` defines 4 DuckDB versions × 4 platforms. The official CLI archive hashes and archive contents are verified for all 16 entries. Default release artifacts for all four DuckDB versions were built and passed CLI smoke on Linux ARM64; DuckDB v2.0.0 macOS ARM64 also passed the official CLI smoke and cross-version refusal drill. Five of 16 version/platform combinations have artifact smoke evidence; the remaining 11 were not built in this pass. Offline code regressions ran on macOS ARM64. No public release was published.
