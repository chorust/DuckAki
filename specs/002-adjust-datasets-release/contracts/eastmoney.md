# eastmoney 适配器协议 / 002

扩展 [001 适配器合同](../../001-financial-data-access/contracts/eastmoney.md)，仅说明当前支持的股票日线和股票列表。001 的固定 HTTPS、TLS 校验、禁止重定向、非 2xx 失败、无凭据/cookie/`ut` 等规则不变。用户已撤回 ETF/index 日线范围，因为 Eastmoney 历史 `f56/f57` 原始字段证据不可得；相关来源映射未核验。历史观察见 [research.md](../research.md)。

## kline（股票日线）

Endpoint 不变：`https://push2his.eastmoney.com/api/qt/stock/kline/get`。

| 参数 | 值 |
| --- | --- |
| secid | `<市场号>.<6 位数字>`；市场号 sh→1，sz/bj→0 |
| beg / end | YYYYMMDD，两端包含，本地再次过滤 |
| klt | 101 |
| fqt | none→0、qfq→1、hfq→2 |
| fields1 | f1,f2,f3,f4,f5,f6 |
| fields2 | f51,f52,f53,f54,f55,f56,f57,f58,f59,f60,f61,f116 |

Envelope：`rc` 为整数 0；`data` 为对象；`data.code` == 请求 6 位数字；`data.market` == secid 市场号；`klines` 为数组。不满足 → 来源数据错误。`dktotal`、`preKPrice`、`name` 不参与校验或输出。

行格式同 001（11 字段）。位置 2–5 为价格，位置 6 为来源成交量“手”，位置 7 为成交额（元）。股票 `volume_shares` 按 001 合同以“手”×100 输出；复权只改变位置 2–5（及不输出的 8–10），位置 6、7 三口径相同。价格不施加正数校验。

## clist（A 股列表）

Endpoint：`https://push2.eastmoney.com/api/qt/clist/get`。

| 参数 | 值 |
| --- | --- |
| pn | 1, 2, …, ceil(total/100) |
| pz | 100（服务端硬上限） |
| po | 1 |
| np | 1 |
| fltt | 2 |
| invt | 2 |
| fid | f12（按代码排序，翻页稳定） |
| fields | f12,f13,f14 |
| fs | `m:0+t:6,m:0+t:80,m:1+t:2,m:1+t:23,m:0+t:81+s:2048` |

每页：`rc`=0；`data` 为对象；`data.total` 为正整数且等于第 1 页值；`data.diff` 为数组，每项对象含 `f12`（6 位数字字符串）、`f13`（整数 0/1）、`f14`（非空字符串）。非最后一页必须恰好 100 行，最后一页 = total − 100×(页数−1)。

全部页之后：Σ行 == total；`(f13,f12)` 唯一；交易所推导：`f13=1` + 沪段 → sh；`f13=0` + 深段 → sz；`f13=0` + 920 → bj；`f12` 属于股票段但与 `f13` 矛盾 → 失败；`f12` 不属于任何股票段 → 剔除。

上限与 deadline 见 [sql.md](sql.md#aki_stock_list新增)。页间无人为延迟、无并发、无重试。

## 验证集增补

合成 fixture（不依赖公网）：
- kline：三口径同日（含 qfq 负价、零价）；sh/sz/bj 各一；envelope `code`/`market` 不符；`rc=102`。
- clist：2–3 页正常；末页行数不符；某页 total 变化；重复键；`f12` 非 6 位；`f14` 空；`f13` 与段矛盾；810xxx/83x 被剔除；名称特殊字符原样；页数/行数/正文超限；第 2 页 HTTP 429；第 2 页正文中断；deadline 在页间到期；取消在页间生效。
- 请求计数：参数非法与外部访问禁用时 0 次；列表请求次数 == 页数。

真实来源核验（G2，单独触发，记录时间/参数/版本/摘要，不提交原始行情）：
- sz000001 2024-06-10..20 三口径与同一时点参考样本逐行一致；1991 年 qfq 负价出现；
- sh/sz/bj 各一只股票日线可取；
- 列表一次完整读取：Σ原始行 == total、剔除行清单、耗时。
