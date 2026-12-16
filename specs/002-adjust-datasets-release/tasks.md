# Tasks: 复权行情、新数据集与 GitHub Release 发布

**输入**：[规格](spec.md)、[实施计划](plan.md)、[研究](research.md)、[数据模型](data-model.md)、[SQL 合同](contracts/sql.md)、[来源合同](contracts/eastmoney.md)、[发布合同](contracts/release.md)、[验收指南](quickstart.md)。

任务按依赖排序。`[P]` 表示可与同一阶段中已具备前置条件的工作并行。验收任务使用规格要求的测试与证据。V1/V2 绑定、四版本 macOS arm64 离线回归和 v2.0.0 官方 CLI 本机冒烟已完成；完整 16 组合构建/发布验收仍未完成。用户已撤回 ETF/index 范围，因为 Eastmoney 历史 `f56/f57` 原始字段证据不可得，来源映射未核验。

## Phase 1：构建配置

- [ ] T001 在 `Cargo.toml` 和 `Makefile` 配置互斥的 V1/V2 构建，保持 v1.5.5 默认路径。v2.0.0 固定 `duckdb-neo =0.20000.0`、`duckdb-loadable-macros =1.20000.0` 和 Python `duckdb==2.0.0`，各构建共用目标版本及 ABI 选择。
- [ ] T002 在 `release/duckdb/v1.5.4/Cargo.lock`、`release/duckdb/v1.5.6/Cargo.lock`、`release/duckdb/v2.0.0/Cargo.lock` 固定非默认版本依赖，使四个版本均可复现 `cargo --locked` 构建。

## Phase 2：基础迁移与回归

- [ ] T003 在 `src/lib.rs`、`src/bindings_v2.rs` 接入 `duckaki_init_c_api_v2`，从现有能力定义注册 `aki_datasets()`。保持 V1 入口和 V1 构建可用。
- [ ] T004 在 `src/bindings_v2.rs` 迁移 `aki_stock_daily()`，复用 `src/core.rs` 和 `src/eastmoney.rs` 的行情处理，保持现有命名参数、结果类型和顺序。bind 与 init 都检查宿主外部访问设置，并保持原有取消与超时行为。
- [ ] T005 在 `src/bindings.rs` 和 `src/bindings_v2.rs` 隔离回调 panic，将其转换为脱敏的 `DUCKAKI_INTERNAL`，确保引擎仍可处理后续查询。
- [ ] T006 在 `tests/integration/test_sql.py` 和 `test/sql/host.test` 验证 V1/V2 的显式来源、NULL 与缺省参数语义、禁网及非法参数零请求、空结果与跨批次输出、回调 panic 后同一连接可用。
- [ ] T007 使用 `Makefile` 在四个基线版本运行现有离线回归，并在 `docs/validation/release-check.md` 记录结果。用官方 v2.0.0 CLI 加载完整 `osx_arm64` V2 产物，查目录与行情 fixture，并确认 v1.5.5 拒绝该 V2 产物。

## Phase 3：US1 从 GitHub Release 安装匹配扩展（P1）

**独立验收**：用一个匹配的官方 CLI 和候选资产，按 README 下载、校验、安装、加载，查询离线目录和扩展版本。对同一包做篡改校验及跨版本加载拒绝，首发后按矩阵逐组合确认十分钟安装目标。

- [ ] T008 [P] [US1] 在 `README.md` 写明版本和平台发现、哈希校验、gzip 解压为标准文件名、本地安装和加载、未签名配置及源码备选。说明仓库 URL、ZIP 和带版本名的资产 URL 不能直接用于 `INSTALL`。
- [ ] T009 [P] [US1] 在 `Makefile` 增加发布版本覆盖 `EXTENSION_VERSION`，使候选包加载后报告对应扩展 tag，并保持本地开发的版本回退。
- [ ] T010 [US1] 在 `docs/validation/distribution.md` 记录 README 安装演练、完整性失败和不匹配加载结果。先用 US2 生成的候选资产演练，正式验收以 T036 的公开资产为准。

## Phase 4：US2 自动生成并发布完整矩阵（P1）

**独立验收**：以现有数据集完成 16 组合预演，候选资产共 34 个且哈希一致。指定一组合失败时无聚合产物和公开 Release。预发布 tag、重复 Release 拒绝与正式安装在最终阶段核验。

- [ ] T011 [P] [US2] 在 `release/runtimes.json` 固定 4 × 4 组合的 Rust 绑定、原生 runner、Linux glibc 环境、官方 CLI 原始地址和解包后二进制 SHA256。分别登记 1.5.x ZIP、2.0.0 tar.gz，逐项核实来源和支持边界。
- [ ] T012 [P] [US2] 在 `tests/release/test_release_tools.py` 编写发布合同测试，覆盖 tag 与项目版本匹配、预发布、矩阵身份、缺失或重复组合、哈希错配、包结构及拒绝覆盖现有 Release。
- [ ] T013 [US2] 在 `scripts/release_tools.py` 实现 tag 校验、矩阵生成和 ZIP/tar.gz 官方运行包读取，下载、解包或哈希失败均中断。
- [ ] T014 [US2] 在 `scripts/release_tools.py` 实现官方 CLI 冒烟与 ZIP/gzip 打包。核对引擎、平台、ABI、扩展版本、目录和请求前错误；验证结果和源码身份写入清单，ZIP 带许可证。
- [ ] T015 [US2] 在 `scripts/release_tools.py` 实现聚合及发布前检查。核对组合完整性、身份及 ZIP/gzip 的二进制一致性，生成 `manifest.json` 与 `SHA256SUMS`，拒绝已有 Release 或草稿。
- [ ] T016 [US2] 在 `.github/workflows/release.yml` 接入 tag、预演、原生矩阵、离线门禁、冒烟、聚合和发布。只有 publish job 有写权限，草稿上传后校验资产名和哈希再公开；失败保留现场，预演支持 `fail_combo`。
- [ ] T017 [P] [US2] 更新 `.github/workflows/test.yml` 的 runner 与发布契约 PR 检查；在 `docs/releases.md` 写明发布矩阵、资产结构、触发、预演、草稿与恢复流程。
- [ ] T018 [US2] 按 `specs/002-adjust-datasets-release/quickstart.md` 运行发布工具回归和 GitHub 成功/失败预演，将 16 组合、34 资产、哈希校验、无 Release 和故障组合的证据记入 `docs/validation/release-check.md`。

## Phase 5：US3 股票前复权和后复权（P2）

**独立验收**：同一除权区间三种口径与来源样本逐行一致，省略参数维持 001 结果，负价样本正常返回，非法口径零请求。

- [ ] T019 [P] [US3] 在 `tests/integration/test_sql.py`、`tests/fixtures/stock_daily_adjustments.json` 添加三口径、含除权事件区间、前复权负价、默认结果兼容、错误口径与请求计数回归。
- [ ] T020 [US3] 在 `src/core.rs` 定义复权口径及日线种类，在 `src/eastmoney.rs` 将请求口径映射到 `fqt` 并复用行解析、回显及批次校验。保留有限零价和负价，由请求口径标注结果。
- [ ] T021 [US3] 在 `src/bindings.rs`、`src/bindings_v2.rs` 接通 `adjust` 和口径输出，保持已有列顺序及日期、来源和宿主门禁。
- [ ] T022 [US3] 使用 `tests/live/smoke.sql` 核对三种口径及成交量/额，记录样本、参数、版本和观测时点到 `docs/validation/g2-source.md`。在 `docs/spec.md` 和 `docs/examples.sql` 写明复权语义及前复权的可复现限制。

## Phase 6：US4 A 股标的列表与股票代码覆盖（P2）

**独立验收**：可读取全量列表，原始行数与 `total` 相同，沪深北各一只代码可读日线。分页中途失败应整批报错，非法股票代码零请求。

- [ ] T023 [P] [US4] 在 `tests/integration/test_sql.py` 和 `tests/fixtures/stock_list_pages.json` 覆盖完整分页、页数及记录上限、超时、返回 total/末页不符、重复及缺失字段、途中失败、名称原样保留和排除规则。
- [ ] T024 [US4] 在 `src/core.rs` 实现沪深北股票代码段、市场前缀及旧段排除规则；在 `src/eastmoney.rs` 实现 clist 分页、完整性核对、请求限额、取消、统一时间和错误分类。
- [ ] T025 [US4] 在 `src/bindings.rs`、`src/bindings_v2.rs` 注册 `aki_stock_list()`，更新 `test/sql/stock_daily.test` 中固定旧代码范围的断言。保留股票代码段校验及宿主外部访问约束。
- [ ] T026 [US4] 使用 `tests/live/smoke.sql` 对照完整列表及沪深北抽样，记录声明总量、实际原始行数、排除明细、耗时和三市场查询结果到 `docs/validation/g2-source.md`。验收后在 `src/core.rs` 启用能力和目录登记。

## Scope change: ETF/index withdrawn

The user withdrew ETF/index daily data from scope because historical Eastmoney `f56/f57` raw field evidence was unavailable. No source mapping was verified. The former US5 and T027–T031 implementation tasks are removed; SSE/Eastmoney history remains research evidence only in `research.md`.

## Phase 7：交叉验收及正式发布

- [ ] T032 [P] 在 `docs/spec.md`、`docs/examples.sql`、`docs/roadmap.md` 同步当前支持的 SQL 合同、上限、股票代码范围、股票单位和 P4 已交付范围；说明 ETF/index 仅作为历史研究，来源映射未核验。
- [ ] T033 使用 `test/sql/datasets.test` 和 `tests/integration/test_sql.py` 验证股票日线与股票列表在禁网/无效参数场景零请求，目录连续五次均在两秒内返回且与可调用入口一致；执行 `Makefile` 的离线回归并记录到 `docs/validation/acceptance.md`。
- [ ] T034 按 `specs/002-adjust-datasets-release/quickstart.md` 对当前产品范围重跑 16 组合发布预演和故障注入，更新 `docs/validation/release-check.md`，确认当前范围的验收证据齐备；不得将已撤回 ETF/index 的来源映射表述为通过。
- [ ] T035 由维护者按 `docs/releases.md` 确认 `Cargo.toml` 版本与 tag 一致，再推送预发布 tag。验证 `.github/workflows/release.yml` 成功公开 34 个资产；重跑同一 tag 被拒并保留原资产。在 `docs/validation/release-check.md` 记录 tag、提交和工作流证据。
- [ ] T036 在 `docs/validation/distribution.md` 记录 16 组合各自从公开 Release 下载、校验、安装和加载的结果、耗时及扩展版本。分别验证两个方向的 1.5.x / v2.0.0 错配、篡改包校验失败及未开启未签名加载时的拒绝。

## 依赖与并行机会

- T001 → T002 → T003–T007；基础通过后展开各故事。US1 的 README 和版本覆盖可并行，US1 安装证据 T010 依赖 US2 提供候选资产，最终以 T036 收口。
- US2 运行包清单 T011 和发布工具测试 T012 可并行，随后执行 T013–T016。T017 可与工具实现并行。T018 同时依赖 T016、T017 及 US1 的版本覆盖 T009。
- US3 的 fixture T019 可在复权实现期间独立准备，执行验收依赖 T020、T021；US4 的分页 fixture T023 不依赖 US3 代码，US4 的股票段接入使用 US3 的共享行情模型。
- 涉及同一 `src/core.rs`、两个 SQL 绑定或集成测试文件的改动顺序合入。T033、T034 依赖各故事实现与验收，T035 由维护者触发并依赖最终预演，T036 依赖成功发布。

## 实施策略

先交付完整的 001 原生 V2 迁移和四版本离线验证。首个可演示增量为 US1 + US2，用现有数据集在完整矩阵预演安装与失败门禁。再完成股票复权和标的列表接口及其验收。最终对同一候选提交重跑完整矩阵，维护者完成预发布与公开安装验收。
