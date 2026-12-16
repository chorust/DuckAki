# SQL 接口合同 / 002

在 [001 SQL 合同](../../001-financial-data-access/contracts/sql.md) 上扩展。001 的执行和等待合同、错误分类、外部访问检查、快照与兼容边界对本文件所有入口同样适用，除非下文另行声明。列定义见[数据模型](../data-model.md)。

## 通用参数规则

- `source`：必填命名参数，当前唯一值 `eastmoney`；遗漏/NULL/其他值 → `DUCKAKI_INVALID_ARGUMENT`，请求 0 次。
- `symbol`：小写前缀 + 6 位数字，必须落在股票日线支持的 A 股代码段（[data-model §2](../data-model.md#2-证券代码-securitycode)）。错误信息列出允许的市场前缀和代码段。
- 日期：同 001，非 NULL、有限、start ≤ end、两端包含、≤366 自然日；超限 → `DUCKAKI_LIMIT_EXCEEDED`，请求 0 次。
- `adjust`：可选命名参数，仅股票日线注册；`none` | `qfq` | `hfq`，省略 = `none`；NULL、空串、大写或其他值 → `DUCKAKI_INVALID_ARGUMENT`，请求 0 次，错误列出三个允许值。

## aki_stock_daily（扩展）

```text
aki_stock_daily(symbol VARCHAR, start_date DATE, end_date DATE,
                source = <VARCHAR>, adjust = <VARCHAR>) → TABLE
```

- 输出 12 列与 001 相同、顺序不变。
- 股票段扩展为 `sh` 600/601/603/605/688/689、`sz` 000/001/002/003/300/301/302、`bj` 920。`bj` 旧段（43/83/87/88）拒绝并提示已切换为 92xxxx。
- `adjustment` = 请求口径；`qfq` 下零/负的有限价格原样返回；`volume_shares`、`amount` 三口径相同。
- 兼容：不传 `adjust` 的 `sz000001` 查询结果、类型、错误与 001 相同。

## Scope update

ETF/index daily SQL interfaces were removed from product scope at the user's direction because historical Eastmoney `f56/f57` raw field evidence was unavailable. No source mapping or unit conversion was verified. The historical SSE/Eastmoney notes remain in [research.md](../research.md) as research only.

## aki_stock_list（新增）

```text
aki_stock_list(source = <VARCHAR>) → TABLE (
    symbol VARCHAR, name VARCHAR, exchange VARCHAR,
    source VARCHAR, fetched_at TIMESTAMPTZ
)
```

- 无位置参数。全部列逻辑非空。
- 一次扫描执行多次串行分页请求（001 “每扫描最多一个逻辑请求”对本入口不适用）；全部页取得、完整性核对、排除规则应用后才输出。
- 上限（本入口专用，替代 001 的单次限额）：页数 ≤100；原始行 ≤10 000；每页解码正文 ≤64 KiB；响应头 ≤32 KiB；整次总 deadline 180 s，DNS/连接各 5 s 计入总预算；无应用层重试、无重定向。超限 → `DUCKAKI_LIMIT_EXCEEDED`；deadline → `DUCKAKI_SOURCE_ACCESS`（timeout）。
- 完整性失败（total 变化、Σ原始行 ≠ total、重复、坏字段、市场号与段矛盾）→ `DUCKAKI_SOURCE_DATA`，不输出部分列表。
- 排除规则：完整性核对后，代码不在股票段表内的原始行被剔除（当前已知：北交所定向可转债 810xxx、已换码旧代码 83x/87x/43x）。
- 覆盖范围：来源某一时点的快照，含来源仍列出的退市/停止交易股票；不提供在市状态。
- 用户取消：在页与页之间检查宿主中断，在途请求最多等待其剩余 deadline，最终查询失败。

## aki_datasets（结构不变，内容扩展）

列与 001 相同。行集合等于当前产品实际注册的股票日线与股票列表入口（[data-model §6](../data-model.md#6-能力目录-capability结构不变)）。

## 错误合同增补

| 类别 | 新增情况 | 请求/结果 |
| --- | --- | --- |
| DUCKAKI_INVALID_ARGUMENT | 非法 `adjust`；代码段不属于该入口；bj 旧段 | 请求 0 次 |
| DUCKAKI_SOURCE_DATA | envelope `code`/`market` 与请求不一致；列表 total 不一致/行数不符/重复/市场号与段矛盾；来源对口径返回 rc≠0 | 整批失败 |
| DUCKAKI_LIMIT_EXCEEDED | 列表页数/行数/每页正文超限 | 不输出部分列表 |
| DUCKAKI_INTERNAL | 回调内 panic（所有受支持的 DuckDB 版本一致由扩展自身捕获） | 脱敏报错，宿主可用 |

## 已知限制（须写入用户文档）

- 复权口径来自来源，扩展不重算；来源响应不带口径标识，无法核对。前复权历史价格随后续分红送转变化，复现需保存当次结果与 `fetched_at`。
- 标的列表不是在市清单；读取约需数十秒到 3 分钟，建议物化后反复使用。
