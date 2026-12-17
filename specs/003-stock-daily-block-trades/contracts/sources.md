# 上游来源合同 / 003

本文件定义待实现的适配器行为。真实可用范围由 [研究与资格矩阵](../research.md)验证，面向用户的接口见 [SQL 合同](sql.md)。

## 腾讯 A 股日线

- HTTPS `GET https://proxy.finance.qq.com/ifzqgtimg/appstock/app/newfqkline/get`。`param=<symbol>,day,<start YYYY-MM-DD>,<end YYYY-MM-DD>,640,<adjust>`，`none` 映射为空后缀。发送原始 JSON 模式，不传 `_var`。仅在真实核验确认需要时接受固定赋值包装并提取 JSON，禁止执行返回脚本。 [上游实现](https://github.com/akfamily/akshare/blob/v1.20.78/akshare/stock/quote/stock_hist_tx.py#L99-L144)
- 验证成功状态、空 `msg`、对象 `data` 和精确请求标的节点。非空行情用 `day`、`qfqday`、`hfqday` 验证 `none`、`qfq`、`hfq`。缺少请求键、只回其他口径，或同时返回互相冲突的行情数组时失败。报价身份如可用，也要与请求代码一致。
- 已观察到两种合法零输出。其一为通过验证的对应口径数组只含区间以前的行。其二为成功响应的 `day:[]` 且存在完整、匹配的 `qt` 身份，来源核验将该形状限定为无行情。空身份、空 `data`、非空错误消息，以及冲突的非空序列均失败。
- 一次逻辑请求最多 640 根，沿用 32 KiB 头和 1 MiB 解码正文限额。先验证原始行字段、严格递增的唯一交易日和结束日上界，再丢弃开始日前的行。若填满 640 根且最早行仍晚于开始日，报覆盖不明。短页若从请求起始日之后开始，须先在开放验收中通过上市边界及跨年拆分比对，确认该形状表示已经取得来源可用的较早历史。无独立交易记录证据时，无法仅从日期间隔区分停牌与来源内部遗漏。
- 日 K 数组按 `0=日期,1=开,2=收,3=高,4=低,5=量,8=额` 解析。字段不足、非有限数值、无证据的缺失、变换后的非整数数量和溢出失败。原始成交额万元乘 10,000。`sh688` 和 `sh689` 的量保留为股或存托凭证计数，其余已支持代码按手乘 100。量的十进制定点转整数验证复用现有思路，避免先转浮点再取整。 [字段定义](https://github.com/akfamily/akshare/blob/v1.20.78/akshare/index/index_stock_zh.py#L318-L344)

## 东方财富个股大宗交易

- HTTPS `GET https://datacenter-web.eastmoney.com/api/data/v1/get`，`reportName=RPT_DATA_BLOCKTRADE`，`source=WEB`，`client=WEB`，`pageNumber=1`，初始请求 `pageSize=100`。按 `TRADE_DATE,DAILY_RANK` 升序请求。后者只用于来源排序。 [东方财富明细页脚本](https://data.eastmoney.com/newstatic/js/dzjy/mrmx.js)
- 用 `SECUCODE`（如 `601318.SH`）、`SECURITY_TYPE_WEB="1"` 与首尾包含的日期过滤。合同中的 `DATE` 来自报表返回的北京时间交易日。请求字段至少包括 `SECUCODE,SECURITY_CODE,SECURITY_TYPE_WEB,TRADE_DATE,DEAL_PRICE,DEAL_VOLUME,DEAL_AMT,PREMIUM_RATIO,BUYER_NAME,SELLER_NAME`。验证返回市场后缀、六位代码、证券类型与当前窗口，任何越界记录使整批失败。
- 正结果要求 `success=true,code=0`、正的整数 `result.count`、`result.pages` 与非空 `result.data`，页号如存在必须为 1。完整单页要求 `pages=1` 且 `data` 条数等于 `count`，数量不得超过请求大小。若 `pages>1`，第一页长度视为有效页长，要求 `0 < len(data) < count`、`len(data) ≤ pageSize` 且 `pages=ceil(count/len(data))`。前页的记录用于校验字段和元数据，最终输出以完整叶段为准。
- 零记录接受经核验的 `success=false,code=9201,result=null,message='返回数据为空'`。其他状态失败。若将来发现另一种零记录成功形状，须先确认来源语义再扩展。
- 一旦首页明确还有更多页，把日期区间按中点拆成 `[start, mid]` 和 `[mid+1, end]`。继续读两段各自第一页，按相同规则验证。仅将完整单页结果放入候选批次，并在每个父段验证两个子段汇报的总数之和。子段总数矛盾报 `DUCKAKI_SOURCE_DATA`。单日需要分页、根总数大于 4,096 或处理需要超过 63 次逻辑请求时，报 `DUCKAKI_LIMIT_EXCEEDED`。目录与文档只承诺该预算内的完整结果。 [分段实验](../research.md#r3-东方财富大宗交易的日期市场与完整性)
- 保留全部成交重数，不按值去重。原始量是股、金额是人民币元、折溢价已经是有符号小数。量额与价须满足 [数据模型](../data-model.md#大宗交易记录)要求。允许为空的字段按经核验的缺失表示映射成 NULL，未知空标记或非法必需字段使整批失败。跨段同笔数修订无法从 `count` 变化检测，输出获取时间用于识别本次批次。 [样本对照](../research.md#r4-大宗交易单位记录重数与零记录)

## 共同传输与验收

每次扫描使用同一个 30 秒 deadline，覆盖 DNS、连接、TLS、读取和验证。DNS 和连接阶段各最多 5 秒并计入总预算。无应用层重试和重定向。完整批次验证后才交给宿主输出。普通构建固定 HTTPS 端点，测试构建允许分别指向 loopback 夹具。资格记录要求注明时间、版本、参数、原始响应哈希、实际量额及口径、样本覆盖，以及对照出处。 [现有宿主合同](../../001-financial-data-access/contracts/sql.md#执行和等待合同) · [验收指南](../quickstart.md)
