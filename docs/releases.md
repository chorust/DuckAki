# DuckAki Release 流程

本文说明 GitHub Release 的构建矩阵、资产、触发方式、预演和失败恢复。发布实现位于 `.github/workflows/release.yml`，矩阵及官方 DuckDB CLI 校验值固定在 `release/runtimes.json`。

## 构建矩阵

每个 Release 必须完整通过 4 个 DuckDB 版本与 4 个原生平台，共 16 个组合：

| DuckDB | Linux x86_64 | Linux aarch64 | macOS x86_64 | macOS arm64 |
| --- | --- | --- | --- | --- |
| v1.5.4 | `linux_amd64` | `linux_arm64` | `osx_amd64` | `osx_arm64` |
| v1.5.5 | `linux_amd64` | `linux_arm64` | `osx_amd64` | `osx_arm64` |
| v1.5.6 | `linux_amd64` | `linux_arm64` | `osx_amd64` | `osx_arm64` |
| v2.0.0 | `linux_amd64` | `linux_arm64` | `osx_amd64` | `osx_arm64` |

Linux 构建在 `quay.io/pypa/manylinux_2_28_x86_64` 或 `quay.io/pypa/manylinux_2_28_aarch64` 容器中，并检查扩展最高 GLIBC 符号不超过 2.28。macOS 使用 `macos-15-intel` 和 `macos-15` 原生 runner。每个组合使用清单指定的 Rust 绑定、锁文件和官方 DuckDB CLI；运行离线回归、CLI 安装冒烟与发布门禁后才会打包。

## Release 资产

一个成功的 Release 有 34 个文件：

- 16 个 `duckaki-<tag>-duckdb-<version>-<platform>.zip`
- 16 个 `duckaki-<tag>-duckdb-<version>-<platform>.duckdb_extension.gz`
- 根目录 `manifest.json`
- `SHA256SUMS`

每个 ZIP 包含标准文件名 `duckaki.duckdb_extension`、该组合的 `manifest.json`、`verification.json` 和 `LICENSE`。对应的 gzip 文件是同一扩展二进制的确定性 gzip 压缩。组合清单记录扩展 tag、源码提交、DuckDB 版本、平台、crate 版本、扩展 SHA256 和签名状态。聚合会核对 16 组齐全、无重复、tag 与源码提交一致、每组门禁成功，以及 ZIP 二进制与 gzip 解压内容的哈希一致。

根 `manifest.json` 列出全部 16 个组合。`SHA256SUMS` 使用 `sha256sum` 格式，校验所有 32 个组合资产和根清单；它本身不在校验列表中。发布前 workflow 运行 `sha256sum --check SHA256SUMS` 并核对 Release 的 34 个资产名。

## 触发与作业顺序

### Tag 发布

推送符合 `v*` 的 tag 后，workflow 会先验证完整 tag 规则、长度不超过 32 个 ASCII 字节，且去掉 `v` 后等于 `Cargo.toml` 的 `package.version`。预发布 tag（包含 `-`）会创建 GitHub prerelease。

作业按以下顺序执行：

1. `prepare` 校验版本并从 `release/runtimes.json` 生成矩阵。
2. 16 个 `build` 任务分别构建、运行离线测试、检查 Linux GLIBC 上限、校验官方 CLI 压缩包 SHA256、执行 CLI 冒烟并上传组合资产。
3. `assemble` 只在全部组合成功时执行，校验矩阵和二进制哈希并生成根清单与校验和。
4. `publish` 只在 tag push 时运行，并且是唯一声明 `contents: write` 的作业。它先校验校验和，再创建草稿 Release、检查资产名集合，最后把草稿公开。

任意构建或聚合失败都会阻止后续作业，不会公开不完整 Release。已有同名 Release 或草稿会被拒绝；发布不覆盖资产，也不删除或移动 tag。

### 手动预演

在 Actions 页面运行 `DuckAki Release` 的 `workflow_dispatch`。预演执行完整的 `prepare → build → assemble`，tag 固定为 `v0.0.0-dry-run`，不运行 `publish`。成功时下载 `release-assets` workflow artifact，可检查 34 个资产并运行：

```sh
cd release-assets
sha256sum --check SHA256SUMS
```

可选输入 `fail_combo` 用于验证失败隔离，例如 `v1.5.4/linux_arm64`。匹配的组合会在真实冒烟成功后故意失败；`assemble` 与 `publish` 应跳过，也不应产生 `release-assets` artifact。

从命令行启动预演：

```sh
gh workflow run release.yml --ref main --repo chorust/DuckAki
gh workflow run release.yml --ref main --repo chorust/DuckAki \
  -f fail_combo=v1.5.4/linux_arm64
```

## 本地契约检查

需要 Python 3.11。PR 检查会运行发布工具单测和 tag/matrix 合同检查；本地可执行：

```sh
make test_release_tools
python3 scripts/release_tools.py validate-tag "v$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')"
python3 scripts/release_tools.py matrix
```

## 失败恢复

- **准备或构建失败**：查看失败组合的日志，修复原因后推送修订并使用新的匹配 tag。手动预演可在修复后重新运行；已失败的构建不会产生正式 Release。
- **冒烟失败**：检查该组合的 `verification.json` 和官方 CLI 输出。确认扩展 ABI、tag、数据集目录、禁网错误和非法参数错误均符合合同后，再重新预演。
- **聚合失败**：检查缺失或重复组合、每个 ZIP 的内层 `manifest.json` 与 `verification.json`、gzip 解压 SHA256、源码提交和扩展 tag。聚合失败不会上传 `release-assets`。
- **草稿创建后中断**：Release 仍为草稿，不会对用户公开。检查 GitHub 草稿的资产名和 SHA256，与该次 workflow 的 `release-assets` 对比；由维护者补齐或修复草稿资产，确认 34 个名称和校验和全部正确后再公开。workflow 会拒绝覆盖已有草稿，因此不要盲目重跑同一 tag。
- **Release 已公开**：同一 tag 再次发布会被拒绝。修复应通过新的版本和 tag 完成；不得移动或重写已发布 tag。

用户侧的 gzip 与 ZIP 安装步骤见 [README 安装说明](../README.md#1-从-github-release-安装)。
