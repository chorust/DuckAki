# Phase 0 Research: 复权行情、新数据集与 GitHub Release 发布

调研日期 2026-10-23。来源探测为一次性时间点证据（约 100 次 curl GET，UA 为常规浏览器串，不带 `ut`/cookie，请求间隔 1–1.5 s），原始响应未提交仓库。AKShare 参照 main `fe10d1d`（`__version__ = "1.19.1"`）。DuckDB/工具链证据来自 crates.io、GitHub API、DuckDB v1.5.5 源码及子模块 `extension-ci-tools@a285602`。标注 `[INFERENCE]` 的为推断，未实测。

## 后续范围决策（2026-12-16）

用户决定因 Eastmoney 历史原始成交量字段不可取得，从当前产品中移除 ETF 与指数支持。该决定取消 US5 / T027–T031，不代表 G2 已通过；以下 ETF/指数原始来源研究仅保留作历史记录，不能作为当前实现、测试支持或单位已验证的依据。股票复权与股票列表范围不变。

## R1 复权口径参数与来源映射

- **Decision**：股票与 ETF 日线增加可选命名参数 `adjust VARCHAR`，取值 `none` / `qfq` / `hfq`；省略等于 `none`，显式 NULL、空串、大小写变体或其他值在请求前以 `DUCKAKI_INVALID_ARGUMENT` 拒绝。映射到同一 kline endpoint 的 `fqt=0/1/2`。`adjustment` 列取请求值。
- **Rationale**：
  - sz000001 在 2024-06-14（除息日）三种口径实测：只有 OHLC（行字段 2–5）及派生字段 8–10 变化；成交量、成交额、换手率三口径逐字节相同（对日期+量+额+换手率 sha1 一致）。因此量额不受复权影响，合同明确写出。
  - 响应 envelope 三口径键集合相同（`code, market, name, decimal, dktotal, preKPrice, klines`），**没有口径标识**；口径无法从响应核对，只能按请求标注（spec Edge Case 已据此改写）。
  - 非法 `fqt`（3、9）返回 HTTP 200 + `rc=102, data=null`，沿用“rc≠0 → `DUCKAKI_SOURCE_DATA`”。扩展在请求前拒绝非法口径，正常不会发出。
  - 前复权负价真实存在：1991 年 `0.000002` 268 行全部为负（最低 −8.90），`0.000001` 200 行全部为负（最低 −3.57）。现有校验只拒绝非有限价格，不加正数/OHLC 合理性规则，满足 FR-016。
  - 参数名 `adjust` 与 AKShare `adjust` 参数一致；值 `qfq/hfq` 与 AKShare 一致，`none` 与已交付的 `adjustment='none'` 一致（AKShare 用空串，空串在 SQL 中易与缺失混淆，不采用）。
- **Alternatives**：用除权除息事件自行计算复权因子（FR-014 禁止）；新建 `aki_stock_daily_qfq` 等独立函数（同一数据集仅口径不同，增加入口数量且目录重复）；位置参数（破坏 001 的三参数签名）。
- **[INFERENCE]**：前复权价格会随之后的分红送转变化；`hfq` 基准起点未核实。合同只承诺“来源当时提供的口径价格”。

## R2 股票代码段与 secid 映射

- **Decision**：`aki_stock_daily` 接受 `sh|sz|bj` + 6 位数字，且数字落在下表段内；secid = 市场号 + `.` + 6 位数字。

  | 前缀 | 接受段（前 3 位） | secid 市场号 |
  | --- | --- | --- |
  | `sh` | 600, 601, 603, 605, 688, 689 | 1 |
  | `sz` | 000, 001, 002, 003, 300, 301, 302 | 0 |
  | `bj` | 920 | 0 |

  其余（无前缀、大写前缀、非 6 位、段不符、`sh000xxx` 指数、`sz399xxx` 指数、ETF/LOF 段、B 股 900/200）请求前拒绝；`bj` 旧段（43/83/87/88）的错误提示说明“北交所代码已切换为 92xxxx”。响应 envelope 的 `code` 必须等于请求 6 位数字、`market` 必须等于 secid 市场号，否则 `DUCKAKI_SOURCE_DATA`。
- **Rationale**：2026-10-23 全量 clist 前缀分布 `0:000:504 0:001:123 0:002:973 0:003:42 0:300:977 0:301:475 0:302:1 0:920:356 1:600:875 1:601:233 1:603:625 1:605:113 1:688:621 1:689:1`（另有 `0:810:3`、`0:832:1`、`0:833:2`，见 R3）。302132（中航成飞）是新创业板段，kline 可用；689009（CDR）可用。北交所旧代码 `0.430047` 返回 `诺思兰德(已切换)`、0 行，`0.832317` 0 行；`0.920992` 能取到 2025-01 历史，说明历史已迁至 920 段——接受旧段只会得到误导性的空结果。`sz000001`=平安银行、`sh000001`=上证指数，仅前缀能区分；envelope 回显 `market` 提供第二道核对。
- **Alternatives**：接受任意 6 位数字由来源判断（违反“不发探测请求猜标的”）；接受 bj 旧段（返回有效空区间，用户无法区分“无交易”与“代码已作废”）。
- **维护规则**：交易所新开段需更新静态段表、文档和 fixture；未登记段在请求前拒绝，不静默放行。

## R3 A 股标的列表

- **Decision**：新函数 `aki_stock_list(source = <VARCHAR>)`。来源请求 `GET https://push2.eastmoney.com/api/qt/clist/get`，固定参数 `pz=100&po=1&np=1&fltt=2&invt=2&fid=f12&fields=f12,f13,f14&fs=m:0+t:6,m:0+t:80,m:1+t:2,m:1+t:23,m:0+t:81+s:2048`，`pn` 从 1 递增，页数 = ceil(total/100)。顺序串行、不并发、无应用层重试、页间不加人为延迟。
  - 完整性：每页 `rc=0`、`data.total` 为正整数且与第 1 页相同；累计原始行数 == total；`f13.f12` 唯一；`f12` 为 6 位数字串；`f13 ∈ {0,1}`；`f14` 为非空字符串。任一不满足 → `DUCKAKI_SOURCE_DATA`，不输出部分列表。
  - 排除规则（完整性核对之后）：代码不在 R2 股票段表内的行剔除（当前观测为 810xxx 北交所定向可转债 3 行、832/833 已换码旧代码 3 行）。剔除不报错，规则写入合同。
  - 交易所：`f13=1` 且沪段 → `sh`；`f13=0` 且深段 → `sz`；`f13=0` 且 920 段 → `bj`。`f13` 与段矛盾（如 `f13=1` 但 000 段）→ `DUCKAKI_SOURCE_DATA`，不剔除，避免掩盖结构变化。
  - 上限：页数 ≤100、原始行 ≤10 000、每页解码正文 ≤64 KiB、响应头 ≤32 KiB；整次读取总 deadline 180 s，DNS/连接各 5 s 且计入总预算。超限 → `DUCKAKI_LIMIT_EXCEEDED`。
- **Rationale**：
  - 服务端把 `pz` 硬封顶为 100（请求 100/200/1000/6000 都返回 100 行、4652 字节，无截断提示），必须分页且只能用 Σrows == total 判断完整。
  - 60 页 total 恒为 5925，合计 5925 行，键唯一，末页 25 行；每页约 5.7 KB，全量约 340 KB。按代码排序（`fid=f12`）在翻页期间稳定，按价格排序会漂移。
  - 北交所 `f13=0` 与深市相同，响应无交易所字段，只能按段推导。
  - 列表含约 353 条退市/停止交易行（`退市紫晶`、`000024 招商地产`、`920680 广道退` 等），**不是**“当前在市”清单；合同和文档声明此范围。名称原样保留（`*ST`、全角 `Ａ股`、内嵌空格 `特  力Ａ`）。
  - 上限按观测量留约 1.7× 余量；180 s 覆盖观测的 84 s（1 req/s 节奏）且不加延迟时通常更快 `[INFERENCE]`。
- **Alternatives**：AKShare `stock_info_a_code_name` 用交易所官网接口（另一来源，超出范围）；按五个板块分 5 组请求各自核对 total（可行但无收益）；遇非股票行整批失败（会因来源长期混入的 3 行定转让列表永远不可用）；输出 `f2` 推导在市状态（属新需求，不纳入）。
- **风险**：分页期间来源数据变化（新股上市）会使 total 不一致 → 整批失败，用户重试即可；限流（HTTP 429/403）→ `DUCKAKI_SOURCE_ACCESS`，不重试。

## R4 ETF 日线

- **Decision**：新函数 `aki_etf_daily(symbol, start_date, end_date, source = , adjust = )`，同一 kline endpoint，`fqt` 按 R1。接受 `sh` + 51/52/53/55/56/58 开头、`sz` + 159 开头的 6 位代码；LOF（`sz16xxxx`）及其他基金段拒绝。成交量“手”×100 输出为 `volume_units`（份）。
- **Rationale**：`1.510300` 2024-10-08 fqt=0 开盘 4.656、fqt=1 为 4.445（有分配）；`0.159915`、`1.588000`、`1.563300` 均 rc=0。成交额/成交量/100 得 4.4385 落在当日 [4.208, 4.656]，159915 得 2.557 落在 [2.290, 2.678]；若单位为份，隐含均价 443 元，不可能。价格 3 位小数、成交额 3 位小数，DOUBLE 解析兼容。161725（LOF）同接口可用，但 LOF 不是 ETF，按 spec 排除。
- **实施前置（G2）**：
  1. 用 ETF clist（`fs=b:MK0021,b:MK0022,b:MK0023,b:MK0024`，即 AKShare `fund_etf_spot_em`）取全量 ETF 代码分布，确认段表无遗漏且不含 LOF；段表以核验结果为准。
  2. 成交量单位“手=100 份”目前只是量额推导；取交易所公开的 ETF 日成交数据（份）对照至少 2 只 ETF 后才登记该数据集（FR-024）。核对失败则不登记 `etf_daily`，不发布该入口。
- **Alternatives**：把 ETF 并入 `aki_stock_daily`（单位语义“股/份”不同，违反“无法对齐另建函数”规则）；输出原始“手”（与股票日线单位不一致，用户易误用）。

## R5 指数日线

- **Decision**：新函数 `aki_index_daily(symbol, start_date, end_date, source = )`，不注册 `adjust` 命名参数（传入即由 DuckDB 报未知参数）；请求固定 `fqt=0`。接受 `sh000xxx` → `1.000xxx`、`sz399xxx` → `0.399xxx`。输出点位 OHLC、`volume_shares`（股）、`amount`（元）、`currency='CNY'`（只描述成交额）。
- **Rationale**：`1.000001`/`0.399001`/`1.000300` rc=0 且 `market` 回显正确；`0.000300` 返回 rc=100、data=null；fqt=0 与 1 逐字节相同。上证 2024-10-08 成交额 1 510 513 250 817.10 元与当日新闻一致（沪市 14:13 已成交 13 252.92 亿）。点位 2 位小数。
- **成交量单位**：成交额/成交量 ≈1150（上证）、1223（深成指），按“股”隐含均价千元不可能，按“手”为 11.5/12.2 元，合理——但仍是推导。
  - **实施前置（G2）**：取上交所/深交所公开的指数或市场日成交量（股/万股）对照至少两个交易日，确认后才按 ×100 输出 `volume_shares` 并登记 `index_daily`。核对失败则不登记该数据集，不改用原始“手”数临时上线（避免发布后再改列单位）。
- **Alternatives**：中证指数 `2.Hxxxxx` 等（spec 排除）；通过 clist 动态查找市场号（AKShare 做法，需额外请求，违反请求前确定标的）。

## R6 共享 kline 适配器与限额

- **Decision**：股票/ETF/指数日线共用一个 kline 请求与行解析路径，以“数据集种类 + secid + fqt”参数化；001 的限额（30 s deadline、头 32 KiB、正文 1 MiB、原始行 4096、输出 366）不变。identity 校验由写死 `000001/0` 改为“请求代码/市场号”。
- **Rationale**：三者 envelope 和 11 字段行格式相同（实测）；1991 年 268 行正文 19 482 字节，366 行约 32 KB，远低于 1 MiB。
- **Alternatives**：每个数据集复制一份解析器（重复且易漂移）。

> DuckDB 2.0+ 是新增的规格要求。[DuckOMO 发布指南](https://github.com/chorust/duckomo/blob/main/docs/releases.md) 已将 v2.0.0 纳入同一四平台矩阵。[DuckOMO 运行包清单](https://github.com/chorust/duckomo/blob/main/test/data/release-runtimes.json) 固定各平台 CLI 的地址与解压后二进制 SHA256。[DuckDB 官方 v2.0.0 Release](https://github.com/duckdb/duckdb/releases/tag/v2.0.0) 提供四个平台的 `duckdb-cli-<platform>.tar.gz`。DuckAki 仍须单独核验 Rust 绑定、运行包校验值和四平台回归。下列 1.5.x 证据仅适用于对应版本。

## R7 每个 DuckDB 版本的构建方式

### v2.0.0 / macOS Apple Silicon 实测

- 在隔离检出用 `duckdb = "=1.20000.0"`（`loadable-extension`）和 Python `duckdb==2.0.0` 验证 Spec 001 的现有代码。官方 CLI 确认 `v2.0.0` / `osx_arm64`，解压后二进制 SHA256 为 `432e9c8012d0259e7c4630fa2136bf59fb832769ca7e0f6e374b8af2d2cebed9`，与 DuckOMO 清单一致。
- 使用 `TARGET_DUCKDB_VERSION=v2.0.0` 和现有 `C_STRUCT_UNSTABLE` 元数据能编译，但 DuckDB 在 `LOAD` 时要求 `duckaki_init_c_api_v2`。现用 `duckdb_entrypoint_c_api` 宏只导出 `duckaki_init_c_api`。
- 强制重编译扩展后，`make test_offline release TARGET_DUCKDB_VERSION=v1.5.6 USE_UNSTABLE_C_API=0 DUCKDB_PIP_INSTALL='duckdb==2.0.0 pytz'` 通过。Rust 单测 18 通过、1 个联网测试跳过，SQLLogicTest 4 个文件通过，Python 集成测试 36 通过。官方 CLI 完成 `INSTALL`、`LOAD`、禁网下的 `aki_datasets()`，并确认非法来源和禁网访问分别返回 `DUCKAKI_INVALID_ARGUMENT` 和 `DUCKAKI_EXTERNAL_ACCESS_DISABLED`。
- V1 C API 兼容产物的元数据为 `C_STRUCT` / `v1.5.6`，因此该次验证仅证明现有功能可在 v2.0.0 引擎运行。

### 原生 V2 入口验证

- 在隔离检出使用 `duckdb-neo = "=0.20000.0"` 的 `build-extension` 和 `duckdb-loadable-macros = "=1.20000.0"` 的 `neo`。用 `#[duckdb_entrypoint_c_api_v2(extension_name = "duckaki", api_version = "v2.0.0")]` 注册 `aki_datasets()`，表函数从现有 `DELIVERED_CAPABILITIES` 返回原有四列及东方财富目录记录。`cargo build --locked --release` 通过，`nm` 确认导出 `duckaki_init_c_api_v2`。
- 附加 `C_STRUCT_UNSTABLE` / `v2.0.0` / `osx_arm64` 元数据后，官方 v2.0.0 CLI 完成本地 `INSTALL`、`LOAD`、扩展版本查询和禁网目录查询，目录结果恰为一行。DuckDB v1.5.5 CLI 加载同一产物时明确拒绝版本不匹配。该探针验证了一个平台上的原生 V2 入口、表函数注册和精确版本元数据路径。
- 行情入口和宿主访问检查尚未迁移到 V2。此前完整离线回归通过的是 V1 兼容产物，原生 V2 发布产物仍须跑完整回归和四平台矩阵。

- **Decision**：v1.5.4 → `duckdb = "=1.10504.0"`，v1.5.5 → `=1.10505.0`（根 Cargo.toml/Cargo.lock 保持），v1.5.6 → `=1.10506.1`。仓库提交 `release/duckdb/<ver>/Cargo.lock`（v1.5.4、v1.5.6）；CI 先把根 Cargo.toml 的 duckdb pin 改为该版本（`cargo add duckdb@=<crate> --features loadable-extension`）并复制对应 lock，再沿用现有 `cargo build --locked` 目标。Makefile 变量用命令行覆盖：`TARGET_DUCKDB_VERSION`、`DUCKDB_PIP_INSTALL="duckdb==<x.y.z> pytz"`、`DUCKDB_PLATFORM`、`EXTENSION_VERSION`。
- **Rationale**：
  - Unstable C API 二进制不能跨版本加载：DuckDB v1.5.5 `extension.cpp` 对 C_STRUCT_UNSTABLE 要求 footer 版本精确匹配（“can only be loaded with that version of DuckDB”）。footer 版本来自 `append_extension_metadata.py -dv $(TARGET_DUCKDB_VERSION)`。
  - crates.io 存在 1.10504.0（2026-06-17）、1.10505.0、1.10506.0（2026-09-30，“Update DuckDB to v1.5.6”）、1.10506.1（2026-10-16，仅 zip 依赖升级，MSRV 1.88 ≤ 1.92.0）。四版 `duckdb_ext_api_v1` 均 546 字段、文本哈希一致；临时副本中 1.10504.0 与 1.10506.1 都能 `cargo check --locked --features test-support`。
  - Makefile 中 `TARGET_DUCKDB_VERSION`、`DUCKDB_PIP_INSTALL` 为普通 `=` 赋值，只能被 make 命令行覆盖，环境变量无效。PyPI 有 1.5.4/1.5.5/1.5.6 的 cp311 wheel（manylinux_2_28 x86_64/aarch64、macOS x86_64/arm64）。
  - `test/requirements.txt` 固定 `duckdb==1.5.5`；矩阵作业的 Python 驱动必须与目标版本一致，由 `DUCKDB_PIP_INSTALL` 覆盖，`test/requirements.txt` 不作为版本源。
- **Alternatives**：cargo feature + 重命名可选依赖（`cargo generate-lockfile` 冲突，libduckdb-sys 声明 `links = "duckdb"`）；`cargo update --precise`（被 `=` pin 拒绝）；CI 中 `cargo add` 不提交 lock（传递依赖不可复现，`--locked` 失去意义）；只改 footer 版本（未经测试的 ABI 假设）。
- **本地注意**：`configure/venv` 不随版本变化重建，本地切换版本前 `make clean_configure`。

## R8 回调 panic 隔离不依赖绑定版本

- **Decision**：在 `bindings.rs` 的表函数 bind/init/func 入口用 `std::panic::catch_unwind` 包装，把 panic 转为 `DUCKAKI_INTERNAL` 错误。
- **Rationale**：duckdb-rs 1.10505.0 起才把表函数回调中的 panic 转为查询错误（#824），1.10504.0 没有；当前 `src/bindings.rs` 未自行 `catch_unwind`，v1.5.4 构建会让 panic 跨 FFI 中止宿主 `[INFERENCE：来自 release notes，未实测]`。001 合同要求“捕获的内部 panic 脱敏报错、保持宿主可用”，必须在所有受支持的版本上一致成立。
- **Alternatives**：v1.5.4 不发布（缩小用户已确认的矩阵）；依赖上游行为（版本间不一致）。

## R9 发布 CI：自建矩阵而非复用官方分发工作流

- **Decision**：新增 `.github/workflows/release.yml`，作业链 `prepare → build(矩阵) → assemble → publish`：
  - `prepare`：校验 tag、输出矩阵（来自 `release/runtimes.json`）。
  - `build`：每个（版本 × 平台）在目标原生 runner 上 checkout（含子模块）→ 安装版本 pin 与 lock → `make configure/test_offline/release`（带 R7 覆盖）→ Linux glibc 符号检查 → 用固定哈希的官方 CLI 冒烟（R13）→ 打包 ZIP + gzip + 组合清单 → 上传 artifact。
  - `assemble`：下载 每个组合的 artifact，核对矩阵完整、源码 commit/tag 一致、ZIP 内二进制与 gzip 解压结果哈希一致，生成根 `manifest.json` 与 `SHA256SUMS`，上传 `release-assets` artifact。
  - `publish`：仅 tag push 触发（R11）。
- **Rationale**（子模块 a285602）：
  - 官方 `_extension_distribution.yml` 支持 Rust C API 扩展，但对 C API 扩展 `set_duckdb_version` 是 no-op（`c_api_extensions/base.Makefile:192`），`duckdb_version` 输入不会改变我们的 `TARGET_DUCKDB_VERSION`、crate pin 与 pip pin。
  - 它只运行 `make test_release`，不运行我们的 `test_offline`；跳过 linux_arm64 测试；macOS 在 `macos-latest` 上交叉编译 osx_amd64 且只测 arm64——四平台中两平台未测即发布，违反 FR-003。
  - duckomo 是 C++ 扩展，通过 duckdb 子模块切换版本，其构建步骤不适用；作业划分、固定运行包哈希、草稿后公开的模式沿用。
- **Runner 与构建环境**：

  | 平台 | runner | 构建环境 |
  | --- | --- | --- |
  | linux_amd64 | `ubuntu-24.04` | 容器 `quay.io/pypa/manylinux_2_28_x86_64`，容器内 rustup 安装 1.92.0，`PYTHON_BIN=/opt/python/cp311-cp311/bin/python3` |
  | linux_arm64 | `ubuntu-24.04-arm` | 容器 `quay.io/pypa/manylinux_2_28_aarch64`，同上 |
  | osx_amd64 | `macos-15-intel` | 原生 |
  | osx_arm64 | `macos-15` | 原生 |

  - DuckDB 官方 Linux CLI 与 extension-ci-tools 的 Linux 镜像均基于 manylinux_2_28；直接在 ubuntu-24.04 构建会链接 glibc 2.39，可能要求 GLIBC_2.34+ 符号 `[INFERENCE]`。构建后检查扩展所需最高 `GLIBC_` 版本 ≤ 2.28，否则失败。
  - macos-13 已于 2025-12-04 退役；macos-14 于 **2026-11-02** 退役（10 月有 brownout）；`macos-latest` 已指向 macos-26。固定 `macos-15` / `macos-15-intel`。GitHub 将在 macOS 15 镜像退役（2027 秋）后停止 Intel macOS runner——届时 osx_amd64 需重新决策。
  - 现有 `.github/workflows/test.yml` 使用 `macos-14`，将在 11-02 失效，同步改为 `macos-15`。
- **Alternatives**：复用官方工作流（上述缺口）；`cargo zigbuild` 指定 glibc 2.28（新增上游未使用的工具链）；在一台机器上交叉编译全部平台（无法在匹配环境验证）。
- **[INFERENCE]**：GitHub JS actions 在 arm runner 的 manylinux_2_28 容器中可运行（glibc 2.28 满足 node 运行时要求），首次预演确认。

## R10 扩展版本与 tag 规则

- **Decision**：
  - tag 必须匹配 `^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z.-]+)?$`，长度 ≤32 ASCII 字节，且去掉 `v` 后**等于** `Cargo.toml` 的 `package.version`（预发布 tag 需先把 Cargo 版本改成如 `0.2.0-rc.1`）。带 `-` 后缀 → prerelease。
  - 仓库 Makefile 的 `extension_version` 目标在 `EXTENSION_VERSION` 非空时写入该值，否则保持现有 git 短哈希回退。CI 传 `EXTENSION_VERSION=<tag>`；预演传 `v0.0.0-dry-run`。
  - 本 feature 发布时 `Cargo.toml` 版本升至 `0.2.0`。
- **Rationale**：基础 Makefile 本来支持 `EXTENSION_VERSION`，但仓库 Makefile 覆盖了该 recipe（`git rev-parse --short HEAD || echo v0.1.0`），忽略 tag。footer 版本字段为 32 字节 ASCII（`padded_byte_string`）。加载后 `duckdb_extensions()` 的 `extension_version` 即该字段，可直接验证 FR-009。
- **Alternatives**：只看 tag 不比对 Cargo 版本（二进制与 crate 元数据可能不一致）；从 tag 自动改写 Cargo.toml（构建产物与提交内容不一致）。

## R11 Release 公开流程

- **Decision**：workflow 级 `permissions: contents: read`；仅 `publish` 作业（`if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')`）声明 `contents: write`，使用 `GITHUB_TOKEN`。步骤：
  1. `sha256sum --check SHA256SUMS`；
  2. `gh release view "$TAG"` 成功（含草稿）即失败退出，提示维护者处理；
  3. `gh release create "$TAG" <assets> --verify-tag --draft --title … --notes-file …`，tag 含 `-` 时加 `--prerelease`；
  4. 用 `gh release view "$TAG" --json assets` 核对资产名集合与数量（每组合 1 ZIP + 1 gz，另加 manifest 与 SHA256SUMS）；
  5. `gh release edit "$TAG" --draft=false`。
  不使用 `--clobber`，不删除或移动 tag。
- **Rationale**：本地 `gh 2.101.0` 帮助确认 `--draft`、`--prerelease`、`--verify-tag`、`edit --draft=false`；`--clobber` 为“删除并重新上传”，禁止。上传中断只会遗留草稿，不会出现部分公开的 Release（duckomo 同模式）。
- **Alternatives**：先公开再上传（会短暂暴露不完整矩阵）；第三方 release action（新增供应链依赖）。

## R12 安装路径与文件名

- **Decision**：资产名带版本和平台，包内文件固定为 `duckaki.duckdb_extension`；README 只给“下载 `.duckdb_extension.gz` → `gunzip` 为 `duckaki.duckdb_extension` → `INSTALL './duckaki.duckdb_extension'; LOAD duckaki;`”与“下载 ZIP + `SHA256SUMS` 校验 → 解压 → 本地 INSTALL”两条路径，均需 `duckdb -unsigned`。
- **Rationale**：`#[duckdb_entrypoint_c_api]` 生成入口符号 `duckaki_init_c_api`（`DUCKDB_EXTENSION_NAME=duckaki`）；DuckDB 以文件 basename 第一个 `.` 之前的部分作为扩展名并查找 `<name>_init_c_api`（`extension_load.cpp:507-666`），`INSTALL` 写入 `<name>.duckdb_extension`。带版本的文件名会以错误名称安装并找不到入口 `[INFERENCE：源码追踪，未实测]`——R13 冒烟会覆盖正确路径。二进制未签名，需 `-unsigned` 或 `allow_unsigned_extensions`。
- **Alternatives**：自建 DuckDB 扩展仓库目录结构（`INSTALL duckaki FROM '<url>'`）——需要固定目录布局与托管，超出 GitHub Release 范围；社区目录（另行事项）。

## R13 发布冒烟与官方运行包

- **Decision**：`release/runtimes.json` 固定 3 版本 × 4 平台的官方 CLI URL（`https://github.com/duckdb/duckdb/releases/download/<v>/duckdb_cli-<os>-<arch>.zip`，用逐架构 osx zip，不用 universal）及 zip SHA256（取 GitHub API `digest`），以及每平台 runner/容器。冒烟在构建作业同一 runner 原生执行，断言：
  1. CLI zip 哈希匹配；`SELECT version()` == 目标版本；`PRAGMA platform` == 目标平台；
  2. 按 README 的 gzip 路径：`gunzip` → `INSTALL './duckaki.duckdb_extension'` → `LOAD duckaki`（`-unsigned`，独立的临时 `extension_directory`）；
  3. `duckdb_extensions()` 中 `duckaki` 的 `extension_version` == tag；
  4. `aki_datasets()` 行集合等于本版本静态目录；
  5. `SET enable_external_access=false` 后调用每个日线/列表入口均返回 `DUCKAKI_EXTERNAL_ACCESS_DISABLED`，非法参数返回 `DUCKAKI_INVALID_ARGUMENT`（两者均不触网）；
  6. 记录二进制 SHA256 与结果到 `verification.json`。
  不联网获取行情，真实来源检查不作为门禁（FR-003）。
- **Rationale**：v1.5.4/1.5.5/1.5.6 三个 tag 均有 `duckdb_cli-{linux-amd64,linux-arm64,osx-amd64,osx-arm64}.zip`（v1.5.7 不存在）。固定哈希避免“最新版本”推断；逐架构包确保在原生切片上测试。
- **Alternatives**：只用 Python duckdb 包加载（不是用户实际使用的 CLI 路径）；联网冒烟（来源不稳定会阻断发布）。

## R14 资产结构与确定性

- **Decision**：每组合资产 `duckaki-<tag>-duckdb-<v>-<platform>.zip`（含 `duckaki.duckdb_extension`、`manifest.json`、`verification.json`、`LICENSE`）与 `duckaki-<tag>-duckdb-<v>-<platform>.duckdb_extension.gz`（`gzip -n -9`，不含文件名与时间戳）。根目录 `manifest.json`（全部组合）与 `SHA256SUMS`（覆盖 24 个包与根 manifest）。打包与聚合逻辑放在 `scripts/release_tools.py`（Python 3.11 标准库），子命令 `validate-tag` / `matrix` / `package` / `smoke` / `assemble`，单测 `tests/release/test_release_tools.py`。
- **Rationale**：与 duckomo 资产布局一致，用户可同时用 `curl | gunzip` 或 ZIP 校验链；标准库实现无新运行时依赖。
- **Alternatives**：shell 内联在 workflow（难以本地复现与单测）；只发 ZIP（无法 `curl | gunzip` 一步安装）。

## R15 预演与 PR 检查

- **Decision**：`workflow_dispatch` 运行 `prepare/build/assemble` 全流程（版本串 `v0.0.0-dry-run`），产出 `release-assets` artifact，`publish` 不运行。触及 `release/`、`scripts/release_tools.py`、`.github/workflows/release.yml`、`Makefile`、`Cargo.*` 的 PR 只运行 `tests/release` 单测与 `validate-tag`/`matrix` 契约检查，不构建 完整矩阵、不授予写权限。注入失败验证（SC-003）通过 dispatch 输入 `fail_combo=<v>/<platform>` 让该组合冒烟步骤失败，确认 `assemble`/`publish` 不运行。
- **Rationale**：预演必须与正式发布同路径（FR-010）；故障注入只在 dispatch 可用，不影响 tag 发布。
- **Alternatives**：在 fork 中打测试 tag（会产生真实 Release，需要手工清理）。

## Phase 0 结论

Technical Context 无剩余 NEEDS CLARIFICATION。两项数据单位（ETF 成交量“手=100 份”、指数成交量“手=100 股”）及 ETF 段表是**实施关卡**而非开放设计问题：核验通过才登记对应数据集；不通过则该数据集不随本次发布，其余能力不受影响。

## G2 一手来源核验（2026-12-15，约 11:11 UTC）

`src/eastmoney.rs` 构造 `push2his.eastmoney.com/api/qt/stock/kline/get` 请求，`fields2=f51,...,f56,f57,...`；解析行中第 6/7 项为成交量/成交额。解析器把成交量乘 100，注释称“hands → shares/units”；这只是实现，不是单位证据。尝试直接读取 Eastmoney 原始行（含浏览器和带浏览器 UA/Referer 的 curl）均得到 `ERR_EMPTY_RESPONSE` / `curl: (52) Empty reply from server`，没有 HTTP 状态或响应体。失败请求：`https://push2his.eastmoney.com/api/qt/stock/kline/get?secid=1.510300&beg=20241008&end=20241010&klt=101&fqt=0&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57,f58,f59,f60,f61,f116`；指数 `secid=1.000001` 和第二 ETF `secid=1.588000` 使用同一组参数也失败。因此本次**没有** Eastmoney 原始 `f56/f57` 可报告，也不声称其已实时核验。以下行情原始值来自上交所一手接口；源码中的 synthetic fixture 只验证解析行为，不作为来源事实证据。上交所 `yunhq` JSON 响应本身只给 `volume`/`amount` 键、未在响应中标注单位；将其映射到 IS120 协议字段并应用协议单位是跨接口推断，下面明确标出。

#### 后续网络尝试

在同日的后续核验中，使用公开常见的 `ut` 参数并分别请求 `push2his.eastmoney.com` 的 ETF `secid=1.510300` 与 `push2.eastmoney.com` 的指数 `secid=1.000001`，均返回 `curl: (52) Empty reply from server`，HTTP 状态为 000。静态网页读取器请求 `push2his.eastmoney.com` 的 ETF `secid=1.588000` 返回 `ECONNRESET` / `ERR_EMPTY_RESPONSE`。这仍未取得 Eastmoney 原始 `f56/f57`，不改变两个 G2 门禁结论。

另外尝试 AllOrigins、CodeTabs、corsproxy.io、cors.isomorphic-git.org 及 Jina Reader 转发同一接口，分别得到 HTTP 522、521、401、403 或超时。Eastmoney 的 `quote.eastmoney.com/sh510300.html` 静态页面可读取，但历史图表及报价字段均为占位符并依赖客户端加载；索引搜索也没有返回所需代码和日期的原始行。直接绕过本机代理请求 ETF 与指数原始端点仍返回 `curl: (52) Empty reply from server`、HTTP 状态 000。隔离 Chromium 可加载该报价页并读取 `push2.eastmoney.com` 的部分实时报价请求（HTTP 200），但未观察到历史 K 线原始请求；在该页面上下文对 `push2his` 和 `push2` 的历史 K 线 API 发起 JSONP 也触发脚本加载错误。上述替代路径均未产生可用于 G2 的字段值。

#### 2026-12-16 重试

重新请求 `1.510300`、`1.588000`、`1.000001` 在 2024-10-08 至 2024-10-09 的日线，包含 `ut`、浏览器 User-Agent、相应 Eastmoney quote 页 Referer 和 HTTP/1.1。三个请求均返回 `curl: (52) Empty reply from server`、HTTP 000、0 bytes；静态读取器对 `1.588000` 返回 `ECONNRESET` / `ERR_EMPTY_RESPONSE`。隔离 Chromium 从 Eastmoney 报价页发起的 `1.510300` JSONP K 线请求同样失败，request log 显示 `net::ERR_EMPTY_RESPONSE`，没有 HTTP 状态、响应头或响应体。按代码托管站搜索对应 `secid`、样本日期与 `f56` 仅找到接口文档和无关标的记录，没有找到匹配的历史原始响应。OpenCLI 注册表显示 `eastmoney kline` 为公开源；针对 `510300`、`588000` 的两次查询均返回 `fetch failed` / `other side closed`。进一步将 `push2his.eastmoney.com` 固定到 DNS 返回的 IPv4 `120.79.123.125`、`120.79.243.12` 后，ETF 请求仍均为 HTTP 000、0 bytes；IPv6 `2402:4e00:1201:809:0:9eee:537e:ee22` 连接失败。未获得可比对的 `f56/f57` 行。

### ETF（510300、588000）

上交所 [IS120 BINARY 行情接口规范 §2.5.1（0.63 版）](https://www.sse.com.cn/services/tradingtech/data/c/10832588/files/03ec823b9825422ba4c74e2f5cb3c42e.pdf) 规定基金成交数量单位为“份”，产品金额单位为人民币元；上交所 [ETF 行情页](https://www.sse.com.cn/assortment/fund/etf/price/) 的展示列则标为“成交量(手)、成交额(万元)”，不可把展示单位直接当作日线接口单位。

直接读取上交所历史日线接口（观测约 2026-12-15 11:11 UTC；`select=date,open,high,low,close,volume,amount`，`begin=20241008&end=20241010`）得到：

- [510300 原始响应](https://yunhq.sse.com.cn:32042/v1/sh1/dayk/510300?begin=20241008&end=20241010&select=date%2Copen%2Chigh%2Clow%2Cclose%2Cvolume%2Camount)：2024-10-08 `[20241008,4.656,4.656,4.208,4.412,8629822438,38303717305]`；10-09 `[20241009,4.285,4.285,4.005,4.022,5409196572,22450547643]`。
- [588000 原始响应](https://yunhq.sse.com.cn:32042/v1/sh1/dayk/588000?begin=20241008&end=20241010&select=date%2Copen%2Chigh%2Clow%2Cclose%2Cvolume%2Camount)：2024-10-08 `[20241008,1.14,1.14,1.045,1.14,22604813107,25494037870]`；10-09 `[20241009,1.138,1.202,1.0,1.096,25452949093,28101905067]`。

**[INFERENCE：把 `yunhq` JSON 的 `volume`/`amount` 映射到 IS120 的基金 `TradeVolume`/`TotalValueTraded`]**：按该接口规范，这两条 ETF 行的目标量单位为份、成交额单位为人民币元；因此目标输出 `volume_units` 为份，`amount` 不做 ×100。**Eastmoney f56 的输入单位及其所需 ×100 尚未由原始响应证实**：R4 的旧记录只有价格及量额均价推导，没有保留可审计的原始 f56 行。**G2：未满足**；虽已取得两只 ETF 的上交所参照数据，仍缺 Eastmoney 同代码、同日期原始量字段的逐值对照。

### 指数（上证综指 000001）

同一份 [上交所 IS120 §2.5.1](https://www.sse.com.cn/services/tradingtech/data/c/10832588/files/03ec823b9825422ba4c74e2f5cb3c42e.pdf) 直接规定股票指数 `TradeVolume` 的单位为 100 股；指数 `TotalValueTraded` 是参与相应指数计算的证券成交金额，单位为人民币元。上交所 [000001 日线原始响应](https://yunhq.sse.com.cn:32042/v1/sh1/dayk/000001?begin=20241008&end=20241010&select=date%2Copen%2Chigh%2Clow%2Cclose%2Cvolume%2Camount) 给出：2024-10-08 `[20241008,3674.404,3674.404,3372.186,3489.775,1313460195,1510513250817]`；10-09 `[20241009,3427.219,3437.157,3249.159,3258.857,992757256,1264311454429]`。**[INFERENCE：把 `yunhq` JSON 的 `volume`/`amount` 映射到 IS120 指数 `TradeVolume`/`TotalValueTraded`]**：按该映射，成交量换算为股须 ×100（两日分别为 131346019500、99275725600 股）；成交额保持原值，不乘 100。

R5 旧记录的 Eastmoney 2024-10-08 成交额为 `1510513250817.10`，与上交所原始值 `1510513250817` 仅差 0.10 元，但旧记录未保留响应体；这支持“金额为人民币元”，不能代替对 Eastmoney 量字段的核验。**Eastmoney f56 的原始值本次不可得**，故其与上交所 `TradeVolume` 的字段级映射仍未证实。**G2：官方指数单位与金额语义已核实；Eastmoney 字段交叉核对未完成，严格门槛仍未满足。**
