# Research: 腾讯 A 股日线与个股大宗交易

调研日期 2026-12-16。证据来自 AKShare `v1.20.78` 固定源码、少量公开 HTTPS 请求及交易所披露。下列样本用于确定协议及验收路径。公开资格以实现后的逐值对照、留存证据和离线回归为准。 [需求](spec.md) · [上游变更调研](../../docs/akshare-upstream-review.md)

## R1 腾讯日线的覆盖与复权

- **Decision** 普通请求使用 `proxy.finance.qq.com` 的 `newfqkline`，带起止日及上限 640。验证完整响应，再按用户区间裁剪。非空日线只接受与请求对应的 `day`、`qfqday` 或 `hfqday`。 [来源合同](contracts/sources.md#腾讯-a-股日线)
- **Rationale** `sh600519` 请求 2024-06-18 至 19，计数为 640 时实际返回 640 根，最早到 2021-10-29，最晚为请求结束日。计数为 1、2、3 时分别回看 1、2、3 根，因此起始日不能视为服务端硬下界。在 366 自然日内有效日线最多 366 根，640 根足够容纳区间和区间前锚点。满额且最早行仍晚于请求起始日时，无法证明完整。短页的协议含义需用上市边界和相邻窗口核验。 [腾讯 640 根样本](https://proxy.finance.qq.com/ifzqgtimg/appstock/app/newfqkline/get?param=sh600519%2Cday%2C2024-06-18%2C2024-06-19%2C640%2Cqfq) · [AKShare 标签源码](https://github.com/akfamily/akshare/blob/v1.20.78/akshare/stock/quote/stock_hist_tx.py#L99-L144)
- **Rationale** `sh600519` 2024-06-19 三种口径的收盘价分别为 1501.00、1397.54、9668.33。序列键是观察到的口径标识。`sh688981` 在 2026-02-12 的两种复权请求都回普通 `day`，匹配不到口径应报错。休市窗口仍可能返回区间之前的行。`sh689009` 上市前窗口回带标的行情身份的 `day:[]`，未知代码也可回 `day:[]`，但其身份为空。HTTP 200 的 `msg='param error'` 属错误。 [上交所除息资料](https://www.sse.com.cn/assortment/options/mnjyzxxx/c/c_20240618_10758925.shtml) · [上交所上市公告](https://www.sse.com.cn/disclosure/announcement/listing/c/c_20201027_5242851.shtml)
- **Alternatives considered** AKShare 先探测最早交易日，再分两年请求，服务于全历史读取。采纳一次有界读取并核验回看行为。普通日线替代复权行情无法证明用户请求口径。每天分开查询会增加请求数，且仍无法识别停牌和缺失。 [最早交易日实现](https://github.com/akfamily/akshare/blob/v1.20.78/akshare/index/index_stock_zh.py#L344-L414)

## R2 腾讯数据单位与取样

- **Decision** 采用标签源码给出的候选字段映射，完成场内逐值核验后开放。数组第 0–5 项为日期、开、收、高、低、量，第 8 项为成交额。金额万元乘 10,000，沪市 `688` 与 `689` 的量按原证券单位计，其他支持代码按手乘 100。现有 `volume_shares` 列对 `689` 表示存托凭证数量，应在用户合同标明。接受小数手换算后为整数股的值，拒绝非整数证券单位、溢出或无法证明的缺失。 [腾讯字段映射](https://github.com/akfamily/akshare/blob/v1.20.78/akshare/index/index_stock_zh.py#L318-L344) · [上交所 CDR 上市公告](https://www.sse.com.cn/disclosure/announcement/listing/c/c_20201027_5242851.shtml)
- **Rationale** 六个样本的量额换算后，成交均价均处于不复权价格范围。该结果用于检查数量级，正式验收还需和独立记录逐值核对。保留 `sz302132` 与 `bj920599` 当前代码，跨换码窗口的独立对照可用交易所公布的同一标的代码映射。 [深交所换码公告](https://disc.static.szse.cn/disc/disk03/finalpage/2025-02-15/cedb693a-f5ee-4463-9682-ea33d406b569.PDF) · [北交所代码映射](https://www.bse.cn/code_mapping/200025792.html)
- **Alternatives considered** 沿用东方财富统一乘 100 会误放大 `688` 与 `689` 的量。只以量额乘除关系作为证据会掩盖共同的单位错误。

| 标的 | 协议探测窗口 | 实现验收补充 |
| --- | --- | --- |
| `sh600519` | 2024-06-18 至 19，三种响应口径 | 除息日逐值对照，追加含 366 个自然日的跨年窗口，并与无重叠的子窗口和独立交易日证据对照 |
| `sz000001` | 2026-02-12，三种响应口径 | 核对深市主板成交量和成交额 |
| `sh688012` | 2025-07-08 至 09，三种响应口径 | 核对原始量已是股。用 `sh688981` 2026-02-12 作为复权回落失败案例 |
| `sh689009` | 2026-02-12，三种响应口径 | 核对存托凭证单位和 2020-10-27 至 28 的上市前空区间 |
| `sz302132` | 2026-02-12，三种响应口径 | 核对 2025-02-14 至 17 跨换码窗口 |
| `bj920599` | 2026-02-12，三种响应口径 | 核对跨 2025-10-09 换码和 2021-02-22 的长历史样本 |

## R3 东方财富大宗交易的日期、市场与完整性

- **Decision** 查询 `datacenter-web.eastmoney.com` 的公开报表 `RPT_DATA_BLOCKTRADE`，使用 `SECUCODE`、A 股标识和含首尾的 `TRADE_DATE` 过滤。每段只读取第一页。完整单页作为结果叶节点，明确存在多页时二分日期，要求左右子段返回的总数之和等于父段。一天内仍超页容量时明确拒绝。 [东方财富明细页脚本](https://data.eastmoney.com/newstatic/js/dzjy/mrmx.js) · [标签实现](https://github.com/akfamily/akshare/blob/v1.20.78/akshare/stock/flow/stock_dzjy_em.py#L234-L310)
- **Rationale** 样本确认 `601318.SH` 与 `000001.SZ` 可按 A 股代码与日期过滤。指定错误市场后缀返回零记录。上海 `601318` 的 2026 年 11 月窗口以页长 2 返回总数 5、共 3 页，拆分后两段总数为 4 和 1，继续拆分可得到完整叶段。`DAILY_RANK` 影响同日排序，尚无发布方保证它是跨页稳定成交标识。分页返回的 `version` 随页变化。父子计数验证可以发现笔数漂移，同笔数下的记录修订仍可能发生。 [来源合同](contracts/sources.md#东方财富个股大宗交易)
- **Alternatives considered** 直接按 `TRADE_DATE` 翻页会跨越同日并列记录，单次总数相同也可能重复或遗漏。用公开字段去重会删除真实重复属性成交。父子日期分区可验证覆盖与数量，并保留逐笔重数。

## R4 大宗交易单位、记录重数与零记录

- **Decision** `DEAL_VOLUME` 使用股，`DEAL_AMT` 使用人民币元，`PREMIUM_RATIO` 直接作为可空有符号小数比例。成交额采用上游原值。同日同字段值的交易逐笔保留。只接受已核验的空响应形状，其他报表错误或不完整响应使整批失败。 [标签数据字典](https://github.com/akfamily/akshare/blob/v1.20.78/docs/data/stock/stock_flow.md#L3387-L3421) · [原始展示页](https://data.eastmoney.com/dzjy/detail/601318.html)
- **Rationale** 上交所 `sh601318` 2026-11-27 一笔，以 54.58 元成交 120,000 股，成交额 6,549,600 元，来源原始折溢价 `-0.007816760589` 与该日收盘价 55.01 元的计算一致。`sh688981` 2026-12-11 两边均披露四笔，其中两笔同价同量同营业部，在按两条分段时落在不同页。深交所 `sz000001` 2026-12-11 两笔均为 12.10 元，股数 208,100 和 1,170,500，金额 2,518,000 和 14,163,100 元，与东方财富原始量额一致。`sh601318` 2026-11-13 样本返回 `success=false,code=9201,result=null,message='返回数据为空'`。 [上交所成交](https://www.sse.com.cn/disclosure/diclosure/block/deal/dzjyxx/) · [深交所成交样本](https://www.szse.cn/api/report/ShowReport/data?SHOWTYPE=JSON&CATALOGID=1265&TABKEY=tab1&txtkey2=000001&txtKsrq=2026-12-11&txtZzrq=2026-12-11)
- **Alternatives considered** 展示页的万股／万元单位适用于页面显示，套用到原始报表会放大量额。按价格乘量重算成交额会丢掉披露精度差异。返回字段值相同无法证明两行代表同一笔。

## R5 运行边界与交付

- **Decision** 保留现有依赖与固定 SQL schema。将有界 HTTP 和 deadline 逻辑从东方财富适配器中提取供两个新来源路径复用。两项用独立交付开关一致控制绑定和目录，发布后的目录以 `(dataset, source)` 为核对单位。 [现有实现](../../src/eastmoney.rs) · [发布冒烟](../../scripts/release_tools.py)
- **Rationale** 现有来源验证写死为东方财富，必须按数据集分别放行。发布冒烟当前只比较数据集名称，会漏掉同一数据集的第二个来源。V1/V2 均使用绑定与执行阶段访问检查，宿主取消从同一交付门验收。现有 C API 没有同步请求内可用的中断检测，保留总预算并通过宿主中断回归确认整次失败。 [核心契约](../../src/core.rs) · [V1 绑定](../../src/bindings.rs) · [V2 绑定](../../src/bindings_v2.rs) · [001 宿主契约](../001-financial-data-access/contracts/sql.md#执行和等待合同)
- **Alternatives considered** 通用数据源框架、后台同步、自动切源会新增引擎行为和维护面。现有同步模型可分别实现两项能力。

实现验收需记录来源端点及参数、获取 UTC 时间、HTTP 状态、响应 SHA-256、实际响应键与覆盖范围、返回行数、单位及交易所对照。节制记录原始响应，按可用的许可保存受控证据，仓库 fixture 使用合成或获准样本。腾讯六组逐值验收、东方财富通过实现后的实查与日线关联、长窗口覆盖及完整离线矩阵仍待执行。 [分发规则](../../docs/validation/distribution.md) · [验收步骤](quickstart.md)
