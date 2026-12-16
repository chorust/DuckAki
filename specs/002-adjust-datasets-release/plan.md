# Implementation Plan: 股票复权、A股标的列表与 GitHub Release 发布

**Branch**: `master`（实际 Git 分支；本次未创建或切换分支） | **Date**: 2026-10-23 | **Spec**: [spec.md](spec.md)

**Input**: `specs/002-adjust-datasets-release/spec.md`
**Feature ID**: `002-adjust-datasets-release`；setup-plan.sh JSON 中的 `BRANCH` 是 feature 定位名，不表示 Git 分支已切换。

**Status**: 核心实现与发布流程已交付；用户已撤回 ETF/index 日线范围。Eastmoney 历史 `f56/f57` 原始字段证据不可得，因此相关来源映射未核验。

## Summary

在已交付的 `aki_stock_daily` / `aki_datasets` 之上增加股票复权、沪深北 A 股列表，并建立 GitHub Release 自动发布：

1. 股票日线增加可选 `adjust := 'none'|'qfq'|'hfq'`，映射东方财富 kline `fqt=0/1/2`。只有 OHLC 随口径变化，`adjustment` 按请求值标注；不传 `adjust` 时行为与 001 相同。
2. 股票代码从 `sz000001` 放开到沪深北 A 股段表。新增 `aki_stock_list(source)`，分页拉取 clist，以 Σ行 == total 判断完整，再按文档规则剔除非股票段。
3. 自建 `release.yml`，覆盖 DuckDB v1.5.4/1.5.5/1.5.6/2.0.0 × linux_amd64/linux_arm64/osx_amd64/osx_arm64 共 16 个组合。每个组合在原生 runner（Linux 用 manylinux_2_28 容器）上按版本 crate + 锁文件构建，运行 `test_offline` 并用官方 CLI 冒烟。聚合出 ZIP、gz、manifest 与 `SHA256SUMS` 后，先建草稿、核对资产，再公开。README 改为从 Release 安装。

用户已将 ETF/index 日线从产品范围撤回，因为无法取得 Eastmoney 历史 `f56/f57` 原始字段证据；其来源映射未核验。SSE/Eastmoney 历史观察仍只作为 research.md 中的研究材料。

决策与证据见 [research.md](research.md)。

## Technical Context

**Language/Version**：Rust 1.92.0（edition 2024）。Python 3.11 只用于构建、测试驱动和发布工具（标准库）。

**Primary Dependencies**：
- DuckDB 1.5.x 继续用 `duckdb` 的 `loadable-extension`：v1.5.4 `=1.10504.0`，v1.5.5 `=1.10505.0`（默认），v1.5.6 `=1.10506.1`。v2.0.0 使用 `duckdb-neo = "=0.20000.0"`（`build-extension`）和 `duckdb-loadable-macros = "=1.20000.0"`（`neo`），Python 测试固定 `duckdb==2.0.0`。各非默认版本的锁文件提交在 `release/duckdb/<v>/Cargo.lock`。原生 V2 入口与目录的 macOS ARM64 实测见 [research.md](research.md#原生-v2-入口验证)。
- 请求、解析及构建元数据沿用 001：`ureq =3.4.2`/Rustls，`serde`/`serde_json`/`chrono`，`extension-ci-tools@a285602`。
- CI 使用 GitHub-hosted runner、`gh` CLI 和 `quay.io/pypa/manylinux_2_28_{x86_64,aarch64}` 镜像。

**Storage**：同 001，扩展不写存储。股票列表一次扫描在内存缓冲全部页，原始行 ≤10 000。

**Testing**：
- 沿用 001 的 Rust fixture 单测、SQLLogicTest 和 Python unittest + loopback HTTP，新增多页 loopback 服务器模拟 clist。
- 新增 `tests/release/` 测试发布工具（tag 校验、矩阵、打包确定性、聚合检查）。
- 真实来源 G2 核验单独触发，不进入发布门禁。

**Target Platform**：DuckDB CLI v1.5.4/v1.5.5/v1.5.6 × linux_amd64（glibc ≤2.28）、linux_arm64（glibc ≤2.28）、osx_amd64、osx_arm64。平台只有在发布冒烟实际通过后才写为已验证；目前只有 Darwin arm64 / v1.5.5 有既往证据。

**Project Type**：单 crate 可加载 DuckDB 原生扩展，外加仓库内发布流水线。

**Performance Goals**：
- 离线目录连续 5 次、每次 <2 s，零网络（沿用 001）。
- 标的列表一次完整读取 ≤180 s。行情延迟只记录实测，不作承诺。

**Constraints**：
- kline 入口沿用 001 限额：30 s，头 32 KiB，正文 1 MiB，原始行 4096，输出 366。
- 列表专用限额：≤100 页，≤10 000 行，每页 ≤64 KiB，总计 180 s，串行，不重试。
- 所有参数校验在请求前完成；外部访问在 bind/init 两处检查；panic 由扩展自身捕获，所有目标版本行为一致。
- 发布全有或全无，只有 publish 作业持有写权限，不覆盖已有 Release。

**Scale/Scope**：
- 2 个联网读取入口 × 1 个来源：股票日线与股票列表。A 股约 5 925 行，每页 100 行约 60 页。
- 16 个发布组合，每次 34 个资产。
- 不做：第二来源、缓存、并发、Rust SDK、社区目录、LOF、Windows/musl/Wasm。

无 NEEDS CLARIFICATION 剩余（见 [research Phase 0 结论](research.md#phase-0-结论)）。

## Constitution Check

*GATE：Phase 0 前检查，Phase 1 后复查。*

`.specify/memory/constitution.md` 仍是未填写的模板，没有已采纳的原则，因此 constitution 专属 gate 不适用。下表沿用 001 的做法，检查本设计与仓库既有决策（`docs/spec.md`、roadmap P4、001 合同）是否一致。

| 检查项 | Phase 0 前 | Phase 1 后 |
| --- | --- | --- |
| 按数据集固定 schema；无法对齐的另建函数 | PASS | PASS：股票日线和股票列表各有固定 schema |
| 显式 `source`，无默认来源、不自动切源 | PASS | PASS：当前联网读取入口都要求 `source` |
| 请求前校验，非法输入 0 请求 | PASS | PASS：股票段表 + 口径枚举在请求前校验 |
| 不自行重算复权，不补造数据，不吞错为空表 | PASS | PASS：`fqt` 由来源提供；列表完整性失败时整批失败 |
| 非股票日线的单位与代码范围 | 已撤回 | ETF/index 范围由用户撤回；历史 Eastmoney `f56/f57` 证据不可得，映射未核验 |
| 目录与实际能力一致 | PASS | PASS：目录仅列出实际支持的股票日线和股票列表 |
| 001 已交付查询兼容 | PASS | PASS：12 列不变，`adjust` 默认 `none`；只改写固定旧范围的断言（SC-005） |
| 只把实际通过的平台/版本写为支持 | PASS | PASS：冒烟证据决定支持声明 |
| 发布不依赖公网行情，不扩大写权限 | PASS | PASS：门禁全部离线，只有 publish 有 `contents: write` |

这些 PASS 表示**设计符合需求**，不代表测试通过。

## Project Structure

### Documentation (this feature)

```text
specs/002-adjust-datasets-release/
├── spec.md
├── checklists/requirements.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
└── contracts/
    ├── sql.md
    ├── eastmoney.md
    └── release.md
```

`tasks.md` 由后续 speckit-tasks 生成。

### Source Code (repository root)

```text
Cargo.toml                    # version → 0.2.0（发布时）
Makefile                      # extension_version 支持 EXTENSION_VERSION；test_release_tools 目标
src/
├── lib.rs                    # 注册入口（按静态能力定义）
├── bindings.rs               # 1.5.x V1 SQL 绑定
├── bindings_v2.rs            # 2.0.0 原生 V2 SQL 绑定
├── core.rs                   # 代码段表/种类、Adjustment、各记录类型、批次校验、能力定义
├── eastmoney.rs              # kline 参数化（secid/fqt/identity）+ clist 分页
└── wasm_lib.rs
release/
├── runtimes.json             # 版本×平台：crate、runner、容器、CLI URL + SHA256
└── duckdb/
    ├── v1.5.4/Cargo.lock
    ├── v1.5.6/Cargo.lock
    └── v2.0.0/Cargo.lock
scripts/
└── release_tools.py          # validate-tag / matrix / package / smoke / assemble
.github/workflows/
├── test.yml                  # macos-14 → macos-15；PR 发布契约检查
└── release.yml               # prepare → build(16) → assemble → publish
test/sql/
├── datasets.test             # 目录列出已支持的数据集
├── stock_daily.test          # 股票段、adjust、旧断言改写
└── stock_list.test
tests/
├── fixtures/                 # 新增三口径、负价、clist 多页及坏样例
├── integration/test_sql.py   # 多页 loopback、取消、外部访问、请求计数
├── live/smoke.sql            # 增补 G2 查询
└── release/test_release_tools.py
docs/
├── spec.md / examples.sql / roadmap.md / architecture.md
├── releases.md               # 新增发布指南
└── validation/               # G2 增补证据、发布冒烟记录
README.md                     # 安装章节改为 GitHub Release
```

**Structure Decision**：继续使用单 crate、四个模块，不引入 provider 框架或 workspace。代码段表、口径枚举和能力定义集中放在 `core.rs`，同时驱动参数校验、函数注册和目录。发布逻辑放在 Python 标准库脚本里，便于本地复现和单测；workflow 只负责编排。

## Execution Design

1. **静态能力**：`core.rs` 定义沪深北股票段表、`Adjustment {None, Qfq, Hfq}` 和能力表（dataset、function、source、description）。能力定义驱动股票日线、股票列表注册及离线目录。
2. **请求模型**：`DailyRequest` 增加 `kind` 与 `adjustment`，构造时完成段校验、口径校验和日期校验，并给出 secid。`aki_stock_list` 使用独立的 `ListRequest { source }`。
3. **kline 适配器**：`build_url` 按股票代码和 fqt 构造请求；envelope identity 校验使用请求的 code/market；行解析输出股票日线 schema 和 `volume_shares`。限额不变。
4. **clist 适配器**：在总 deadline 内串行请求各页，每页单独做头/正文限额；第 1 页确定 total 和页数，页数超过 100 立即失败；每页之间检查 deadline 和宿主中断。全部页取得后执行完整性校验、排除规则和交易所推导，最后统一赋值 `fetched_at`。
5. **绑定**：`StockDailyVTab` 增加 `adjust` 命名参数，`StockListVTab` 提供股票列表入口；可以用共享 helper 复用 bind/init/func，但不另建框架。所有回调用 `catch_unwind` 包装，panic 转为 `DUCKAKI_INTERNAL`。外部访问检查沿用 001（bind 与 init 两次读取）。
6. **版本矩阵构建**：Makefile 按目标引擎选择互斥的 V1/V2 构建路径。CI 用命令行覆盖 `TARGET_DUCKDB_VERSION`/`DUCKDB_PIP_INSTALL`/`DUCKDB_PLATFORM`/`EXTENSION_VERSION`，装载对应锁文件后执行 `cargo --locked`。v2.0.0 使用 `C_STRUCT_UNSTABLE` 元数据并导出 `duckaki_init_c_api_v2`。
7. **发布流水线**：按 [release 合同](contracts/release.md) 实现。`release_tools.py smoke` 执行门禁 3–7 并写出 `verification.json`；`assemble` 执行聚合检查；`publish` 完全使用 `gh` CLI。
8. **文档**：README 安装章节、`docs/releases.md`、`docs/spec.md` 合同、`docs/examples.sql`、roadmap P4 勾选与“未纳入方向”、验收记录同步更新。

## 原生 V2 迁移

- 先迁移 001 的 `aki_datasets()` 和 `aki_stock_daily()`。V2 表函数通过 `TableFunctionBuilder` 注册。两套绑定共用 `core`、`eastmoney`、能力定义和结果校验。002 每新增一个入口，两套绑定同步注册并通过相同的 SQL 合同测试。
- V2 用 `FunctionParameterKind::Named` 保持 `source`、`adjust` 的命名调用以及省略和显式 NULL 的区别。绑定阶段把参数转为现有请求类型，并保持 DATE、TIMESTAMPTZ、文本、数值列的类型与顺序。使用 `Context::config().get_value("enable_external_access")` 在 bind 与 init 读取宿主设置，再调用共享的请求逻辑。
- V2 回调在进入绑定库的 panic 处理之前捕获 panic 并转为脱敏的 `DUCKAKI_INTERNAL`，检查宿主仍可运行后续查询。验证缺省、NULL、非法来源、宿主禁网、分页中断以及零行和跨向量批次。禁网和非法参数由 loopback 请求计数证明零请求。
- 原生 V2 产物须通过与 1.5.x 相同的离线 fixture 和现有 Python 测试，官方 CLI 在匹配平台按发布流程安装并加载。继续保留已验证的 macOS ARM64 目录探针作为研究证据，以完整行情及宿主门禁的回归结果判定迁移完成。

## Implementation Order and Evidence

| 顺序 | 交付边界 | 继续前必须取得的证据 |
| --- | --- | --- |
| 1 | 001 入口迁移至原生 V2，保留 1.5.x 绑定与 panic 隔离 | 四个基线版本 `make test_offline` 通过。v2.0.0 官方 CLI 安装并查询现有目录，v1.5.5 拒绝 V2 产物。v1.5.4 和 v2.0.0 注入 panic 返回 `DUCKAKI_INTERNAL`，同一宿主完成后续查询 |
| 2 | 发布流水线 + README 安装（用现有 001 功能做 dispatch 预演，版本串 `v0.0.0-dry-run`） | 预演 16 组合通过、34 个资产、`SHA256SUMS` 通过；`fail_combo` 预演无 `release-assets`、无 Release；Linux glibc ≤2.28 |
| 3 | 复权 + 股票段扩展 | 离线 fixture 全覆盖；SC-005 兼容；G2：三口径参考样本一致，sh/sz/bj 各一只可取 |
| 4 | 标的列表 | 多页故障 fixture 全覆盖；G2：Σ行 == total、剔除清单、≤180 s |
| 5 | 正式 tag 发布 | prerelease tag 公开 34 个资产；四平台按 README 安装成功（SC-001）；重复发布被拒（SC-003） |

先做流水线、后加功能：发布能力（US1/US2，P1）不依赖数据功能，可以先用现有 001 功能演练；后续每个数据功能合入后，预演会自动覆盖 16 个组合。

## Validation Coverage

| 需求 | 设计位置 | 主要验收 |
| --- | --- | --- |
| FR-001、FR-006、FR-009 | R10 tag 规则、Makefile `EXTENSION_VERSION` | `tests/release` 单测；冒烟门禁 5；SC-002 |
| FR-002–FR-005、FR-010、FR-011 | release 合同：矩阵、门禁、聚合、发布 | quickstart §7–8；SC-002/003 |
| FR-007、FR-008 | release 合同：资产 | 聚合哈希一致性；`SHA256SUMS` 篡改失败 |
| FR-012 | README、`docs/releases.md` | SC-001 四平台按文档安装 |
| FR-013–FR-017 | sql 合同 `adjust`、eastmoney fqt 映射 | quickstart §2；SC-004/005/007 |
| FR-018–FR-020 | sql 合同 `aki_stock_list`、段表 | quickstart §3；SC-006/007 |
| FR-025、FR-026 | 共享 kline、能力表 | quickstart §5；SC-007/008 |
| FR-027、FR-028 | fixture 增补、G2 记录、文档同步 | `make test_offline`；验收文档 |

## Risks

| 风险 | 影响 | 处理 |
| --- | --- | --- |
| macos-14 将于 2026-11-02 退役 | 现有 `test.yml` 会失效 | 本 feature 改为 `macos-15` |
| Intel macOS runner 将于 2027 秋停止 | osx_amd64 无法原生验证 | 届时重新决策；不改为未测试的交叉编译发布 |
| GitHub JS actions 在 arm 版 manylinux 容器中的兼容性 | linux_arm64 作业失败 | 首次预演确认；不兼容则在容器外 checkout 后挂载工作区 |
| 来源分页期间 total 变化或限流 | 列表读取失败 | 按合同整批失败，用户重试；不加自动重试 |
| `fqt` 语义由来源变更 | 复权数据错位 | G2 参考样本回归；列在已知限制中 |

## Complexity Tracking

没有 constitution 原则需要豁免。下列选择偏离了"直接复用上游"，在此说明理由：

| 选择 | 必要原因 | 被否决的更简单方案 |
| --- | --- | --- |
| 自建发布 workflow | 官方分发工作流对 C API 扩展不切换 DuckDB 版本，跳过 linux_arm64 测试，并交叉编译未测试的 osx_amd64 | 复用 `_extension_distribution.yml` |
| 按版本提交锁文件 | crate 的 `=` pin 无法共存，CI 临时解析又不可复现 | cargo features；CI 中 `cargo add` 不锁定 |
| 列表多页请求 | 服务端 `pz` 硬上限 100 | 单请求大 `pz`（会被静默截断） |

## Planning Completion

已运行 setup-plan.sh，读取 spec、constitution 和模板。通过两路调研（来源探测、发布工具链）汇总出 research.md，并生成 data-model、三份合同和 quickstart；Phase 1 后复查一致。调研修正了 spec 中的来源口径标识、列表退市股票、FR-019 排除规则、SC-005 和 SC-006。用户后续撤回 ETF/index 范围，因为 Eastmoney 历史 `f56/f57` 原始字段证据不可得；来源映射未核验，研究记录仅保留为历史材料。`.specify/extensions.yml` 不存在，before_plan/after_plan 均无 hook。
