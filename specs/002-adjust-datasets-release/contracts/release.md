# GitHub Release 发布合同 / 002

用户可见的发布资产与维护者触发方式。设计依据见 [research R7–R15](../research.md#r7-每个-duckdb-版本的构建方式)。

## 矩阵

| DuckDB | Rust 绑定 | linux_amd64 | linux_arm64 | osx_amd64 | osx_arm64 |
| --- | --- | --- | --- | --- | --- |
| v1.5.4 | =1.10504.0 | ✓ | ✓ | ✓ | ✓ |
| v1.5.5 | =1.10505.0 | ✓ | ✓ | ✓ | ✓ |
| v1.5.6 | =1.10506.1 | ✓ | ✓ | ✓ | ✓ |
| v2.0.0 | `duckdb-neo =0.20000.0` + `duckdb-loadable-macros =1.20000.0` | 必测 | 必测 | 必测 | 必测 |

官方 CLI 解包须覆盖 1.5.x 的 `duckdb_cli-<platform>.zip` 和 v2.0.0 的 `duckdb-cli-<platform>.tar.gz`。按具体版本和平台固定下载地址与解压后二进制 SHA256，参考 [DuckOMO 运行包清单](https://github.com/chorust/duckomo/blob/main/test/data/release-runtimes.json)。首发矩阵共 16 个组合，后续扩充时按矩阵校验完整性，资产总数为 `2 × 组合数 + 2`。

v2.0.0 发布物必须使用原生 V2 入口 `duckaki_init_c_api_v2`，元数据记录 `C_STRUCT_UNSTABLE` 及精确目标引擎版本。v1.5.x 发布物使用对应版本的 V1 入口。各组合均须对同一套 SQL 合同运行离线回归。

Linux 为 glibc 且扩展所需 glibc ≤ 2.28；Windows、musl、Wasm 不在范围。v2.0.0 使用官方稳定版运行包，后续稳定版本按精确版本核验、登记并纳入发布矩阵。矩阵、crate 版本、runner/容器及官方 CLI URL/SHA256 固定在 `release/runtimes.json`；v1.5.4、v1.5.6、v2.0.0 的锁文件为 `release/duckdb/<v>/Cargo.lock`。在某平台首次实际通过发布冒烟之前，该平台不写为“已验证”。

## 触发

| 事件 | 行为 |
| --- | --- |
| push tag `v*` | `validate-tag` → 16 组合构建验证 → 聚合 → 发布 |
| `workflow_dispatch`（可选输入 `fail_combo=<v>/<platform>`） | 同上但版本串 `v0.0.0-dry-run`，不运行发布；`fail_combo` 让指定组合冒烟失败以验证全有或全无 |
| PR 触及 `release/**`、`scripts/release_tools.py`、`.github/workflows/release.yml`、`Makefile`、`Cargo.*` | 仅 `tests/release` 单测与 tag/矩阵契约检查 |

tag 规则：`^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z.-]+)?$`，≤32 ASCII 字节，去掉 `v` 后等于 `Cargo.toml` `package.version`。含 `-` → prerelease。不符 → 构建前失败并说明原因。

## 每组合门禁

全部在目标原生 runner（Linux 在 manylinux_2_28 容器）上执行，任一失败即该组合失败：

1. `make configure test_offline release`，带 `TARGET_DUCKDB_VERSION`、`DUCKDB_PIP_INSTALL`、`DUCKDB_PLATFORM`、`EXTENSION_VERSION` 覆盖，`cargo --locked`。
2. Linux：扩展所需最高 `GLIBC_` 符号版本 ≤ 2.28。
3. 官方 CLI zip SHA256 等于固定值；`version()`、`PRAGMA platform` 等于目标。
4. 按 README gzip 路径 `INSTALL './duckaki.duckdb_extension'; LOAD duckaki;`（`-unsigned`，临时 extension_directory）。
5. `duckdb_extensions()` 中 `duckaki.extension_version` == tag。
6. `aki_datasets()` 行集合 == 本构建静态目录。
7. `enable_external_access=false` 下各读取入口 → `DUCKAKI_EXTERNAL_ACCESS_DISABLED`；非法参数 → `DUCKAKI_INVALID_ARGUMENT`。
8. 不访问行情来源。

## 资产

```text
duckaki-<tag>-duckdb-<v>-<platform>.zip                     ×16
duckaki-<tag>-duckdb-<v>-<platform>.duckdb_extension.gz     ×16
manifest.json
SHA256SUMS
```

ZIP 内容：

| 文件 | 内容 |
| --- | --- |
| `duckaki.duckdb_extension` | 标准文件名，未签名 |
| `manifest.json` | `extension`、`extension_tag`、`source_commit`、`duckdb_version`、`platform`、`crate_version`、`extension_sha256`、`signed:false` |
| `verification.json` | 门禁 2–7 的结果、CLI zip SHA256、glibc 上限（Linux） |
| `LICENSE` | Apache-2.0 |

`.duckdb_extension.gz` 为同一二进制的 `gzip -n -9`；聚合时校验解压结果与 ZIP 内二进制 SHA256 一致。根 `manifest.json` 列出 16 组合的组合清单字段；`SHA256SUMS`（`sha256sum` 格式）覆盖 32 个包与根 `manifest.json`。

## 聚合检查

16 组合齐全且 `(duckdb_version, platform)` 无重复；`extension_tag`、`source_commit` 全部相同且等于 tag/提交；每个 `verification.json` 全部通过；ZIP 内二进制哈希 == 组合清单 == gz 解压哈希。失败则不产出 `release-assets`。

## 发布

- workflow 级 `permissions: contents: read`；只有 `publish` 作业 `contents: write`，使用 `GITHUB_TOKEN`。
- 顺序：校验 `SHA256SUMS` → 同名 Release/草稿存在则失败 → `gh release create --verify-tag --draft [--prerelease]` 上传 34 个资产 → 核对草稿资产名集合 → `gh release edit --draft=false`。
- 禁止 `--clobber`；不删除、不移动 tag；失败遗留草稿由维护者手动处理。

## 用户安装（README 合同）

```sh
DUCKAKI_VERSION=v0.2.0
DUCKDB_VERSION=$(duckdb -list -noheader :memory: "SELECT version();")
PLATFORM=$(duckdb -list -noheader :memory: "PRAGMA platform;")
curl -sfL "https://github.com/chorust/DuckAki/releases/download/${DUCKAKI_VERSION}/duckaki-${DUCKAKI_VERSION}-duckdb-${DUCKDB_VERSION}-${PLATFORM}.duckdb_extension.gz" \
  | gunzip > duckaki.duckdb_extension
duckdb -unsigned
```

```sql
INSTALL './duckaki.duckdb_extension';
LOAD duckaki;
SELECT * FROM aki_datasets();
```

另提供 ZIP + `SHA256SUMS` 校验路径（Linux `sha256sum --check`，macOS `shasum -a 256 --check`）。文档须说明：文件名必须是 `duckaki.duckdb_extension`；ZIP 与仓库地址不能直接 `INSTALL`；未签名需 `-unsigned`（Python：`allow_unsigned_extensions`），只加载可信来源；版本或平台不匹配时 DuckDB 拒绝加载；无匹配资产时按源码构建。
