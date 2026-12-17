-- =====================================================================
-- DuckAki SQL Usage Examples (v0.3.0)
-- Default source combinations: stock_daily/eastmoney, stock_daily/tencent, stock_list/eastmoney, stock_block_trades/eastmoney
-- DuckDB targets: v1.5.4, v1.5.5, v1.5.6, v2.0.0
-- =====================================================================

-- Load the extension from a local standard-name artifact.
LOAD '/path/to/duckaki.duckdb_extension';

-- Discover the datasets registered in this build (offline).
SELECT dataset, function_name, source, description
FROM aki_datasets()
ORDER BY dataset;

-- Query unadjusted stock daily bars.
SELECT symbol, trade_date, open, high, low, close,
       volume_shares, amount, currency, adjustment
FROM aki_stock_daily(
    'sz000001', DATE '2024-06-10', DATE '2024-06-20',
    source='eastmoney'
)
ORDER BY trade_date;

-- Query forward-adjusted bars. The adjustment is provided by Eastmoney.
SELECT symbol, trade_date, open, high, low, close,
       volume_shares, amount, adjustment
FROM aki_stock_daily(
    'sz000001', DATE '2024-06-10', DATE '2024-06-20',
    source='eastmoney', adjust='qfq'
)
ORDER BY trade_date;

-- Compare stock prices and verify the returned adjustment labels.
SELECT
    n.trade_date,
    n.close AS unadjusted_close,
    q.close AS qfq_close,
    h.close AS hfq_close,
    n.volume_shares,
    n.amount
FROM aki_stock_daily(
    'sz000001', DATE '2024-06-13', DATE '2024-06-17',
    source='eastmoney', adjust='none'
) n
JOIN aki_stock_daily(
    'sz000001', DATE '2024-06-13', DATE '2024-06-17',
    source='eastmoney', adjust='qfq'
) q USING (trade_date)
JOIN aki_stock_daily(
    'sz000001', DATE '2024-06-13', DATE '2024-06-17',
    source='eastmoney', adjust='hfq'
) h USING (trade_date)
ORDER BY n.trade_date;

-- Materialize a stock-list snapshot for repeated local queries.
CREATE TEMP TABLE stock_list_snapshot AS
SELECT symbol, name, exchange, source, fetched_at
FROM aki_stock_list(source='eastmoney');

SELECT exchange, count(*) AS symbol_count
FROM stock_list_snapshot
GROUP BY exchange
ORDER BY exchange;

-- Join a local watchlist with daily bars.
CREATE TEMP TABLE watchlist (symbol VARCHAR, target_price DOUBLE);
INSERT INTO watchlist VALUES ('sz000001', 10.0);

SELECT w.symbol, d.trade_date, d.close, w.target_price,
       round(w.target_price - d.close, 2) AS price_gap
FROM watchlist w
JOIN aki_stock_daily(
    'sz000001', DATE '2024-06-10', DATE '2024-06-20',
    source='eastmoney', adjust='qfq'
) d USING (symbol)
ORDER BY d.trade_date;

-- Persist a bounded daily query to Parquet, then read it offline.
COPY (
    SELECT *
    FROM aki_stock_daily(
        'sz000001', DATE '2024-01-01', DATE '2024-12-31',
        source='eastmoney', adjust='qfq'
    )
) TO 'sz000001_2024_qfq.parquet' (FORMAT PARQUET);

SELECT count(*) AS trading_days,
       min(trade_date) AS first_date,
       max(trade_date) AS last_date
FROM read_parquet('sz000001_2024_qfq.parquet');

-- Query Tencent daily bars (all 12 columns).
SELECT symbol, trade_date, open, high, low, close,
       volume_shares, amount, currency, source, adjustment, fetched_at
FROM aki_stock_daily(
    'sh600519', DATE '2024-06-18', DATE '2024-06-19',
    source='tencent', adjust='none'
)
ORDER BY trade_date;

-- Materialize Eastmoney block trades (enabled by default), then join them to matching daily bars.
CREATE TEMP TABLE block_trade_snapshot AS
SELECT symbol, trade_date, deal_price, volume_shares, amount,
       premium_ratio, buyer_branch, seller_branch, currency, source, fetched_at
FROM aki_stock_block_trades(
    'sh688981', DATE '2026-12-11', DATE '2026-12-11',
    source='eastmoney'
);

SELECT b.symbol, b.trade_date, b.deal_price, b.volume_shares, b.amount,
       b.premium_ratio, b.buyer_branch, b.seller_branch, b.currency,
       b.source, b.fetched_at, d.close AS daily_close
FROM block_trade_snapshot b
JOIN aki_stock_daily(
    'sh688981', DATE '2026-12-11', DATE '2026-12-11',
    source='eastmoney', adjust='none'
) d USING (symbol, trade_date)
ORDER BY b.trade_date, b.deal_price, b.volume_shares;

