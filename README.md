# DuckAki

**AKShare, but in DuckDB.**

DuckAki 是面向 DuckDB 的原生财经数据扩展（Rust C API extension），支持在 DuckDB 中通过标准 SQL 表函数直接获取行情数据、与本地表关联，并保存为本地 DuckDB 数据库表或 Parquet 文件。

- **核心架构**：基于 DuckDB 原生 C API V1 / V2，纯 Rust（edition 2024）实现，不依赖 Python AKShare、AKTools 或后台服务。DuckDB 1.5.x 使用 V1，DuckDB 2.0.0 使用 V2。
- **安全与边界**：Bind 阶段零网络请求；`SET enable_external_access=false` 会阻断所有联网表函数；执行阶段重新检查访问策略；错误与回调 panic 均隔离。
- **当前支持范围**：产品注册 `aki_datasets()`、`aki_stock_daily()`、`aki_stock_list()`。用户已将 ETF 与指数功能移出产品范围，因为无法取得 Eastmoney 历史 `f56/f57` 原始字段证据；相关来源映射未核验。历史记录见[研究笔记](specs/002-adjust-datasets-release/research.md)。完整设计见[接口合同](docs/spec.md)。
- **验证状态**：四个 DuckDB 版本的离线回归已在 macOS arm64 运行；DuckDB v2.0.0 官方 CLI 完成了本机安装/加载和版本拒绝冒烟。16 组合矩阵已配置，但没有在本机逐平台构建。详见[验证记录](docs/validation/acceptance.md)。

---

## 快速上手

### 1. 从 GitHub Release 安装（发布后）

发布后的 Release 将按 DuckDB 版本和平台提供 `.duckdb_extension.gz` 与 ZIP 两种资产。扩展使用 DuckDB 的 Unstable Extension ABI，版本或平台不匹配时 DuckDB 会拒绝加载；请使用下列命令从当前 CLI 查询对应的资产名：

```bash
DUCKAKI_VERSION=v0.2.0
DUCKDB_VERSION=$(duckdb -list -noheader :memory: "SELECT version();")
PLATFORM=$(duckdb -list -noheader :memory: "PRAGMA platform;")
ASSET="duckaki-${DUCKAKI_VERSION}-duckdb-${DUCKDB_VERSION}-${PLATFORM}.duckdb_extension.gz"
curl -fsSL "https://github.com/chorust/DuckAki/releases/download/${DUCKAKI_VERSION}/${ASSET}" \
  | gunzip -c > duckaki.duckdb_extension
```

扩展文件名必须是 `duckaki.duckdb_extension`。启动 CLI 时允许加载未签名扩展，然后从本地文件安装并加载：

```bash
duckdb -unsigned
```

```sql
INSTALL './duckaki.duckdb_extension';
LOAD duckaki;
SELECT * FROM aki_datasets();
```

也可以下载 ZIP 与 `SHA256SUMS`，校验所选 ZIP，再提取标准文件名：

```bash
DUCKAKI_VERSION=v0.2.0
DUCKDB_VERSION=$(duckdb -list -noheader :memory: "SELECT version();")
PLATFORM=$(duckdb -list -noheader :memory: "PRAGMA platform;")
ZIP="duckaki-${DUCKAKI_VERSION}-duckdb-${DUCKDB_VERSION}-${PLATFORM}.zip"
BASE="https://github.com/chorust/DuckAki/releases/download/${DUCKAKI_VERSION}"
curl -fsSLO "${BASE}/${ZIP}"
curl -fsSLO "${BASE}/SHA256SUMS"

# Linux
if command -v sha256sum >/dev/null 2>&1; then
  grep -F "  ${ZIP}" SHA256SUMS | sha256sum --check -
else
  # macOS
  grep -F "  ${ZIP}" SHA256SUMS | shasum -a 256 --check
fi
unzip -p "${ZIP}" duckaki.duckdb_extension > duckaki.duckdb_extension
```

GitHub Release 的 ZIP 和带版本的平台资产 URL 不能直接传给 `INSTALL`；先取得标准命名的本地扩展文件。扩展未签名，因此 CLI 需要 `-unsigned`；使用 DuckDB Python API 时可设置 `allow_unsigned_extensions=true`。只加载来自可信来源的扩展。无匹配版本或平台的资产时，请按源码构建。

### 2. 构建与测试
```bash
# 配置虚拟环境与依赖（含 Python TIMESTAMPTZ 结果转换所需的 pytz）
make configure

# 编译 release 产物 (含 DuckDB metadata header/footer)
make release

# 运行全套离线回归测试（包含 Rust 单测、SQLLogicTest 和 Python 边界测试）
make test_offline
```

### 3. 在 DuckDB CLI 中使用
```bash
# 启动 DuckDB CLI (指定允许加载未签名扩展)
duckdb -unsigned
```

```sql
-- 1. 加载扩展 (提供产物的绝对路径)
LOAD '/path/to/DuckAki/build/release/extension/duckaki/duckaki.duckdb_extension';

-- 2. 离线查看支持的数据集与来源
SELECT * FROM aki_datasets();

-- 3. 查询平安银行历史日线 (12 列固定标准输出)
SELECT
    symbol,
    trade_date,
    open,
    high,
    low,
    close,
    volume_shares,
    amount,
    currency,
    source,
    adjustment,
    fetched_at
FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney')
ORDER BY trade_date ASC;

-- 4. 与本地自选股表做关联计算
CREATE TEMP TABLE watchlist (symbol VARCHAR, target_price DOUBLE);
INSERT INTO watchlist VALUES ('sz000001', 10.0);

SELECT
    w.symbol,
    d.trade_date,
    d.close,
    w.target_price,
    round(w.target_price - d.close, 2) AS price_gap
FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney') d
JOIN watchlist w ON d.symbol = w.symbol;

-- 5. 物化并导出为 Parquet
CREATE TABLE stock_archive AS
SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney');

COPY stock_archive TO 'stock_archive.parquet' (FORMAT PARQUET);
```

---

## 文档索引

| 文档 | 内容 |
|---|---|
| [Feature Spec](specs/001-financial-data-access/spec.md) | 需求规格、8 类错误分类 (SC-004) 与成功标准 |
| [001 实施计划](specs/001-financial-data-access/plan.md) | 设计决策、数据模型与合同要求 |
| [接口与数据合同](docs/spec.md) | SQL 签名、12 列定义、单位及 DuckDB SQL 习惯 |
| [架构设计](docs/architecture.md) | 数据流、状态生命周期、安全模型与错误隔离 |
| [技术路径](docs/technical-path.md) | C API 绑定、有界 HTTP、测试隔离与发布要求 |
| [SQL 完整示例](docs/examples.sql) | 包含 CTAS、JOIN、月度统计、Parquet 读写示例 |
| [G1 宿主安全报告](docs/validation/g1-engine.md) | 宿主安全边界、零网络 Bind、取消及中断证据 |
| [G2 真实来源核验](docs/validation/g2-source.md) | 东方财富 HTTPS 来源核验证据与真实参数依据 |
| [G3 端到端冒烟](docs/validation/live-smoke.md) | 2024 全年 242 交易日物化、关联与聚合验收证据 |
| [发布与许可清单](docs/validation/distribution.md) | G4 分发检查清单、上游代码与数据归属说明 |

---

## 边界与约束说明
- **标的与来源**：当前产品支持沪深北股票日线和股票列表；联网来源需显式指定 `source='eastmoney'`。
- **日期上限**：单次日线查询最多 366 个自然日；超过限制返回 `DUCKAKI_LIMIT_EXCEEDED`。
- **单位**：股票成交量按来源“手”×100 输出为股。
- **开源许可**：本项目采用 [Apache-2.0](LICENSE)。数据由用户端直接请求来源；扩展产物不包含行情数据。
