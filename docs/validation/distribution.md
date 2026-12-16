# Distribution Verification (v0.2.0)

## Verification status

The local release path passed on macOS arm64 with the official DuckDB v2.0.0 CLI. The repository defines a 16-combination release workflow, but the other 15 DuckAki platform/version artifacts were not built and the GitHub Actions workflow was not run. No public GitHub Release was created.

## Local installation and version refusal

The release artifact was built with the v0.2.0 extension version and loaded through the official DuckDB v2.0.0 macOS arm64 CLI using the release smoke tool. The smoke verified CLI version/platform, local install/load, extension version, registered datasets (`stock_daily`, `stock_list`), external-access rejection, and invalid-argument errors.

The artifact SHA256 was:

```text
cd1f3706cd02d1818e434e8baf7ae92508cd09ebd266f4a3e1187cea3e409a66
```

The official DuckDB v1.5.5 CLI rejected the same extension because its metadata targets DuckDB v2.0.0. Both observed results are recorded in [`release-check.md`](release-check.md).

## Release package contract

The configured workflow creates 34 assets after all 16 combinations pass:

- 16 ZIP bundles named `duckaki-<tag>-duckdb-<version>-<platform>.zip`
- 16 deterministic gzip assets named `duckaki-<tag>-duckdb-<version>-<platform>.duckdb_extension.gz`
- `manifest.json` and `SHA256SUMS`

Each ZIP contains the standard-name `duckaki.duckdb_extension`, a combination manifest, `verification.json`, and `LICENSE`. The aggregate manifest and checksums cover all combinations and release assets.

All 16 configured official DuckDB CLI archives were downloaded from their URLs in `release/runtimes.json`; their SHA256 values matched the configuration and each archive contained a `duckdb` executable. This verifies the CLI inputs only; it does not verify DuckAki builds on every target.

## Installation after a release is published

Use the asset matching the local DuckDB version and platform. The following commands describe the configured v0.2.0 asset names; the URL is usable once that release exists.

```bash
DUCKAKI_VERSION=v0.2.0
DUCKDB_VERSION=$(duckdb -list -noheader :memory: "SELECT version();")
PLATFORM=$(duckdb -list -noheader :memory: "PRAGMA platform;")
ASSET="duckaki-${DUCKAKI_VERSION}-duckdb-${DUCKDB_VERSION}-${PLATFORM}.duckdb_extension.gz"
curl -fsSL "https://github.com/chorust/DuckAki/releases/download/${DUCKAKI_VERSION}/${ASSET}" \
  | gunzip -c > duckaki.duckdb_extension

duckdb -unsigned
```

```sql
INSTALL './duckaki.duckdb_extension';
LOAD duckaki;
SELECT * FROM aki_datasets();
```

The artifact is unsigned and requires `-unsigned` in DuckDB CLI or `allow_unsigned_extensions=true` in the Python API. Current product support consists of dataset discovery, stock daily, and stock list.

## Attribution and data handling

DuckAki declares Apache-2.0 in `Cargo.toml` and the repository `LICENSE`. The release packaging configuration includes the license in each ZIP. No market-data fixtures are packaged as release data; the repository fixtures are used only by offline tests.
