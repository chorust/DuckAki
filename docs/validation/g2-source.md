# G2 Source Validation Status

**Status: partial; not a complete live-source acceptance.** This report separates the point-in-time source observations recorded in `specs/002-adjust-datasets-release/research.md` from the synthetic fixtures used by offline regressions.

## Verification environment

- Research observations in the Spec 002 note were collected on 2026-10-23. The note says the raw responses were not retained in the repository.
- During this implementation pass, a direct Eastmoney ETF K-line request for `secid=1.510300`, `2024-10-08`, `fqt=0` returned `curl: (52) Empty reply from server` on 2026-12-15. No current live ETF or index response was obtained.
- Stock daily adjustment and stock-list fixtures are offline test inputs, not live-source evidence.

## Feature 003 live-source qualification (2026-12-16)

### Tencent daily bars — PASS; enabled by default

The adapter queried `https://proxy.finance.qq.com/ifzqgtimg/appstock/app/newfqkline/get` with `param=<symbol>,day,<start>,<end>,640[,qfq|hfq]`. Each query returned HTTP 200. The complete raw response was validated before the requested date window was selected. Response hashes below are SHA-256 of the captured response body; output counts are the rows emitted by SQL.

| Symbol and sample date | `none` close | `qfq` close | `hfq` close | Shares or CDR units / amount (same for all adjustments) | Exchange reference |
|---|---:|---:|---:|---:|---|
| `sh600519`, 2024-06-19 | 1501.00 | 1397.54 | 9668.33 | 4,126,200 / CNY 6,167,728,400 | [SSE ex-dividend notice](https://www.sse.com.cn/assortment/options/mnjyzxxx/c/c_20240618_10758925.shtml) and [SSE daily data](https://www.sse.com.cn/market/stockdata/statistic/) |
| `sz000001`, 2026-02-12 | 10.96 | 10.35 | 2123.60 | 68,134,000 / CNY 748,338,500 | [SZSE market data](https://www.szse.cn/market/trend/index.html) |
| `sh688012`, 2025-07-09 | 182.36 | 121.95 | 182.86 | 4,006,604 / CNY 735,316,700 | [SSE daily data](https://www.sse.com.cn/market/stockdata/statistic/) |
| `sh689009`, 2026-02-12 | 52.91 | 51.69 | 54.72 | 6,966,537 CDR units / CNY 371,805,899.99999994 | [SSE CDR listing notice](https://www.sse.com.cn/disclosure/announcement/listing/c/c_20201027_5242851.shtml) and [SSE daily data](https://www.sse.com.cn/market/stockdata/statistic/) |
| `sz302132`, 2026-02-12 | 76.62 | 76.23 | 443.26 | 6,415,100 / CNY 493,541,100 | [SZSE code-transition notice](https://disc.static.szse.cn/disc/disk03/finalpage/2025-02-15/cedb693a-f5ee-4463-9682-ea33d406b569.PDF) and [SZSE market data](https://www.szse.cn/market/trend/index.html) |
| `bj920599`, 2026-02-12 | 20.77 | 20.078 | 23.057 | 2,439,300 / CNY 50,866,800 | [BSE code mapping](https://www.bse.cn/code_mapping/200025792.html) and [BSE quotation](https://www.bse.cn/nq/quotation.html) |

The compared unadjusted OHLC, quantity, and amount rows matched the relevant exchange quote records. `sh600519` on 2024-06-18 also returned two valid rows. The 640-row response for that request covered 2021-10-29 through the requested end date; SQL emitted only 2024-06-18 and 2024-06-19. For `sh689009`, `volume_shares` represents CDR units, not underlying shares.

The 18 source responses for the six adjustment samples:

| `param` symbol/window | Adjustment | Captured UTC | SQL rows | Raw response SHA-256 |
|---|---|---|---:|---|
| `sh600519`, 2024-06-18..19 | `none` | 2026-12-16T11:03:58.824498Z | 2 | `cf4b0413e569ca6570cf3983f2cc002f795554fcf88e612562f00af43aa8f547` |
| `sh600519`, 2024-06-18..19 | `qfq` | 2026-12-16T11:03:59.285375Z | 2 | `1960a63d9d3cca339d4fd4ace2eecec005f831b64aef473cc54cdd90d2411e03` |
| `sh600519`, 2024-06-18..19 | `hfq` | 2026-12-16T11:03:59.707313Z | 2 | `76cb92dd5c15d3000d62a1308905194b3732a69d5c803b8b104a5991d0a5ee5c` |
| `sz000001`, 2026-02-12 | `none` | 2026-12-16T11:04:00.146436Z | 1 | `aed78db67d1bedc39e2c90dc8247af44d2ff6ebfdbd55e21c7a0c9240e05907e` |
| `sz000001`, 2026-02-12 | `qfq` | 2026-12-16T11:04:00.548642Z | 1 | `6a0853f10d171b5adec864e13556fad022f1cf6440a04c55105691a2f8ce9a2f` |
| `sz000001`, 2026-02-12 | `hfq` | 2026-12-16T11:04:01.003963Z | 1 | `5f31ef027d0996ff58b57cec0c340f004ea8635a718f0ffcfc6f1679aab5e2dc` |
| `sh688012`, 2025-07-08..09 | `none` | 2026-12-16T11:04:01.474915Z | 2 | `9d0a58922b4cdbe754acbe525e1479e839b85fc0bfff07f2ac20fc4584b26283` |
| `sh688012`, 2025-07-08..09 | `qfq` | 2026-12-16T11:04:01.884868Z | 2 | `9ebc61153be8b09ac5d39d12a78f5a1ae554606db6f27121e8c614380e9e8089` |
| `sh688012`, 2025-07-08..09 | `hfq` | 2026-12-16T11:04:02.372270Z | 2 | `0f5f204827627be49bcb22ada1fe3cc7ef4b924be0b1ac44147677fd45fdef42` |
| `sh689009`, 2026-02-12 | `none` | 2026-12-16T11:04:02.779102Z | 1 | `17165873661bac0713f199079cfd4f4a53d52663009e20c361fd3af760ba90e1` |
| `sh689009`, 2026-02-12 | `qfq` | 2026-12-16T11:04:03.203083Z | 1 | `0ac3b32e398b829bb3d378efec296c83372c5bbff0eaf164b3155205a2bb22cb` |
| `sh689009`, 2026-02-12 | `hfq` | 2026-12-16T11:04:03.654753Z | 1 | `bc8f230878997ebf095c7751fa82ab01995aa380b0b9c5ce66eb02d8e71f4f0b` |
| `sz302132`, 2026-02-12 | `none` | 2026-12-16T11:04:04.042912Z | 1 | `351186318c8e139f8d2d1579471f1524689e9be609cb73f4c854e9ab917fb8e0` |
| `sz302132`, 2026-02-12 | `qfq` | 2026-12-16T11:04:04.445241Z | 1 | `1ed3e2f25cd3be510ebcf4e574c9fd3e594d251e16608c5f40f859099d7a5f6d` |
| `sz302132`, 2026-02-12 | `hfq` | 2026-12-16T11:04:04.852443Z | 1 | `982fc550abd0d42f9108134f6d72c67e2b5ae5b03e3018111a056a26ca752313` |
| `bj920599`, 2026-02-12 | `none` | 2026-12-16T11:04:05.284729Z | 1 | `cfd5fd9cc3d02d5275c7a9622634ce256e397f54ae33bc316eb0641899c024aa` |
| `bj920599`, 2026-02-12 | `qfq` | 2026-12-16T11:04:05.666639Z | 1 | `9fecf7d748cbcde282097678a0f5e4a601a07240ca7559bb1f67bafb94b44431` |
| `bj920599`, 2026-02-12 | `hfq` | 2026-12-16T11:04:05.880844Z | 1 | `ca378d5da18acf9c56e360d4eef0d822f7c7f8d9ead0d912ba2c5cb02ab27c77` |

Additional Tencent coverage and failure probes:

| Request | Captured UTC | Result | Raw response SHA-256 |
|---|---|---|---|
| `sh600519`, 2024-06-19..2025-06-19, `none`, 640 rows | 2026-12-16T11:04:08.309130Z | 243 SQL rows; 640 raw rows cover 2022-10-28..2025-06-19; disjoint windows return 133 + 110 rows and exactly match the full result | `5721fccee14464ae80153630920e767f3755211c2d1f435f1ee1061fa4ea2482` |
| `sh600519`, 2024-06-19..2024-12-31, `none` | 2026-12-16T11:04:08.803426Z | 133 rows | `14bc27be78e6d3b598d85c6f163ff0c6f0648766f34712d71b169e410028be3e` |
| `sh600519`, 2025-01-01..2025-06-19, `none` | 2026-12-16T11:04:09.238646Z | 110 rows | `a0a08bb6d1501f0a49237c463b08f3fa437226f502550a52c8898d2a308b538e` |
| `sh689009`, 2020-10-27..28, `none` | 2026-12-16T11:04:06.961446Z | Confirmed identity with `day:[]`; 0 rows. SSE notice says trading began on 2020-10-29, so this is pre-listing. | `d0c153c1b600f68fbe875728bb8499a1c6189c8414e75284d7db7621913defe3` |
| `sz302132`, 2025-02-14..17, `none` | 2026-12-16T11:04:07.210478Z | 2 rows across the official `300114` → `302132` transition effective 2025-02-17 | `d6d52cab89fa0f7bdecbfa86dec5a998be63f8a93c222ea60b5c46fe70b984ba` |
| `bj920599`, 2021-02-22, `none` | 2026-12-16T11:04:08.028739Z | 1 row under the new BSE code; official mapping gives old `834599` → new `920599` and the same 2021-02-22 listing date | `42f52eb54f48cf01a50dc7680845ca22ffdd88de3b4ebd55537afaf705cfa238` |
| `sh688981`, 2026-02-12, `qfq` | 2026-12-16T11:04:06.084746Z | HTTP 200 returned ordinary `day`; rejected with `DUCKAKI_SOURCE_DATA` because `qfqday` is absent | `65ac7b33b1bb5eefbdb696416a474057b4329d145a2e4a9e978d7303520c8cdb` |
| `sh688981`, 2026-02-12, `hfq` | 2026-12-16T11:04:06.563279Z | HTTP 200 returned ordinary `day`; rejected with `DUCKAKI_SOURCE_DATA` because `hfqday` is absent | `1bbd2c936f07047bdf8d6b9189f7e54318565d8f2a911228d180cc8c90adb6ad` |

These captures confirm the six code segments, unchanged volume and amount across all three adjustment series, the listing boundary, the 366-day inclusive range, code-transition windows, and all-or-nothing rejection when Tencent omits the requested adjustment series. Tencent default delivery is enabled in all four host manifests.

### Eastmoney individual block trades — PASS; enabled by default

Queries used `https://datacenter-web.eastmoney.com/api/data/v1/get` with `reportName=RPT_DATA_BLOCKTRADE`, `pageSize=100`, `pageNumber=1`, `source=WEB`, `client=WEB`, and `SECUCODE` + `SECURITY_TYPE_WEB=1` + inclusive `TRADE_DATE` filters. Eastmoney reports `DEAL_VOLUME` in shares and `DEAL_AMT` in CNY.

| Sample | Eastmoney capture UTC / SHA-256 | Independent exchange reference / SHA-256 | Compared result |
|---|---|---|---|
| `sh688981`, 2026-12-11 | 2026-12-16T11:29:19.315455Z · `6ac3761f040413dd718f1765494581fa67c3e9b9a024450e1cfc61d9891afe50` | [SSE block-trade disclosure](https://www.sse.com.cn/disclosure/diclosure/block/deal/dzjyxx/), 2026-12-16T11:43:20.766924Z · `d9961055fc3be3482e00a6d09f6e8fa7ba280a705bf34f6b0ca61e495ce6bbc0` | All 4 rows match after converting SSE 万股/万元 to shares/CNY; the two 18,800-share, CNY 2,243,600 rows remain duplicated. |
| `sz000001`, 2026-12-11 | 2026-12-16T11:29:19.445792Z · `03bf4cc09e6cb78234815d60c726721733d237ef28826284763ed86105a51a53` | [SZSE block-trade response](https://www.szse.cn/api/report/ShowReport/data?SHOWTYPE=JSON&CATALOGID=1265&TABKEY=tab1&txtkey2=000001&txtKsrq=2026-12-11&txtZzrq=2026-12-11), 2026-12-16T11:59:03.015354Z · `94124b9160b1a6d212ea631972e506e049b07c2fe833a7945c55f854bdd03f95` | Both rows match at CNY 12.10: 208,100 shares / CNY 2,518,000 and 1,170,500 shares / CNY 14,163,100. |
| `sh601318`, 2026-11-27 | 2026-12-16T11:29:19.174502Z · `cd0e241e1bf6ba50cbf5dccd2470e192a4bf113dd1ed1773e8b4822a8e91ccd8` | [SSE block-trade disclosure](https://www.sse.com.cn/disclosure/diclosure/block/deal/dzjyxx/), 2026-12-16T11:43:20.982846Z · `863d4e1904960ea256822e5a674a0b44158db38bfdd41be7d6f9784ab11e01d2` | Price, 120,000 shares, CNY 6,549,600, and both branches match. Source ratio `-0.007816760589` agrees with `(54.58 - 55.01) / 55.01` within 1e-12. |
| `sh601318`, 2026-11-13 | 2026-12-16T11:29:19.592062Z · `ea6528a2204b61a7ee34683a73ca00f8afdc86aadf3f765d4dae39bbfb19dbe7` | [SSE block-trade disclosure](https://www.sse.com.cn/disclosure/diclosure/block/deal/dzjyxx/) | Eastmoney confirmed its documented no-trade response (`code=9201`, `result=null`); SQL returned zero rows. |

Live daily-bar JOIN verification (2026-12-17T02:54:57Z, DuckDB v1.5.5, joining `aki_stock_block_trades(..., source='eastmoney')` to `aki_stock_daily(..., source='tencent', adjust='none')` on `(symbol, trade_date)`):

| Sample | Block-trade rows | Matched JOIN rows | Daily `close` | Block-trade `deal_price` | Notes |
|---|---:|---:|---:|---:|---|
| `sh688981`, 2026-12-11 | 4 | 4 | 119.34 | 119.34 | All 4 trades matched the same-day daily bar. |
| `sz000001`, 2026-12-11 | 2 | 2 | 12.10 | 12.10 | Both trades matched the same-day daily bar. |
| `sh601318`, 2026-11-27 | 1 | 1 | 55.01 | 54.58 | Matched daily close `55.01` agrees with `premium_ratio` `(54.58 - 55.01) / 55.01`. |

Direct live Eastmoney daily (`push2his.eastmoney.com`) requests from this workstation returned TLS unexpected-EOF (`DUCKAKI_SOURCE_ACCESS`), so the live JOIN check used the qualified `tencent` daily source (`adjust='none'`); offline SQL integration tests additionally verify the JOIN against Eastmoney daily fixtures.

The 366-day `sz300750` split probe (`2025-12-16..2026-12-16`, `pageSize=100`) reported 144 records and 2 pages. Disjoint complete leaves contained 42 + 42 + 60 = 144 records:

| Request window | Captured UTC | Source count / pages | Raw response SHA-256 |
|---|---|---:|---|
| `2025-12-16..2026-12-16` | 2026-12-16T11:33:43.971818Z | 144 / 2 | `ef434414d28a2739ac4a4e3b2dc66391db54b7b4ca960b669f38265c95727817` |
| `2025-12-16..2026-06-16` | 2026-12-16T11:33:44.113152Z | 42 / 1 | `90679e94225463f52855ed69c497fa57d98f6060ad1a00f7d0c2b6f591ba300b` |
| `2026-06-17..2026-12-16` | 2026-12-16T11:33:44.282972Z | 102 / 2 | `5939455422472145f898494997cd2125faf99a4d29f5ad880e709806a4609f49` |
| `2026-06-17..2026-09-16` | 2026-12-16T11:33:44.419330Z | 42 / 1 | `0269349ef07a2623ce580b63e34506ae542252ef5455fe8a47ad57a32157998c` |
| `2026-09-17..2026-12-16` | 2026-12-16T11:33:44.568629Z | 60 / 1 | `2993faa4429cdabf2f99649d93b856b999bb0efac146f21c5c9375c5a4f9bd48` |

A wider nullable-field scan used the same endpoint with `SECURITY_TYPE_WEB="1"`, `TRADE_DATE>='2026-11-01'`, `TRADE_DATE<='2026-11-30'`, `pageSize=100`, and `pageNumber=1..13`, without a security-code filter. The source reported 1,269 records over 13 pages; all responses were HTTP 200. All 1,269 returned rows had non-null `PREMIUM_RATIO`, `BUYER_NAME`, and `SELLER_NAME`. This scan includes all A-share security-type records, including BSE symbols, and is evidence only about the provider's field representation.

| Page | Captured UTC | Rows | Raw response SHA-256 |
|---:|---|---:|---|
| 1 | 2026-12-16T12:25:34.511951Z | 100 | `cf267d5b8d1cc77859649a9b4ad404a1df683cb1e2ca7dec447da07551be4044` |
| 2 | 2026-12-16T12:25:34.741550Z | 100 | `c7e7edbcb17eae340d0981a89b84d19d09656b038c13ebee4a6f18d598a38c33` |
| 3 | 2026-12-16T12:25:35.199151Z | 100 | `9f43bc1db43c5b7d67c46fbf1317ed43ea2ae2409832b4e3a2ceb28dd83fc7fc` |
| 4 | 2026-12-16T12:25:35.514251Z | 100 | `e020dbe4c44f789656b1e9d10122a570fa3a2dce526a37d1b7db8c07c7844abc` |
| 5 | 2026-12-16T12:25:35.814683Z | 100 | `aae062036d6c737d5bce9a4d141c6c8a606e48a532b535f542b5ac0bcdba7f28` |
| 6 | 2026-12-16T12:25:36.134246Z | 100 | `531ef662bddca1c303ba60682de050c35a6174a9cde2f6fe4eca3851c515ec4e` |
| 7 | 2026-12-16T12:25:36.346762Z | 100 | `0eb6e7bec3fc052f4f8d024576ef02bd17b3274c3a4a8baf84b88d66e221e95f` |
| 8 | 2026-12-16T12:25:36.601991Z | 100 | `afb440a478eab14256b069c663967629e2aa8ee2a00014832bd5253a3718b740` |
| 9 | 2026-12-16T12:25:36.787217Z | 100 | `fcc9b300cb733c9aa49f694a09e114e9f9cd088c49df8946a8d303a7a59deddf` |
| 10 | 2026-12-16T12:25:36.978693Z | 100 | `452bb068a100c50d597c09a6ff285876e60dc8172dd10fbf37a1de3afd7d9b23` |
| 11 | 2026-12-16T12:25:37.184816Z | 100 | `c78eec4ce6686191839c912596369bd63c07de8eb6ac2dcf634038b0a965da0f` |
| 12 | 2026-12-16T12:25:37.337822Z | 100 | `8076937b16d0c69c4c6d9d176af385009c9fd6ce4300029bee35c090a0efa82f` |
| 13 | 2026-12-16T12:25:37.501868Z | 69 | `165cc2d4ce3b5a5771c4f0df1f73301e0d56f59c627148f6ad6dc1a302c85c9d` |

### Additional all-market nullable scans (2026-12-16)

These scans used `RPT_DATA_BLOCKTRADE`, the production columns and sort order, `SECURITY_TYPE_WEB="1"`, `pageSize=100`, and consecutive page numbers. Every response had JSON `code=0`; each window's reported count and page count stayed consistent, and the sum of page row counts equaled the reported total. The code filter was omitted, so these scans cover all A-share security-type rows, including BSE symbols.

| Date interval | Captured UTC | Pages | Rows | Raw bytes | Concatenated response SHA-256 |
|---|---|---:|---:|---:|---|
| 2008-01-01..2008-12-31 | 2026-12-16T14:32:00.750965173Z..14:32:17.431030771Z | 12 | 1,131 | 383,552 | `5d4ee266ba8703d0bbf63b2da0f5d29d915d1f517b449dcae023baf7227f17ee` |
| 2009-01-01..2009-12-31 | 2026-12-16T14:32:38.050111780Z..14:32:58.476574172Z | 26 | 2,542 | 895,172 | `3c45ca7c95c0ba8ee6d32db8519755ae79bd0532440a6f939bdaeb397e0cfad2` |
| 2010-01-01..2010-01-31 | 2026-12-16T14:29:28.206362204Z..14:29:42.425418667Z | 2 | 197 | 70,722 | `66e8fb8fef893ae318638e4717aeddee54da57d111c6d4aa6696f3a57b747d43` |
| 2020-01-01..2020-01-31 | 2026-12-16T13:03:27.023101165Z..13:03:46.573469214Z | 17 | 1,628 | 550,352 | `3d6b8775a9b9f0b810c9a9c6e2a03da337b15e50c77be4c6e21a7a56f4876cdc` |
| 2025-01-01..2025-01-31 | 2026-12-16T13:02:18.210616019Z..13:02:42.091146374Z | 18 | 1,754 | 589,634 | `e60ff663d84cd8bd61bff3aef1aa8b6b36ef5e267471817961cfcf07b3009329` |
| 2026-12-01..2026-12-16 | 2026-12-16T13:00:49.171483143Z..13:01:24.728759796Z | 15 | 1,434 | 438,303 | `26204e0dbb87ab8c19a942ccb260c2dfaca833b7482e9eb5d84bd949abd77d24` |

Each concatenated hash covers the raw page response bodies in ascending `pageNumber` order, without separators. The raw page files are `/tmp/duckaki003-eastmoney-<window>-page<N>.json` in the qualification workstation.

The earlier time-stratified scans found no missing values in 9,955 broad-scan rows or 32 code-filtered captures. A complete ordered scan of `RPT_DATA_BLOCKTRADE` then covered all 339,348 rows across 68 pages for `2000-08-29..2026-12-15`; each page reported `code=0`, `count=339348`, and `pages=68`. Raw bodies totaled 95,163,261 bytes; their page-ordered concatenated SHA-256 was `1d178ad5a7753eb8ea704bea3bd6d40dabf7c39059a3cb9f55d8dc019b8c83c3`. The full details and re-query evidence are in the [missing-value research record](eastmoney-block-trade-missing-values-research.md#complete-historical-report-scan).

The scan found exactly three missing target-field values: `PREMIUM_RATIO: null` for `508027.SH`, `508018.SH`, and `508028.SH`, all on `2023-10-13`. The full-report page 49 body is 1,411,833 bytes with SHA-256 `b59b2cc853af4e6001b635adb81d6a13594afd61a9f6f08656a129a338691f2b`; exact HTTP 200 re-queries independently reproduced each JSON null. These are infrastructure REIT funds outside the accepted stock-code ranges. Among the 335,496 rows in supported stock-code segments, none had an absent, null, empty/whitespace, `-`, or `--` value in `PREMIUM_RATIO`, `BUYER_NAME`, or `SELLER_NAME`.

This qualifies the provider's `PREMIUM_RATIO` JSON-null representation at the report-field level under the agreed T023 gate. It does not establish live missing-value encodings for buyer/seller names or a missing-value example on a supported stock. Offline fixtures verify nullable JSON `null` maps to SQL `NULL` and unknown empty markers fail. T023 and T024 are complete: the root manifest and all four versioned manifests enable block trades by default, and the four Linux ARM64 default artifacts passed the official CLI release smoke across DuckDB v1.5.4, v1.5.5, v1.5.6, and v2.0.0. The smoke also verified the exact four-row catalog, disabled-external-access errors, and invalid-argument errors. Per-artifact hashes and gate results are in the [acceptance report](acceptance.md#default-linux-arm64-release-smokes).


## Stock daily adjustments

The 2026-10-23 research note records these source observations for `sz000001` on the 2024-06-14 ex-dividend date:

- Eastmoney `fqt=0`, `fqt=1`, and `fqt=2` returned the same response envelope fields.
- OHLC and derived price fields differed by adjustment; volume, amount, and turnover-rate fields were byte-identical across the three responses according to the recorded SHA-1 comparison.
- The raw response bodies and the compared SHA-1 values were not preserved, so this repository cannot independently reproduce those exact live values.
- The note also records negative historical `qfq` prices and Eastmoney's `fqt=0/1/2` mapping. These observations are point-in-time research, not a live check from this implementation pass.

The offline regression checks the parser mapping, `adjustment` output, negative finite prices, and volume/amount invariance using synthetic response fixtures. It does not establish current Eastmoney availability or validate the fixture rows as market data.

## Stock list pagination

The 2026-10-23 research note records a live Eastmoney clist sample with `total=5925`, 60 pages at 100 rows per page, 5,925 unique codes, and a final page of 25 rows. It also records observed non-stock rows, deprecated codes, delisted names, and names containing full-width characters or embedded spaces. Raw page bodies were not retained.

The offline regression uses synthetic pages to check pagination, total consistency, filtering, name preservation, and output across the 2,048-row DuckDB vector boundary. The live page count and source examples remain historical observations from the research note.

## Withdrawn ETF/index scope

At the user's direction, ETF and index daily data were removed from the product scope because Eastmoney historical `f56/f57` raw field evidence could not be obtained. No ETF/index field mapping, volume conversion, or code-range coverage was verified, and this scope did not pass G2. The official SSE protocol, observed SSE reference rows, and Eastmoney research history remain linked in [`specs/002-adjust-datasets-release/research.md`](../../specs/002-adjust-datasets-release/research.md) as research evidence only. Current product support is dataset discovery, stock daily, stock list, and qualified individual block trades for Shanghai/Shenzhen A-share stocks.

## Current regression coverage

`make test_offline` exercises the four DuckDB versions with offline fixtures on macOS arm64. It checks parser and SQL contracts without contacting Eastmoney. A successful offline run is not a G2 live-source pass.
