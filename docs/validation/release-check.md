# Release Matrix & Verification Report (v0.2.0)

## 1. Offline regressions

`make test_offline` was run on macOS arm64 with matching DuckDB Python versions. The validation record covers the current product scope: dataset discovery, stock daily, and stock list.

| DuckDB | Rust unit tests | SQLLogicTest files | Integration tests | Result |
|---|---:|---:|---:|---|
| v1.5.4 | 18 | 4 | 47 | PASS |
| v1.5.5 | 18 | 4 | 47 | PASS |
| v1.5.6 | 18 | 4 | 47 | PASS |
| v2.0.0 | 18 | 4 | 47 | PASS |

Coverage includes panic sanitization and same-connection recovery, external-access denial for network-backed public functions, invalid-input zero-request checks, and a 2,100-row stock-list scan across DuckDB's 2,048-row vector boundary. Fixtures are synthetic and are not market-data evidence.

## 2. Release automation and 16-target metadata

`make test_release_tools` passed **13/13** tests. `python3 scripts/release_tools.py matrix` returned all 4 DuckDB versions × 4 target platforms. `python3 scripts/release_tools.py validate-tag v0.2.0` passed against `Cargo.toml`.

All 16 official DuckDB CLI archives in `release/runtimes.json` were downloaded from their configured URLs. Every archive SHA256 matched its configured value, and each ZIP/TAR.GZ contained a `duckdb` executable. This checks the release inputs; it does not mean that all 16 DuckAki artifacts were built.

## 3. Local release build and official CLI smoke

Built the default release artifact on macOS arm64:

```text
make release TARGET_DUCKDB_VERSION=v2.0.0 EXTENSION_VERSION=v0.2.0
```

Observed metadata:

```text
extension_version = v0.2.0
duckdb_version = v2.0.0
duckdb_platform = osx_arm64
header_signature = 4
extension SHA256 = cd1f3706cd02d1818e434e8baf7ae92508cd09ebd266f4a3e1187cea3e409a66
```

The official DuckDB v2.0.0 macOS arm64 CLI smoke passed all gates: runtime version/platform, local install/load, extension version, registered datasets, external-access denial, and invalid-argument errors. The default artifact listed exactly `stock_daily` and `stock_list`.

CLI identities:

- Official archive SHA256: `188a36fe8883ef52e69165a0cbb6031ef679c8e6c448a1ce22951964149b7f96`
- Extracted CLI SHA256: `432e9c8012d0259e7c4630fa2136bf59fb832769ca7e0f6e374b8af2d2cebed9`

The official DuckDB v1.5.5 CLI rejected this v2.0.0 extension with:

```text
The file was built specifically for DuckDB version 'v2.0.0' and can only be loaded with that version of DuckDB. (this version of DuckDB is 'v1.5.5')
```

## 4. Source gate and platform limits

The official SSE unit specification, reference rows, and Eastmoney historical research are recorded in [research.md](../../specs/002-adjust-datasets-release/research.md). At the user's direction, ETF/index scope was withdrawn because Eastmoney historical `f56/f57` raw field evidence could not be obtained. No field mapping was verified; this is not a G2 pass. Current product support consists of dataset discovery, stock daily, and stock list.

Offline regressions ran only on macOS arm64. The other 15 build targets and the tag-triggered GitHub Actions workflow were not run. No public GitHub Release was created.
