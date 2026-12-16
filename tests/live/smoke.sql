-- =====================================================================
-- DuckAki End-to-End Smoke Test (002-adjust-datasets-release)
-- Extension: duckaki (C extension API, unstable struct abi: C_STRUCT_UNSTABLE)
-- Targets: DuckDB v1.5.4, v1.5.5, v1.5.6, v2.0.0
-- =====================================================================

-- 1. Capability Discovery (2 delivered datasets)
SELECT dataset, function_name, source, description FROM aki_datasets() ORDER BY dataset;

-- 2. Stock Daily with Adjustments (none, qfq, hfq)
CREATE TEMP TABLE daily_none AS
SELECT * FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney', adjust='none');

CREATE TEMP TABLE daily_qfq AS
SELECT * FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney', adjust='qfq');

CREATE TEMP TABLE daily_hfq AS
SELECT * FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney', adjust='hfq');

-- Verify volume invariance across adjustments on ex-dividend date (2024-06-14)
SELECT n.trade_date, n.volume_shares AS vol_none, q.volume_shares AS vol_qfq, h.volume_shares AS vol_hfq,
       n.close AS close_none, q.close AS close_qfq, h.close AS close_hfq
FROM daily_none n
JOIN daily_qfq q ON n.trade_date = q.trade_date
JOIN daily_hfq h ON n.trade_date = h.trade_date
ORDER BY n.trade_date;

-- 3. Weekend Query Verification (expect strictly 0 rows)
SELECT count(*) AS weekend_rows
FROM aki_stock_daily('sz000001', DATE '2024-01-06', DATE '2024-01-07', source='eastmoney');

-- 4. Stock List Discovery & Sampling
CREATE TEMP TABLE stock_list AS
SELECT * FROM aki_stock_list(source='eastmoney');

SELECT count(*) AS total_stocks,
       count(CASE WHEN exchange = 'sh' THEN 1 END) AS count_sh,
       count(CASE WHEN exchange = 'sz' THEN 1 END) AS count_sz,
       count(CASE WHEN exchange = 'bj' THEN 1 END) AS count_bj
FROM stock_list;

-- 5. Persistence & Parquet Export
CREATE TABLE persistent_smoke AS SELECT * FROM daily_none;
COPY persistent_smoke TO 'target/smoke_stock.parquet' (FORMAT PARQUET);

SELECT count(*) AS parquet_read_count FROM read_parquet('target/smoke_stock.parquet');
