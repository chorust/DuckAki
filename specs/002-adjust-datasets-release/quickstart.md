# Quickstart 验证指南 / 002

可运行的验收场景。当前产品支持 dataset discovery、股票日线和股票列表。接口与上限见 [contracts/sql.md](contracts/sql.md)，发布资产见 [contracts/release.md](contracts/release.md)。离线场景不依赖公网；联网场景单独执行并记录时间、参数、版本与结果摘要，不提交原始行情。

## 0. 前提

- 本地开发：Rust 1.92.0、Python 3.11、子模块已初始化、`duckdb` CLI 与目标版本一致。
- 切换 DuckDB 版本前先 `make clean_configure`（`configure/venv` 不随版本重建）。

## 1. 离线回归（每个 DuckDB 版本）

```sh
# v1.5.5（仓库默认）
make configure && make test_offline && make release

# v1.5.4 / v1.5.6：先安装该版本的 pin 与锁文件（见 research R7）
cargo add duckdb@=1.10504.0 --features loadable-extension
cp release/duckdb/v1.5.4/Cargo.lock Cargo.lock
make clean_configure
make configure test_offline release \
  TARGET_DUCKDB_VERSION=v1.5.4 DUCKDB_PIP_INSTALL="duckdb==1.5.4 pytz"
git checkout -- Cargo.toml Cargo.lock
```

期望：Rust 单测、SQLLogicTest、Python 集成测试全部通过；覆盖 [eastmoney 合同验证集增补](contracts/eastmoney.md#验证集增补)。

v2.0.0 迁移完成后，在其锁文件和 Python 运行环境下执行：

```sh
make clean_configure
make configure test_offline release \
  TARGET_DUCKDB_VERSION=v2.0.0 DUCKDB_PIP_INSTALL="duckdb==2.0.0 pytz"
```

在四平台用匹配的官方 v2.0.0 CLI 校验、安装并加载产物，确认禁网时 `aki_datasets()` 仍可读取，行情入口返回 `DUCKAKI_EXTERNAL_ACCESS_DISABLED`。用 loopback fixture 验证正常行情、非法来源和宿主禁网，请求计数符合 001 合同。对 1.5.x 和 2.0.0 的候选产物做跨版本加载，两个方向都应报版本不匹配。注入回调 panic 应返回 `DUCKAKI_INTERNAL`，同一连接后续查询仍可执行。

## 2. 复权（US3，离线 + G2）

```sql
-- 离线：loopback fixture，由测试驱动执行
SELECT adjustment, open, close FROM aki_stock_daily('sz000001', DATE '2024-06-14', DATE '2024-06-14', source='eastmoney');
SELECT adjustment, open, close FROM aki_stock_daily('sz000001', DATE '2024-06-14', DATE '2024-06-14', source='eastmoney', adjust='qfq');
SELECT adjustment, open, close FROM aki_stock_daily('sz000001', DATE '2024-06-14', DATE '2024-06-14', source='eastmoney', adjust='hfq');
SELECT * FROM aki_stock_daily('sz000001', DATE '2024-06-14', DATE '2024-06-14', source='eastmoney', adjust='QFQ');  -- 失败
```

期望：
- 三口径 `adjustment` 分别为 `none/qfq/hfq`，`volume_shares`、`amount` 相同。
- G2 时点参考（research R1）：开盘价 10.15 / 8.70 / 1552.94。
- `QFQ`、`''`、`NULL` → `DUCKAKI_INVALID_ARGUMENT`，请求 0 次。
- 1991 年 `adjust='qfq'`（fixture）返回负价且不报错。

## 3. 标的列表与股票段（US4）

```sql
CREATE TEMP TABLE stocks AS SELECT * FROM aki_stock_list(source='eastmoney');
SELECT exchange, count(*) FROM stocks GROUP BY 1 ORDER BY 1;
SELECT count(*) FROM stocks WHERE symbol NOT SIMILAR TO '(sh(60[0135]|68[89])|sz(00[0-3]|30[012])|bj920)[0-9]{3}';  -- 0
SELECT * FROM aki_stock_daily('sh600519', DATE '2024-01-02', DATE '2024-01-05', source='eastmoney');
SELECT * FROM aki_stock_daily('bj920992', DATE '2025-01-02', DATE '2025-01-10', source='eastmoney');
SELECT * FROM aki_stock_daily('xx000001', DATE '2024-01-02', DATE '2024-01-05', source='eastmoney');  -- 失败：无效前缀
SELECT * FROM aki_stock_daily('bj832317', DATE '2024-01-02', DATE '2024-01-05', source='eastmoney');  -- 失败：旧段提示
```

期望：
- 离线 fixture 覆盖分页、total 不一致、剔除规则及上限。
- G2 记录：Σ原始行 == total、剔除行清单、总耗时 ≤180 s；三交易所均有行；`sh`/`sz`/`bj` 各一只日线可取。
- 不支持的股票代码和旧段 → `DUCKAKI_INVALID_ARGUMENT`，请求 0 次。

## Scope update

The user withdrew ETF/index daily data because historical Eastmoney `f56/f57` raw field evidence was unavailable. No source mapping was verified; historical SSE/Eastmoney material remains in `research.md` as research only.

## 4. 离线目录与外部访问（SC-007/SC-008）

```sql
SET enable_external_access = false;
SELECT * FROM aki_datasets() ORDER BY dataset;            -- 连续 5 次，每次 <2 s
SELECT * FROM aki_stock_list(source='eastmoney');         -- DUCKAKI_EXTERNAL_ACCESS_DISABLED
SELECT * FROM aki_stock_daily('sz000001', DATE '2024-10-08', DATE '2024-10-08', source='eastmoney');  -- 同上
```

期望：目录行集合与已注册入口逐项一致；请求计数 0。

## 5. 发布工具单测（本地）

```sh
python3 -m unittest discover -s tests/release -p "test_*.py"
python3 scripts/release_tools.py validate-tag v0.2.0      # 与 Cargo 版本一致才通过
python3 scripts/release_tools.py validate-tag v0.2         # 失败
python3 scripts/release_tools.py matrix                    # 16 组合
```

## 6. 发布预演（US2，GitHub）

```sh
gh workflow run release.yml --ref main --repo chorust/DuckAki
gh workflow run release.yml --ref main --repo chorust/DuckAki -f fail_combo=v1.5.4/linux_arm64
```

期望：
- 第一次：16 个 build 作业通过，`release-assets` artifact 含 16 ZIP + 16 gz + `manifest.json` + `SHA256SUMS`，`sha256sum --check SHA256SUMS` 通过；`gh release list` 无新增。
- 第二次：指定组合失败，`assemble`/`publish` 未运行，无 artifact `release-assets`，无 Release。

## 7. 正式发布与安装（US1/US2，维护者）

```sh
# Cargo.toml version = "0.2.0-rc.1" 已提交到 main 后：
git tag -a v0.2.0-rc.1 -m 'DuckAki 0.2.0 release candidate 1'
git push origin v0.2.0-rc.1
```

期望：
- Release 为 prerelease，34 个资产；重跑该 tag 的工作流在 publish 步骤因已存在而失败，原 Release 不变。
- 在四平台各一台与版本匹配的 DuckDB 上，按 [README 安装合同](contracts/release.md#用户安装readme-合同)完成安装，`duckdb_extensions()` 中 `duckaki` 版本为 `v0.2.0-rc.1`，`aki_datasets()` 离线返回；10 分钟内完成（SC-001）。
- 下载 v1.5.5 包放到 v1.5.6 CLI 中 `LOAD` → 版本不匹配错误；篡改一个字节后 `SHA256SUMS` 校验失败。
