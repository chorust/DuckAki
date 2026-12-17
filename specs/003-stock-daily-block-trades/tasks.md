---
description: "Implementation tasks for Tencent A-share daily bars and Eastmoney individual block trades"
---

# Tasks: 腾讯 A 股日线与个股大宗交易

**Input** [规格](spec.md) · [实施计划](plan.md)

**Prerequisites** [上游研究](research.md) · [数据模型](data-model.md) · [SQL 合同](contracts/sql.md) · [来源合同](contracts/sources.md) · [验收指南](quickstart.md)

**Tests** 依照规格的独立验收场景与计划中的回归要求，为新入口补充离线测试与真实来源核验。用现有 Rust 单测、SQLLogicTest、Python loopback 夹具和发布冒烟验证。

**Organization** 每个用户故事独立验收。新增组合各自通过其真实来源门槛后才启用默认交付。

## Format: `TNNN [P?] [USn?] Description`

`[P]` 表示在所列前置任务完成后，该任务可与同组的其他 `[P]` 任务并行。任务中的文件路径相对于仓库根目录。

## Phase 1: Setup

**Purpose** 准备与目标宿主对应的现有构建环境。

- [X] T001 按 `specs/003-stock-daily-block-trades/quickstart.md` 用 `Makefile` 配置 DuckDB v1.5.5 开发构建，确认 `rust-toolchain.toml`、`extension-ci-tools/` 子模块、Python 环境与相应 CLI 版本可用。后续切换宿主版本时顺序配置构建目录。

## Phase 2: Foundational

**Purpose** 两项数据能力共用的传输、请求规则、交付开关与发布校验。

- [X] T002 [P] 将 `src/eastmoney.rs` 的有界同步 HTTP 与 deadline 检查提取到 `src/source_http.rs`，在 `src/lib.rs` 声明模块。支持明确的来源标识和按请求设置限额。沿用 TLS、无重定向与无应用层重试的策略，保留既有东方财富日线和列表的各自限额及 loopback 行为。
- [X] T003 [P] 在 `Cargo.toml`、`release/duckdb/v1.5.4/Cargo.toml`、`release/duckdb/v1.5.5/Cargo.toml`、`release/duckdb/v1.5.6/Cargo.toml`、`release/duckdb/v2.0.0/Cargo.toml` 定义 `delivered-tencent-daily` 和 `delivered-eastmoney-block-trades`。使 `test-support` 能覆盖两组合，普通构建默认沿用现有组合，待各自核验后再更新默认配置。
- [X] T004 在 `src/core.rs` 复用现有日期校验，提取两入口共同的有限日期及 1–366 自然日规则。按入口验证显式来源，目录标识使用 `(dataset, source)`。保留 `aki_stock_list()` 的东方财富来源限制及现有 `DUCKAKI_*` 分类。对应 FR-001、FR-009、FR-010。
- [X] T005 在 `scripts/release_tools.py` 和 `tests/release/test_release_tools.py` 将发布冒烟的预期与实际值改成逐一比较 `(dataset, function_name, source)`。同名日线入口的不同来源各有禁网和无效参数检查。覆盖只启用其中一个组合、两个组合均启用及缺行、重复行的回归，保留既有发布产物验收流程。

## Phase 3: User Story 1 - 显式选择腾讯读取 A 股日线 (Priority: P1)

**Goal** 用户可从现有 12 列日线入口显式选择腾讯，取得沪深京覆盖、可辨认来源及正确复权口径的结果。

**Independent Test** 对计划中的六个代码段样本查询三种口径。逐值对照除权窗口、量额和日期边界。用 loopback 证明腾讯回落到普通日线时，复权请求整批失败。 [样本矩阵](research.md#r2-腾讯数据单位与取样)

### Tests for User Story 1

- [X] T006 [P] [US1] 在 `tests/fixtures/tencent_daily.json` 准备腾讯合成响应，覆盖三种口径、`sh688`、`sh689` 与其他代码的数量映射、有限负复权价、重复日线日期、上市前空表与含糊空响应、身份不匹配、满 640 根但覆盖不足、区间前回看及结束日越界。保留普通 `day` 回应复权请求的反例。
- [X] T007 [P] [US1] 在 `test/sql/stock_daily.test` 验证腾讯来源的 12 列签名、三种口径的绑定、非法来源和复权参数、单日及 366／367 日边界。通过绑定测试与参数拒绝覆盖，避免依赖公网。
- [X] T008 [US1] 扩展 `tests/integration/test_sql.py` 的现有 loopback 测试服务器与夹具接入。核对腾讯请求一次、实际查询日期和口径、标的与结果单位、正常空批、错误分类、30 秒预算及取消时零部分结果。验证 `DESCRIBE` 与普通 `EXPLAIN` 零请求，以及东方财富日线和列表的原有查询。

### Implementation for User Story 1

- [X] T009 [US1] 在 `src/tencent.rs` 实现固定 HTTPS 日线适配器与解析单测，在 `src/lib.rs` 声明模块并在 `src/core.rs` 接入日线来源选择及候选目录组合。核对请求标的和实际口径键，按 640 根回看语义检查覆盖，验证完整原始批后裁剪起始日。复用 `DailyRecord`、`FetchBatch` 和批次时间，按代码段转换量额，缺失与错误按来源合同处理。对应 FR-001 至 FR-003、FR-009、FR-010。
- [X] T010 [P] [US1] 在 `src/bindings.rs` 接入同一日线来源分发，保留 V1 的参数解析、bind 零网络、执行复检、12 列写出与 panic 隔离。未启用的腾讯来源在访问前拒绝。
- [X] T011 [P] [US1] 在 `src/bindings_v2.rs` 接入同一日线来源分发，保留 V2 的参数解析、bind 零网络、执行复检、12 列写出与 panic 隔离。未启用的腾讯来源在访问前拒绝。
- [X] T012 [US1] 按 `specs/003-stock-daily-block-trades/quickstart.md` 运行腾讯定向 Rust、SQLLogicTest 和 loopback 集成用例，在 V1 与 V2 验证 `src/tencent.rs` 及两套入口。记录原有东方财富查询的兼容性和来源异常时整次查询失败的结果。
- [X] T013 [US1] 执行 `specs/003-stock-daily-block-trades/research.md` 中的腾讯真实核验矩阵并在 `docs/validation/g2-source.md` 记录证据及结论。覆盖六段量额对照、除权三口径、上市前空窗口、换码窗口和 366 日跨年覆盖。保留请求、获取 UTC 时间、响应哈希及交易所参照。复权回落应触发 `DUCKAKI_SOURCE_DATA`。对应 FR-004、SC-001。
- [X] T014 [US1] T013 核验通过后，在 `Cargo.toml`、`release/duckdb/v1.5.4/Cargo.toml`、`release/duckdb/v1.5.5/Cargo.toml`、`release/duckdb/v1.5.6/Cargo.toml`、`release/duckdb/v2.0.0/Cargo.toml` 启用腾讯日线默认交付，并用 `scripts/release_tools.py` 冒烟确认新目录组合和实际调用权限一致。

**Checkpoint** 腾讯日线在两套绑定完成定向回归，量额和复权口径通过真实来源核验，普通构建能按显式来源读取。

## Phase 4: User Story 2 - 查询个股大宗交易并关联日线 (Priority: P2)

**Goal** 用户按沪深 A 股标的及日期区间查询东方财富逐笔大宗交易，保留真实成交重数并关联日线。

**Independent Test** 对 `sh688981` 与 `sz000001` 的所选成交窗口逐笔对照交易所披露，并用同标的同日的东方财富日线验证关联。对多段、单日超页及无成交窗口分别验证结果。 [两市对照](research.md#r4-大宗交易单位记录重数与零记录)

### Tests for User Story 2

- [X] T015 [P] [US2] 在 `tests/fixtures/eastmoney_block_trades.json` 新增脱敏或合成报表响应，覆盖单页、多段、同字段成交、空结果、非法空标记、越界、页元数据矛盾、子段笔数漂移和单日超页。构造超过一个 DuckDB 输出向量的合成数据。
- [X] T016 [P] [US2] 在 `test/sql/stock_block_trades.test` 覆盖固定 11 列签名、来源必填、沪深标的限制、日期边界、未知复权参数和禁止外部访问。
- [X] T017 [US2] 用 `tests/integration/test_sql.py` 的 loopback 服务验证实际发送的证券类型、市场代码、闭区间与分段参数，测试有界取数、坏页整批失败、取消、多向量输出、同字段成交重数及和东方财富日线的关联。

### Implementation for User Story 2

- [X] T018 [US2] 在 `src/core.rs` 增加大宗交易请求及结果模型、候选目录组合和批次约束。复用日期及沪深代码校验，仅接受符合合同的沪深 A 股及显式 `eastmoney`，包括拒绝 `sh689` 存托凭证。成交量为股、金额为人民币元、折溢价为有符号比例，批次时间一致。对应 FR-005、FR-006、FR-009。
- [X] T019 [US2] 在 `src/eastmoney_block.rs` 实现东方财富报表适配器与解析单测，在 `src/lib.rs` 声明模块。按闭区间请求第一页，当来源报告多页时二分日期并校验父子计数，验证每一段标的、日期、字段及页元数据。只采纳完整叶段，保留重数，落实 63 请求、4,096 记录、头与正文上限和单日超页失败规则。对应 FR-007、FR-010。
- [X] T020 [P] [US2] 在 `src/bindings.rs` 注册受交付开关控制的 `aki_stock_block_trades`，实现 V1 参数和宿主设置检查、整批取数后扫描、可空字段和多向量输出。
- [X] T021 [P] [US2] 在 `src/bindings_v2.rs` 注册受交付开关控制的 `aki_stock_block_trades`，实现 V2 参数和宿主设置检查、整批取数后扫描、可空字段和多向量输出。
- [X] T022 [US2] 按 `specs/003-stock-daily-block-trades/quickstart.md` 运行大宗交易定向 Rust、SQLLogicTest 和 loopback 集成用例，在 V1 与 V2 验证分段完整性、重复成交、错误分类和日线关联。核对每个失败场景均返回零部分数据。
- [X] T023 [US2] 按 `specs/003-stock-daily-block-trades/quickstart.md` 实查沪深样本、同属性真实多笔、无成交窗口和分段样本。在 `docs/validation/g2-source.md` 记录样本、原始响应哈希、交易所对照与日线关联结果。逐值核对量额、折溢价及可空字段的来源缺失表示。对应 FR-008、SC-002。
- [X] T024 [US2] T023 核验通过后，在 `Cargo.toml`、`release/duckdb/v1.5.4/Cargo.toml`、`release/duckdb/v1.5.5/Cargo.toml`、`release/duckdb/v1.5.6/Cargo.toml`、`release/duckdb/v2.0.0/Cargo.toml` 启用大宗交易默认交付，并用 `scripts/release_tools.py` 冒烟确认新目录组合与表函数注册一致。

**Checkpoint** 大宗交易在两套绑定完成定向回归，与两市披露及现有东方财富日线完成实查对照。可独立启用该组合。

## Phase 5: User Story 3 - 离线发现可用的来源和数据集 (Priority: P3)

**Goal** 用户在无网络时看到实际可调用的组合，关闭外部访问后每个联网入口均在请求前拒绝。

**Independent Test** 用普通构建的不同交付组合验证离线目录和有效入口之间一一对应。禁网下目录在 2 秒内返回，所有已启用联网组合零请求并报对应错误。 [目录与禁网验收](quickstart.md#4-离线发现与来源禁用)

- [X] T025 [P] [US3] 在 `test/sql/datasets.test` 按 `(dataset, source)` 检查目录固定四列、集合与唯一性，同一个 `stock_daily` 数据集的两个来源各自独立。保留对既有东方财富组合的断言。
- [X] T026 [P] [US3] 在 `test/sql/host.test` 与 `tests/integration/test_sql.py` 扩展禁网、执行复检、离线目录时限和零请求回归。分别覆盖两个新组合以及同一日线入口的东方财富和腾讯来源。对应 FR-009、FR-011、SC-003、SC-004。
- [X] T027 [US3] 按 `specs/003-stock-daily-block-trades/quickstart.md` 和 `scripts/release_tools.py` 对照普通构建的四种开关组合，逐项核对目录行、绑定和调用权限。用隔离检出临时调整 `Cargo.toml` 与匹配宿主的发布 manifest 默认开关，使冒烟读取到与构建一致的配置。对 V1、V2 验证普通产物忽略 `tests/integration/test_sql.py` 中的测试端点变量。对应 FR-011、SC-004。

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T028 [P] 将已通过核验的组合、覆盖市场、单位、空值和失败语义同步到 `README.md`、`README.en.md`、`docs/spec.md` 和 `docs/roadmap.md`。说明 `sh689` 存托凭证的数量含义，以及大宗交易与北交所的范围边界。对应 FR-011。
- [X] T029 [P] 在 `docs/examples.sql` 增加显式选择腾讯来源、物化大宗交易和按标的及交易日关联东方财富日线的例子。文档例子按已核验的组合及样本编写。对应 FR-011。
- [X] T030 按 `specs/003-stock-daily-block-trades/quickstart.md` 运行现有 `Makefile` 离线回归、发布工具回归和匹配 CLI 冒烟，覆盖四个发布宿主版本及既有 v2.0.1 社区兼容路径。在 `docs/validation/acceptance.md` 汇总实际验证的宿主、组合、通过的限额及错误场景、证据链接和仍缺的真实来源验收。对应 SC-001 至 SC-004。

## Dependencies & Execution Order

| 阶段 | 依赖与完成条件 |
| --- | --- |
| Setup | T001 准备匹配开发环境。 |
| Foundational | T002 与 T003 在 T001 后并行。T004 使用共享传输约定及交付配置，T005 依据 T004 的目录及来源规则。 |
| US1 | T005 后，T006、T007 可并行。T008 在 T006 后准备 loopback 证据。T009 依赖 T006–T008。T010、T011 在 T009 后并行，随后按 T012 → T013 → T014 验收与启用。 |
| US2 | T005 后可并行准备 T015、T016。T017 在 T015 后扩展现有 loopback，T018 依赖 T015–T017，T019 依赖 T018。T020、T021 并行后按 T022 → T023 → T024 验收与启用。US2 的日线关联使用现有东方财富日线。 |
| US3 | T025、T026 在相关目录条目及绑定完成后可并行。T027 依赖 T005、T025、T026 和两组合的可测试绑定，以隔离的普通构建覆盖独立开关状态。实际交付的默认组合分别受 T013、T023 的结论约束。 |
| Polish | T028、T029 可并行，依据各组合的实际核验及启用状态。T030 在代码和文档完成后验证本次拟交付组合。 |

跨故事并行时，写 `src/core.rs` 的 T009／T018、写 `src/lib.rs` 的 T009／T019、写同一个绑定文件的 T010／T020 及 T011／T021，以及写 `tests/integration/test_sql.py` 的 T008／T017／T026 要分别串行修改。核验证据可独立采集，写入 `docs/validation/g2-source.md` 时由一处合并。T014 与 T024 分别根据自己的通过证据更新共享 manifest，顺序写入以保留另一组合配置。

| 需求 | 任务与证据 |
| --- | --- |
| FR-001、FR-002、FR-003 | T006–T012，含 12 列、来源、量额、口径和兼容性。 |
| FR-004、SC-001 | T013，真实来源资格。T014 启用。 |
| FR-005、FR-006、FR-007 | T015–T022，逐笔成交、字段、分段完整性及关联。 |
| FR-008、SC-002 | T023，真实来源资格。T024 启用。 |
| FR-009、FR-010、SC-003 | T002、T004、T007–T012、T016–T022、T026、T030，入口参数、禁网、期限、错误、取消和整批失败。 |
| FR-011、SC-004 | T005、T025–T030，离线目录、入口一致性、用户文档和兼容性。 |

## Parallel Execution Examples

| 故事 | 并行任务示例 | 会合点 |
| --- | --- | --- |
| US1 | T006 准备腾讯 fixture，同时 T007 写日线 SQL 契约测试。适配器完成后，T010 与 T011 分别接入 V1、V2。 | T012 验证两套入口。 |
| US2 | T015 准备报表 fixture，同时 T016 写大宗交易 SQL 契约测试。适配器完成后，T020 与 T021 分别接入 V1、V2。 | T022 验证两套入口。 |
| US3 | T025 核对目录集合，同时 T026 在宿主及 loopback 测试核对禁网行为。 | T027 检查组合开关与普通构建。 |

## Implementation Strategy

### MVP First

完成 T001–T014，优先交付可显式选择且通过核验的腾讯日线，沿用现有东方财富日线和列表。对该组合执行 US3 的目录与禁网验收，并同步相应用户文档。

### Incremental Delivery

按 P1、P2、P3 推进可用功能。大宗交易可以通过已有东方财富日线独立验收。某个来源核验缺证时，该组合保持关闭，记录失败样本与缺失证据，其余通过核验的组合可继续。每个普通交付件验收其实际启用的数据集与来源。

### Parallel Team Strategy

共享基础完成后，可并行准备两套来源夹具和 SQL 测试。源适配器、两套绑定、实测记录和默认交付配置分别按上表处理依赖及共享文件。交付校验集中在 Phase 6。
