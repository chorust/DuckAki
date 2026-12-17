use chrono::NaiveDate;
use std::collections::HashSet;
use std::fmt;
use std::time::Instant;

/// Maximum natural days allowed in a single request (inclusive).
pub const MAX_DATE_RANGE_DAYS: i64 = 366;
/// Maximum raw records allowed from source response.
pub const MAX_RAW_RECORDS: usize = 4096;
/// Maximum output records allowed.
pub const MAX_OUTPUT_RECORDS: usize = 366;
/// Maximum clist pages allowed.
pub const MAX_LIST_PAGES: usize = 100;
/// Maximum raw listings allowed from source.
pub const MAX_LIST_RECORDS: usize = 10000;
/// Maximum logical report requests for a single block-trade query.
pub const MAX_BLOCK_TRADE_REQUESTS: usize = 63;
/// Maximum block-trade rows returned by a single query.
pub const MAX_BLOCK_TRADE_RECORDS: usize = 4096;
/// Supported source in version 0.2.
pub const SUPPORTED_SOURCE: &str = "eastmoney";
/// Tencent daily source identifier.
pub const TENCENT_SOURCE: &str = "tencent";
/// Allowed adjustment values message shared across core and SQL bindings.
pub const ALLOWED_ADJUSTMENTS_MSG: &str = "allowed values: 'none', 'qfq', 'hfq'";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DuckAkiError {
    InvalidArgument(String),
    ExternalAccessDisabled(String),
    SourceAccess(String),
    SourceData(String),
    LimitExceeded(String),
    Internal(String),
}

impl fmt::Display for DuckAkiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DuckAkiError::InvalidArgument(msg) => write!(f, "DUCKAKI_INVALID_ARGUMENT: {msg}"),
            DuckAkiError::ExternalAccessDisabled(msg) => {
                write!(f, "DUCKAKI_EXTERNAL_ACCESS_DISABLED: {msg}")
            }
            DuckAkiError::SourceAccess(msg) => write!(f, "DUCKAKI_SOURCE_ACCESS: {msg}"),
            DuckAkiError::SourceData(msg) => write!(f, "DUCKAKI_SOURCE_DATA: {msg}"),
            DuckAkiError::LimitExceeded(msg) => write!(f, "DUCKAKI_LIMIT_EXCEEDED: {msg}"),
            DuckAkiError::Internal(msg) => write!(f, "DUCKAKI_INTERNAL: {msg}"),
        }
    }
}

impl std::error::Error for DuckAkiError {}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Adjustment {
    #[default]
    None,
    Qfq,
    Hfq,
}

impl Adjustment {
    pub fn parse(s: &str) -> Result<Self, DuckAkiError> {
        match s {
            "none" => Ok(Adjustment::None),
            "qfq" => Ok(Adjustment::Qfq),
            "hfq" => Ok(Adjustment::Hfq),
            _ => Err(DuckAkiError::InvalidArgument(format!(
                "invalid adjust '{s}', {ALLOWED_ADJUSTMENTS_MSG}"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Adjustment::None => "none",
            Adjustment::Qfq => "qfq",
            Adjustment::Hfq => "hfq",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DailySource {
    Eastmoney,
    Tencent,
}

impl DailySource {
    pub fn parse(source: &str) -> Result<Self, DuckAkiError> {
        validate_delivered_source("stock_daily", source)?;
        match source {
            SUPPORTED_SOURCE => Ok(Self::Eastmoney),
            TENCENT_SOURCE => Ok(Self::Tencent),
            _ => Err(DuckAkiError::Internal(format!(
                "delivered stock_daily source '{source}' has no adapter"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eastmoney => SUPPORTED_SOURCE,
            Self::Tencent => TENCENT_SOURCE,
        }
    }
}

fn validate_non_empty_source(source: &str) -> Result<(), DuckAkiError> {
    if source.is_empty() {
        return Err(DuckAkiError::InvalidArgument(
            "source parameter is required and cannot be empty".to_string(),
        ));
    }
    Ok(())
}

/// Validate a source against the single static capability declaration for `dataset`.
pub fn validate_delivered_source(dataset: &str, source: &str) -> Result<(), DuckAkiError> {
    validate_non_empty_source(source)?;
    if is_capability_delivered(dataset, source) {
        return Ok(());
    }
    let allowed: Vec<&str> = DELIVERED_CAPABILITIES
        .iter()
        .filter(|capability| capability.dataset == dataset)
        .map(|capability| capability.source)
        .collect();
    if allowed.is_empty() {
        return Err(DuckAkiError::InvalidArgument(format!(
            "{dataset} source '{source}' is not delivered by this build"
        )));
    }
    let formatted = allowed
        .iter()
        .map(|item| format!("'{item}'"))
        .collect::<Vec<_>>()
        .join(", ");
    Err(DuckAkiError::InvalidArgument(format!(
        "unsupported {dataset} source '{source}', allowed: {formatted}"
    )))
}

/// Validate the stock-list source against delivered capabilities.
pub fn validate_source(source: &str) -> Result<(), DuckAkiError> {
    validate_delivered_source("stock_list", source)
}

/// Validate a source accepted by the stock-daily entry point against delivered capabilities.
pub fn validate_daily_source(source: &str) -> Result<(), DuckAkiError> {
    validate_delivered_source("stock_daily", source)
}

/// Validate the inclusive natural-day range shared by networked stock entries.
pub fn validate_date_range(
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<i64, DuckAkiError> {
    if start_date > end_date {
        return Err(DuckAkiError::InvalidArgument(format!(
            "start_date ({start_date}) must be <= end_date ({end_date})"
        )));
    }

    let days = (end_date - start_date).num_days() + 1;
    if days > MAX_DATE_RANGE_DAYS {
        return Err(DuckAkiError::LimitExceeded(format!(
            "date range from {start_date} to {end_date} exceeds {MAX_DATE_RANGE_DAYS} days limit: got {days} days"
        )));
    }
    Ok(days)
}

pub fn is_stock_segment(market: &str, code: &str) -> bool {
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    match market {
        "sh" => {
            code.starts_with("600")
                || code.starts_with("601")
                || code.starts_with("603")
                || code.starts_with("605")
                || code.starts_with("688")
                || code.starts_with("689")
        }
        "sz" => {
            code.starts_with("000")
                || code.starts_with("001")
                || code.starts_with("002")
                || code.starts_with("003")
                || code.starts_with("300")
                || code.starts_with("301")
                || code.starts_with("302")
        }
        "bj" => code.starts_with("920"),
        _ => false,
    }
}

pub fn validate_stock_symbol(symbol: &str) -> Result<(), DuckAkiError> {
    if symbol.is_empty() {
        return Err(DuckAkiError::InvalidArgument(
            "symbol parameter is required and cannot be empty".to_string(),
        ));
    }
    if symbol.len() != 8 {
        return Err(DuckAkiError::InvalidArgument(format!(
            "invalid symbol '{symbol}': symbol must be 2 lowercase market letters followed by 6 digits"
        )));
    }
    let (market, code) = symbol.split_at(2);
    if !market.chars().all(|c| c.is_ascii_lowercase()) || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(DuckAkiError::InvalidArgument(format!(
            "invalid symbol '{symbol}': symbol must be 2 lowercase market letters followed by 6 digits"
        )));
    }

    if market == "bj" && (code.starts_with("43") || code.starts_with("83") || code.starts_with("87") || code.starts_with("88")) {
        return Err(DuckAkiError::InvalidArgument(format!(
            "bj 43/83/87/88 is deprecated, please use 920xxx (got '{symbol}')"
        )));
    }
    if market == "sz" && code.starts_with("16") {
        return Err(DuckAkiError::InvalidArgument(format!(
            "sz 16xxxx is LOF, LOF is not supported (got '{symbol}')"
        )));
    }
    if is_stock_segment(market, code) {
        return Ok(());
    }

    Err(DuckAkiError::InvalidArgument(format!(
        "unsupported stock symbol '{symbol}', allowed segments: sh 600/601/603/605/688/689, sz 000/001/002/003/300/301/302, bj 920"
    )))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyRequest {
    pub symbol: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub source: String,
    pub adjust: Adjustment,
}

impl DailyRequest {
    pub fn new(
        symbol: impl Into<String>,
        start_date: NaiveDate,
        end_date: NaiveDate,
        source: impl Into<String>,
    ) -> Result<Self, DuckAkiError> {
        Self::with_adjust(symbol, start_date, end_date, source, Adjustment::None)
    }

    pub fn with_adjust(
        symbol: impl Into<String>,
        start_date: NaiveDate,
        end_date: NaiveDate,
        source: impl Into<String>,
        adjust: Adjustment,
    ) -> Result<Self, DuckAkiError> {
        let symbol = symbol.into();
        let source = source.into();

        validate_daily_source(&source)?;
        validate_stock_symbol(&symbol)?;
        validate_date_range(start_date, end_date)?;

        Ok(Self {
            symbol,
            start_date,
            end_date,
            source,
            adjust,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyRecord {
    pub symbol: String,
    pub trade_date: NaiveDate,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume_shares: Option<i64>,
    pub amount: Option<f64>,
    pub currency: String,
    pub source: String,
    pub adjustment: String,
    pub fetched_at_micros: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FetchBatch {
    pub records: Vec<DailyRecord>,
    pub fetched_at_micros: i64,
}

impl FetchBatch {
    pub fn validate_and_create(
        records: Vec<DailyRecord>,
        request: &DailyRequest,
        fetched_at_micros: i64,
    ) -> Result<Self, DuckAkiError> {
        Self::validate_and_create_inner(records, request, fetched_at_micros, None)
    }

    pub fn validate_and_create_with_deadline(
        records: Vec<DailyRecord>,
        request: &DailyRequest,
        fetched_at_micros: i64,
        deadline: Instant,
    ) -> Result<Self, DuckAkiError> {
        Self::validate_and_create_inner(records, request, fetched_at_micros, Some(deadline))
    }

    fn validate_and_create_inner(
        records: Vec<DailyRecord>,
        request: &DailyRequest,
        fetched_at_micros: i64,
        deadline: Option<Instant>,
    ) -> Result<Self, DuckAkiError> {
        let mut seen_keys = HashSet::new();
        let mut filtered = Vec::new();

        for record in records {
            if deadline.is_some_and(|limit| Instant::now() >= limit) {
                return Err(DuckAkiError::SourceAccess(format!(
                    "[{}] request deadline exceeded during batch validation",
                    request.source
                )));
            }

            // Check non-finite numbers (zero or negative prices ARE allowed in qfq)
            if !record.open.is_finite()
                || !record.high.is_finite()
                || !record.low.is_finite()
                || !record.close.is_finite()
            {
                return Err(DuckAkiError::SourceData(format!(
                    "[{}] non-finite price encountered on {}",
                    request.source, record.trade_date
                )));
            }
            if let Some(amt) = record.amount {
                if !amt.is_finite() || amt < 0.0 {
                    return Err(DuckAkiError::SourceData(format!(
                        "[{}] invalid amount {} on {}",
                        request.source, amt, record.trade_date
                    )));
                }
            }
            if let Some(vol) = record.volume_shares {
                if vol < 0 {
                    return Err(DuckAkiError::SourceData(format!(
                        "[{}] negative volume {} on {}",
                        request.source, vol, record.trade_date
                    )));
                }
            }
            // Key uniqueness check: (symbol, trade_date, source, adjustment)
            let key = (
                record.symbol.clone(),
                record.trade_date,
                record.source.clone(),
                record.adjustment.clone(),
            );
            if !seen_keys.insert(key) {
                return Err(DuckAkiError::SourceData(format!(
                    "[{}] duplicate record key for {} on {}",
                    request.source, record.symbol, record.trade_date
                )));
            }

            // Filter within user requested range
            if record.trade_date >= request.start_date && record.trade_date <= request.end_date {
                filtered.push(record);
            }
        }
        if deadline.is_some_and(|limit| Instant::now() >= limit) {
            return Err(DuckAkiError::SourceAccess(format!(
                "[{}] request deadline exceeded during batch validation",
                request.source
            )));
        }

        if filtered.len() > MAX_OUTPUT_RECORDS {
            return Err(DuckAkiError::LimitExceeded(format!(
                "output record count {} exceeds maximum {}",
                filtered.len(),
                MAX_OUTPUT_RECORDS
            )));
        }

        Ok(Self {
            records: filtered,
            fetched_at_micros,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockTradeRequest {
    pub symbol: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub source: String,
}

impl BlockTradeRequest {
    pub fn new(
        symbol: impl Into<String>,
        start_date: NaiveDate,
        end_date: NaiveDate,
        source: impl Into<String>,
    ) -> Result<Self, DuckAkiError> {
        let symbol = symbol.into();
        let source = source.into();
        validate_delivered_source("stock_block_trades", &source)?;
        validate_stock_symbol(&symbol)?;
        let (market, code) = symbol.split_at(2);
        if !matches!(market, "sh" | "sz") || (market == "sh" && code.starts_with("689")) {
            return Err(DuckAkiError::InvalidArgument(format!(
                "unsupported block-trade symbol '{symbol}', only Shanghai and Shenzhen A shares are supported"
            )));
        }
        validate_date_range(start_date, end_date)?;
        Ok(Self {
            symbol,
            start_date,
            end_date,
            source,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockTradeRecord {
    pub symbol: String,
    pub trade_date: NaiveDate,
    pub deal_price: f64,
    pub volume_shares: i64,
    pub amount: f64,
    pub premium_ratio: Option<f64>,
    pub buyer_branch: Option<String>,
    pub seller_branch: Option<String>,
    pub currency: String,
    pub source: String,
    pub fetched_at_micros: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockTradeBatch {
    pub records: Vec<BlockTradeRecord>,
    pub fetched_at_micros: i64,
}

impl BlockTradeBatch {
    pub fn validate_and_create(
        records: Vec<BlockTradeRecord>,
        request: &BlockTradeRequest,
        fetched_at_micros: i64,
    ) -> Result<Self, DuckAkiError> {
        Self::validate_and_create_inner(records, request, fetched_at_micros, None)
    }

    pub fn validate_and_create_with_deadline(
        records: Vec<BlockTradeRecord>,
        request: &BlockTradeRequest,
        fetched_at_micros: i64,
        deadline: Instant,
    ) -> Result<Self, DuckAkiError> {
        Self::validate_and_create_inner(records, request, fetched_at_micros, Some(deadline))
    }

    fn validate_and_create_inner(
        records: Vec<BlockTradeRecord>,
        request: &BlockTradeRequest,
        fetched_at_micros: i64,
        deadline: Option<Instant>,
    ) -> Result<Self, DuckAkiError> {
        if records.len() > MAX_BLOCK_TRADE_RECORDS {
            return Err(DuckAkiError::LimitExceeded(format!(
                "block-trade record count {} exceeds maximum {MAX_BLOCK_TRADE_RECORDS}",
                records.len()
            )));
        }
        for record in &records {
            if deadline.is_some_and(|limit| Instant::now() >= limit) {
                return Err(DuckAkiError::SourceAccess(format!(
                    "[{}] request deadline exceeded during batch validation",
                    request.source
                )));
            }
            if record.symbol != request.symbol
                || record.source != request.source
                || record.currency != "CNY"
                || record.trade_date < request.start_date
                || record.trade_date > request.end_date
            {
                return Err(DuckAkiError::SourceData(format!(
                    "[{}] block-trade record identity or range does not match the request",
                    request.source
                )));
            }
            if !record.deal_price.is_finite()
                || record.deal_price <= 0.0
                || record.volume_shares <= 0
                || !record.amount.is_finite()
                || record.amount <= 0.0
                || record.premium_ratio.is_some_and(|value| !value.is_finite())
            {
                return Err(DuckAkiError::SourceData(format!(
                    "[{}] invalid block-trade value on {}",
                    request.source, record.trade_date
                )));
            }
        }
        if deadline.is_some_and(|limit| Instant::now() >= limit) {
            return Err(DuckAkiError::SourceAccess(format!(
                "[{}] request deadline exceeded during batch validation",
                request.source
            )));
        }
        Ok(Self {
            records,
            fetched_at_micros,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRequest {
    pub source: String,
}

impl ListRequest {
    pub fn new(source: impl Into<String>) -> Result<Self, DuckAkiError> {
        let source = source.into();
        validate_source(&source)?;
        Ok(Self { source })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockListing {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub source: String,
    pub fetched_at_micros: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    pub dataset: &'static str,
    pub function_name: &'static str,
    pub source: &'static str,
    pub description: &'static str,
}

pub static DELIVERED_CAPABILITIES: &[Capability] = &[
    #[cfg(feature = "delivered-eastmoney")]
    Capability {
        dataset: "stock_daily",
        function_name: "aki_stock_daily",
        source: SUPPORTED_SOURCE,
        description: "沪深北 A 股历史日线；adjust 可选 none/qfq/hfq；最多 366 自然日",
    },
    #[cfg(feature = "delivered-tencent-daily")]
    Capability {
        dataset: "stock_daily",
        function_name: "aki_stock_daily",
        source: TENCENT_SOURCE,
        description: "腾讯沪深北 A 股历史日线；adjust 可选 none/qfq/hfq；最多 366 自然日",
    },
    #[cfg(feature = "delivered-eastmoney")]
    Capability {
        dataset: "stock_list",
        function_name: "aki_stock_list",
        source: SUPPORTED_SOURCE,
        description: "沪深北 A 股代码与名称快照；含来源仍列出的退市股票",
    },
    #[cfg(feature = "delivered-eastmoney-block-trades")]
    Capability {
        dataset: "stock_block_trades",
        function_name: "aki_stock_block_trades",
        source: SUPPORTED_SOURCE,
        description: "沪深 A 股东方财富逐笔大宗交易；最多 366 自然日",
    },
];

pub fn is_capability_delivered(dataset: &str, source: &str) -> bool {
    DELIVERED_CAPABILITIES
        .iter()
        .any(|capability| capability.dataset == dataset && capability.source == source)
}

pub(crate) fn fetch_and_validate_daily(
    request: &DailyRequest,
) -> Result<FetchBatch, DuckAkiError> {
    match DailySource::parse(&request.source)? {
        DailySource::Eastmoney => crate::eastmoney::fetch_and_validate(request),
        DailySource::Tencent => crate::tencent::fetch_and_validate(request),
    }
}

pub(crate) fn fetch_and_validate_block_trades(
    request: &BlockTradeRequest,
) -> Result<BlockTradeBatch, DuckAkiError> {
    validate_delivered_source("stock_block_trades", &request.source)?;
    crate::eastmoney_block::fetch_and_validate(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_requests() {
        let d = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        let req = DailyRequest::new("sz000001", d, d, "eastmoney").unwrap();
        assert_eq!(req.symbol, "sz000001");
        assert_eq!(req.source, "eastmoney");

        // Leap year 366 days
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 12, 31).unwrap();
        assert_eq!((end - start).num_days() + 1, 366);
        assert!(DailyRequest::new("sz000001", start, end, "eastmoney").is_ok());

        // Shanghai & Beijing stock
        assert!(DailyRequest::new("sh600519", d, d, "eastmoney").is_ok());
        assert!(DailyRequest::new("bj920992", d, d, "eastmoney").is_ok());
    }

    #[test]
    fn test_date_exceeds_366_days() {
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
        let err = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap_err();
        assert!(matches!(err, DuckAkiError::LimitExceeded(_)));
        assert!(err.to_string().starts_with("DUCKAKI_LIMIT_EXCEEDED:"));
    }

    #[test]
    fn test_inverted_dates() {
        let start = NaiveDate::from_ymd_opt(2024, 2, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let err = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap_err();
        assert!(matches!(err, DuckAkiError::InvalidArgument(_)));
        assert!(err.to_string().starts_with("DUCKAKI_INVALID_ARGUMENT:"));
    }

    #[test]
    fn test_unsupported_symbol() {
        let d = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        // Unsupported symbol passed to stock daily
        let err = DailyRequest::new("sh123456", d, d, "eastmoney").unwrap_err();
        assert!(matches!(err, DuckAkiError::InvalidArgument(_)));
        assert!(err.to_string().contains("unsupported stock symbol"));

        // Deprecated BJ prefix
        let err = DailyRequest::new("bj832317", d, d, "eastmoney").unwrap_err();
        assert!(matches!(err, DuckAkiError::InvalidArgument(_)));
        assert!(err.to_string().contains("deprecated"));
    }

    #[test]
    fn test_unsupported_source() {
        let d = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        let err = DailyRequest::new("sz000001", d, d, "akshare").unwrap_err();
        assert!(matches!(err, DuckAkiError::InvalidArgument(_)));
        assert!(err.to_string().contains("eastmoney"));
    }

    #[test]
    fn test_empty_source_and_symbol() {
        let d = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        assert!(DailyRequest::new("", d, d, "eastmoney").is_err());
        assert!(DailyRequest::new("sz000001", d, d, "").is_err());
    }

    #[test]
    fn test_expired_batch_deadline_is_source_access() {
        let trade_date = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        let request = DailyRequest::new("sz000001", trade_date, trade_date, "eastmoney").unwrap();
        let record = DailyRecord {
            symbol: "sz000001".to_string(),
            trade_date,
            open: 1.0,
            high: 1.0,
            low: 1.0,
            close: 1.0,
            volume_shares: Some(0),
            amount: Some(0.0),
            currency: "CNY".to_string(),
            source: "eastmoney".to_string(),
            adjustment: "none".to_string(),
            fetched_at_micros: 0,
        };
        let deadline = std::time::Instant::now() - std::time::Duration::from_millis(1);

        let err = FetchBatch::validate_and_create_with_deadline(vec![record], &request, 0, deadline)
            .unwrap_err();
        assert!(matches!(err, DuckAkiError::SourceAccess(_)));
    }

    #[test]
    fn test_capabilities_configuration() {
        let expected_count = 2 * cfg!(feature = "delivered-eastmoney") as usize
            + cfg!(feature = "delivered-tencent-daily") as usize
            + cfg!(feature = "delivered-eastmoney-block-trades") as usize;
        assert_eq!(DELIVERED_CAPABILITIES.len(), expected_count);

        let mut keys = HashSet::new();
        for capability in DELIVERED_CAPABILITIES {
            assert!(keys.insert((capability.dataset, capability.source)));
        }
        assert_eq!(
            is_capability_delivered("stock_daily", "tencent"),
            cfg!(feature = "delivered-tencent-daily")
        );
        assert_eq!(
            is_capability_delivered("stock_block_trades", SUPPORTED_SOURCE),
            cfg!(feature = "delivered-eastmoney-block-trades")
        );
    }

    #[test]
    fn test_sources_are_validated_per_entry() {
        let day = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        assert_eq!(
            DailyRequest::new("sh689009", day, day, "tencent").is_ok(),
            cfg!(feature = "delivered-tencent-daily")
        );
        assert!(DailyRequest::new("sh689009", day, day, "akshare").is_err());
        assert!(ListRequest::new("tencent").is_err());
    }

    #[test]
    fn block_trade_request_reuses_date_rules_and_restricts_sources_and_markets() {
        let day = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        assert_eq!(
            BlockTradeRequest::new("sh688981", day, day, "eastmoney").is_ok(),
            cfg!(feature = "delivered-eastmoney-block-trades")
        );
        assert_eq!(
            BlockTradeRequest::new("sz000001", day, day, "eastmoney").is_ok(),
            cfg!(feature = "delivered-eastmoney-block-trades")
        );
        for symbol in ["sh689009", "bj920599", "sh123456"] {
            assert!(BlockTradeRequest::new(symbol, day, day, "eastmoney").is_err());
        }
        assert!(BlockTradeRequest::new("sh600519", day, day, "tencent").is_err());

        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 12, 31).unwrap();
        assert_eq!(
            BlockTradeRequest::new("sz000001", start, end, "eastmoney").is_ok(),
            cfg!(feature = "delivered-eastmoney-block-trades")
        );
        if cfg!(feature = "delivered-eastmoney-block-trades") {
            let too_long = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
            assert!(matches!(
                BlockTradeRequest::new("sz000001", start, too_long, "eastmoney"),
                Err(DuckAkiError::LimitExceeded(_))
            ));
        }
    }
}
