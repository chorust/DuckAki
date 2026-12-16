use crate::core::{
    is_stock_segment, Adjustment, DailyRecord, DailyRequest, DuckAkiError, FetchBatch,
    ListRequest, StockListing, MAX_LIST_PAGES, MAX_LIST_RECORDS, MAX_RAW_RECORDS,
    SUPPORTED_SOURCE,
};
use chrono::{NaiveDate, Utc};
use serde_json::Value;
use std::collections::HashSet;
use std::io::Read;
use std::time::{Duration, Instant};

pub const PROD_ENDPOINT: &str = "https://push2his.eastmoney.com/api/qt/stock/kline/get";
pub const PROD_LIST_ENDPOINT: &str = "https://push2.eastmoney.com/api/qt/clist/get";
pub const MAX_HEADER_SIZE: usize = 32 * 1024;
pub const MAX_BODY_SIZE: usize = 1024 * 1024;
pub const MAX_LIST_BODY_SIZE: usize = 64 * 1024;

fn resolve_endpoint() -> Result<String, DuckAkiError> {
    #[cfg(feature = "test-support")]
    {
        if let Ok(endpoint) = std::env::var("DUCKAKI_TEST_ENDPOINT") {
            let endpoint = endpoint.trim();
            if !endpoint.is_empty() {
                if is_loopback_url(endpoint) {
                    return Ok(endpoint.to_string());
                } else {
                    return Err(DuckAkiError::Internal(format!(
                        "DUCKAKI_TEST_ENDPOINT must be a loopback URL, got: {endpoint}"
                    )));
                }
            }
        }
    }

    Ok(PROD_ENDPOINT.to_string())
}

fn resolve_list_endpoint() -> Result<String, DuckAkiError> {
    #[cfg(feature = "test-support")]
    {
        if let Ok(endpoint) = std::env::var("DUCKAKI_TEST_LIST_ENDPOINT") {
            let endpoint = endpoint.trim();
            if !endpoint.is_empty() {
                if is_loopback_url(endpoint) {
                    return Ok(endpoint.to_string());
                } else {
                    return Err(DuckAkiError::Internal(format!(
                        "DUCKAKI_TEST_LIST_ENDPOINT must be a loopback URL, got: {endpoint}"
                    )));
                }
            }
        }
        if let Ok(endpoint) = std::env::var("DUCKAKI_TEST_ENDPOINT") {
            let endpoint = endpoint.trim();
            if !endpoint.is_empty() && is_loopback_url(endpoint) {
                return Ok(format!("{endpoint}/clist"));
            }
        }
    }

    Ok(PROD_LIST_ENDPOINT.to_string())
}

#[cfg(feature = "test-support")]
fn is_loopback_url(url: &str) -> bool {
    [
        "http://127.0.0.1:",
        "http://localhost:",
        "http://[::1]:",
        "https://127.0.0.1:",
        "https://localhost:",
        "https://[::1]:",
    ]
    .iter()
    .any(|prefix| url.starts_with(prefix))
}

#[cfg(feature = "test-support")]
fn request_timeout_for_url(url: &str, default_secs: u64) -> Duration {
    if is_loopback_url(url) {
        if let Some(timeout_ms) = std::env::var("DUCKAKI_TEST_TIMEOUT_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|timeout_ms| *timeout_ms > 0)
        {
            return Duration::from_millis(timeout_ms);
        }
    }
    Duration::from_secs(default_secs)
}

#[cfg(not(feature = "test-support"))]
fn request_timeout_for_url(_url: &str, default_secs: u64) -> Duration {
    Duration::from_secs(default_secs)
}

fn check_deadline(deadline: Instant, stage: &str) -> Result<(), DuckAkiError> {
    if Instant::now() >= deadline {
        return Err(DuckAkiError::SourceAccess(format!(
            "[{SUPPORTED_SOURCE}] request deadline exceeded during {stage}"
        )));
    }
    Ok(())
}

fn market_id(market: &str) -> Result<i64, DuckAkiError> {
    match market {
        "sh" => Ok(1),
        "sz" | "bj" => Ok(0),
        _ => Err(DuckAkiError::InvalidArgument(format!(
            "unsupported market '{market}'"
        ))),
    }
}

pub fn symbol_to_secid(market: &str, code: &str) -> Result<String, DuckAkiError> {
    let id = market_id(market)?;
    Ok(format!("{id}.{code}"))
}

fn adjustment_to_fqt(adjust: Adjustment) -> u8 {
    match adjust {
        Adjustment::None => 0,
        Adjustment::Qfq => 1,
        Adjustment::Hfq => 2,
    }
}

fn encode_query_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            encoded.push(HEX[(byte >> 4) as usize] as char);
            encoded.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }
    encoded
}

fn append_query_pairs(base_url: &str, pairs: &[(&str, String)]) -> String {
    let mut out = String::from(base_url);
    let mut sep = if base_url.contains('?') { '&' } else { '?' };
    for (key, value) in pairs {
        out.push(sep);
        sep = '&';
        out.push_str(&encode_query_component(key));
        out.push('=');
        out.push_str(&encode_query_component(value));
    }
    out
}

fn kline_query_params(req: &DailyRequest) -> Result<Vec<(&'static str, String)>, DuckAkiError> {
    let (market, code) = req.symbol.split_at(2);
    let secid = symbol_to_secid(market, code)?;
    Ok(vec![
        ("secid", secid),
        ("beg", req.start_date.format("%Y%m%d").to_string()),
        ("end", req.end_date.format("%Y%m%d").to_string()),
        ("klt", "101".to_string()),
        ("fqt", adjustment_to_fqt(req.adjust).to_string()),
        ("fields1", "f1,f2,f3,f4,f5,f6".to_string()),
        (
            "fields2",
            "f51,f52,f53,f54,f55,f56,f57,f58,f59,f60,f61,f116".to_string(),
        ),
    ])
}

fn list_query_params(pn: usize) -> Vec<(&'static str, String)> {
    vec![
        ("pn", pn.to_string()),
        ("pz", "100".to_string()),
        ("po", "1".to_string()),
        ("np", "1".to_string()),
        ("fltt", "2".to_string()),
        ("invt", "2".to_string()),
        ("fid", "f12".to_string()),
        ("fields", "f12,f13,f14".to_string()),
        (
            "fs",
            "m:0+t:6,m:0+t:80,m:1+t:2,m:1+t:23,m:0+t:81+s:2048".to_string(),
        ),
    ]
}

pub fn build_url(base_url: &str, req: &DailyRequest) -> Result<String, DuckAkiError> {
    let params = kline_query_params(req)?;
    Ok(append_query_pairs(base_url, &params))
}

pub fn build_list_page_url(base_url: &str, pn: usize) -> String {
    let params = list_query_params(pn);
    append_query_pairs(base_url, &params)
}

pub fn http_get(url: &str) -> Result<String, DuckAkiError> {
    let deadline = Instant::now() + request_timeout_for_url(url, 30);
    http_get_until_max_body(url, &[], deadline, MAX_BODY_SIZE)
}

fn http_get_until(
    base_url: &str,
    query_pairs: &[(&str, String)],
    deadline: Instant,
) -> Result<String, DuckAkiError> {
    http_get_until_max_body(base_url, query_pairs, deadline, MAX_BODY_SIZE)
}

fn http_get_until_max_body(
    base_url: &str,
    query_pairs: &[(&str, String)],
    deadline: Instant,
    max_body_size: usize,
) -> Result<String, DuckAkiError> {
    check_deadline(deadline, "request setup")?;
    let remaining = deadline.saturating_duration_since(Instant::now());
    let phase_timeout = remaining.min(Duration::from_secs(5));
    let config = ureq::config::Config::builder()
        .timeout_global(Some(remaining))
        .timeout_resolve(Some(phase_timeout))
        .timeout_connect(Some(phase_timeout))
        .timeout_recv_body(Some(remaining))
        .max_redirects(0)
        .max_response_header_size(MAX_HEADER_SIZE)
        .http_status_as_error(false)
        .build();

    let agent: ureq::Agent = config.new_agent();
    let request = agent
        .get(base_url)
        .query_pairs(query_pairs.iter().map(|(k, v)| (*k, v.as_str())));

    let resp = match request.call() {
        Ok(r) => r,
        Err(ureq::Error::LargeResponseHeader(actual, limit)) => {
            return Err(DuckAkiError::LimitExceeded(format!(
                "[{SUPPORTED_SOURCE}] response header size {actual} exceeds {limit} bytes limit"
            )));
        }
        Err(e) => {
            let msg = e.to_string();
            return Err(DuckAkiError::SourceAccess(format!(
                "[{SUPPORTED_SOURCE}] connection/request error: {msg}"
            )));
        }
    };

    check_deadline(deadline, "response headers")?;
    let status = resp.status().as_u16();
    if status < 200 || status >= 300 {
        return Err(DuckAkiError::SourceAccess(format!(
            "[{SUPPORTED_SOURCE}] http_status={status}"
        )));
    }

    let reader = resp.into_body().into_reader();
    let mut buf = Vec::new();
    let take_limit = (max_body_size + 1) as u64;
    match reader.take(take_limit).read_to_end(&mut buf) {
        Ok(_) => {
            if buf.len() > max_body_size {
                return Err(DuckAkiError::LimitExceeded(format!(
                    "[{SUPPORTED_SOURCE}] response body exceeds {} bytes limit",
                    max_body_size
                )));
            }
        }
        Err(e) => {
            return Err(DuckAkiError::SourceAccess(format!(
                "[{SUPPORTED_SOURCE}] read body failed: {e}"
            )));
        }
    }
    check_deadline(deadline, "response body")?;

    String::from_utf8(buf).map_err(|e| {
        DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] body is not valid UTF-8: {e}"))
    })
}

pub fn parse_raw_volume_to_shares(vol_str: &str) -> Result<i64, DuckAkiError> {
    let s = vol_str.trim();
    if s.is_empty() {
        return Err(DuckAkiError::SourceData(
            "empty volume string is not allowed".to_string(),
        ));
    }

    let (whole_str, frac_str) = match s.split_once('.') {
        Some((whole, frac)) if !frac.contains('.') => (whole, Some(frac)),
        Some(_) => {
            return Err(DuckAkiError::SourceData(format!(
                "invalid volume format: {s}"
            )));
        }
        None => (s, None),
    };
    if whole_str.is_empty()
        || !whole_str.bytes().all(|byte| byte.is_ascii_digit())
        || frac_str.is_some_and(|frac| {
            frac.is_empty() || !frac.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(DuckAkiError::SourceData(format!(
            "invalid non-negative volume format: {s}"
        )));
    }

    let whole: i64 = whole_str.parse().map_err(|_| {
        DuckAkiError::SourceData(format!("invalid volume integer part: {whole_str}"))
    })?;
    let mut frac_cents = 0i64;
    if let Some(frac_str) = frac_str {
        if frac_str.len() > 2 {
            let (first_two, rest) = frac_str.split_at(2);
            if rest.bytes().any(|byte| byte != b'0') {
                return Err(DuckAkiError::SourceData(format!(
                    "volume {s} hands does not convert to integer shares"
                )));
            }
            frac_cents = first_two.parse().map_err(|_| {
                DuckAkiError::SourceData(format!("invalid volume fraction: {frac_str}"))
            })?;
        } else if frac_str.len() == 2 {
            frac_cents = frac_str.parse().map_err(|_| {
                DuckAkiError::SourceData(format!("invalid volume fraction: {frac_str}"))
            })?;
        } else {
            frac_cents = frac_str.parse::<i64>().map_err(|_| {
                DuckAkiError::SourceData(format!("invalid volume fraction: {frac_str}"))
            })? * 10;
        }
    }

    whole
        .checked_mul(100)
        .and_then(|value| value.checked_add(frac_cents))
        .ok_or_else(|| DuckAkiError::LimitExceeded(format!("volume {s} overflowed i64 shares")))
}

pub fn parse_kline_response(
    body: &str,
    req: &DailyRequest,
    fetched_at_micros: i64,
) -> Result<Vec<DailyRecord>, DuckAkiError> {
    let deadline = Instant::now() + Duration::from_secs(30);
    parse_kline_response_until(body, req, fetched_at_micros, deadline)
}

fn parse_kline_response_until(
    body: &str,
    req: &DailyRequest,
    fetched_at_micros: i64,
    deadline: Instant,
) -> Result<Vec<DailyRecord>, DuckAkiError> {
    let json: Value = serde_json::from_str(body).map_err(|e| {
        DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] JSON decode error: {e}"))
    })?;
    check_deadline(deadline, "JSON parsing")?;

    let rc = json.get("rc").and_then(|v| v.as_i64()).ok_or_else(|| {
        DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] missing or invalid 'rc' in envelope"))
    })?;
    if rc != 0 {
        return Err(DuckAkiError::SourceData(format!(
            "[{SUPPORTED_SOURCE}] envelope error: rc={rc}"
        )));
    }

    let data = match json.get("data") {
        Some(Value::Object(map)) => map,
        Some(Value::Null) | None => {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] envelope data is null or missing"
            )));
        }
        _ => {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] envelope data is not an object"
            )));
        }
    };

    // Identity check against req.symbol
    let (expected_market_str, expected_code) = req.symbol.split_at(2);
    let expected_market_id = market_id(expected_market_str)?;

    let code = data.get("code").and_then(|v| v.as_str()).ok_or_else(|| {
        DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] missing 'code' in envelope data"))
    })?;
    if code != expected_code {
        return Err(DuckAkiError::SourceData(format!(
            "[{SUPPORTED_SOURCE}] unexpected code in response: expected '{expected_code}', got '{code}'"
        )));
    }

    let market = data.get("market").and_then(|v| v.as_i64()).ok_or_else(|| {
        DuckAkiError::SourceData(format!(
            "[{SUPPORTED_SOURCE}] missing 'market' in envelope data"
        ))
    })?;
    if market != expected_market_id {
        return Err(DuckAkiError::SourceData(format!(
            "[{SUPPORTED_SOURCE}] unexpected market: expected {expected_market_id}, got {market}"
        )));
    }

    let klines = match data.get("klines") {
        Some(Value::Array(arr)) => arr,
        Some(Value::Null) | None => {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] missing 'klines' array in envelope data"
            )));
        }
        _ => {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] 'klines' is not an array"
            )));
        }
    };

    if klines.is_empty() {
        check_deadline(deadline, "response validation")?;
        return Ok(Vec::new());
    }

    if klines.len() > MAX_RAW_RECORDS {
        return Err(DuckAkiError::LimitExceeded(format!(
            "[{SUPPORTED_SOURCE}] raw record count {} exceeds maximum {}",
            klines.len(),
            MAX_RAW_RECORDS
        )));
    }

    let mut records = Vec::with_capacity(klines.len());
    let mut seen_dates = HashSet::new();
    for item in klines {
        check_deadline(deadline, "record parsing")?;
        let line = item.as_str().ok_or_else(|| {
            DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] kline item is not a string"))
        })?;
        let fields: Vec<&str> = line.split(',').collect();
        if fields.len() != 11 {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] expected 11 fields per kline row, got {}: '{}'",
                fields.len(),
                line
            )));
        }

        // 1: trade_date (YYYY-MM-DD)
        let trade_date = NaiveDate::parse_from_str(fields[0].trim(), "%Y-%m-%d").map_err(|e| {
            DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] invalid date '{}': {e}",
                fields[0]
            ))
        })?;

        // Reject duplicates within batch
        if !seen_dates.insert(trade_date) {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] duplicate trade date in response: {trade_date}"
            )));
        }

        // 2: open
        let open: f64 = fields[1].trim().parse().map_err(|_| {
            DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] invalid open '{}'", fields[1]))
        })?;
        if !open.is_finite() {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] non-finite open price on {trade_date}"
            )));
        }

        // 3: close
        let close: f64 = fields[2].trim().parse().map_err(|_| {
            DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] invalid close '{}'", fields[2]))
        })?;
        if !close.is_finite() {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] non-finite close price on {trade_date}"
            )));
        }

        // 4: high
        let high: f64 = fields[3].trim().parse().map_err(|_| {
            DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] invalid high '{}'", fields[3]))
        })?;
        if !high.is_finite() {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] non-finite high price on {trade_date}"
            )));
        }

        // 5: low
        let low: f64 = fields[4].trim().parse().map_err(|_| {
            DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] invalid low '{}'", fields[4]))
        })?;
        if !low.is_finite() {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] non-finite low price on {trade_date}"
            )));
        }

        // 6: volume (hands -> shares/units)
        let vol_raw = fields[5].trim();
        let raw_volume = if vol_raw == "-" || vol_raw.is_empty() {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] unconfirmed volume missing marker '{vol_raw}' on {trade_date}"
            )));
        } else {
            parse_raw_volume_to_shares(vol_raw)?
        };

        // 7: amount (yuan)
        let amt_raw = fields[6].trim();
        let amount = if amt_raw == "-" || amt_raw.is_empty() {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] unconfirmed amount missing marker '{amt_raw}' on {trade_date}"
            )));
        } else {
            let val: f64 = amt_raw.parse().map_err(|_| {
                DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] invalid amount '{}' on {trade_date}",
                    amt_raw
                ))
            })?;
            if !val.is_finite() || val < 0.0 {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] non-finite or negative amount on {trade_date}"
                )));
            }
            Some(val)
        };

        let adjustment = req.adjust.as_str().to_string();

        records.push(DailyRecord {
            symbol: req.symbol.clone(),
            trade_date,
            open,
            high,
            low,
            close,
            volume_shares: Some(raw_volume),
            amount,
            currency: "CNY".to_string(),
            source: SUPPORTED_SOURCE.to_string(),
            adjustment,
            fetched_at_micros,
        });
    }

    check_deadline(deadline, "record validation")?;
    records.retain(|record| {
        record.trade_date >= req.start_date && record.trade_date <= req.end_date
    });
    check_deadline(deadline, "date filtering")?;
    Ok(records)
}

pub fn fetch_and_parse(
    req: &DailyRequest,
    fetched_at_micros: i64,
) -> Result<Vec<DailyRecord>, DuckAkiError> {
    let base_endpoint = resolve_endpoint()?;
    let params = kline_query_params(req)?;
    let deadline = Instant::now() + request_timeout_for_url(&base_endpoint, 30);
    let body = http_get_until(&base_endpoint, &params, deadline)?;
    parse_kline_response_until(&body, req, fetched_at_micros, deadline)
}

pub(crate) fn fetch_and_validate(req: &DailyRequest) -> Result<FetchBatch, DuckAkiError> {
    let base_endpoint = resolve_endpoint()?;
    let params = kline_query_params(req)?;
    let deadline = Instant::now() + request_timeout_for_url(&base_endpoint, 30);
    let body = http_get_until(&base_endpoint, &params, deadline)?;
    let records = parse_kline_response_until(&body, req, 0, deadline)?;
    let mut batch = FetchBatch::validate_and_create_with_deadline(records, req, 0, deadline)?;
    check_deadline(deadline, "output preparation")?;

    let fetched_at_micros = Utc::now().timestamp_micros();
    batch.fetched_at_micros = fetched_at_micros;
    for record in &mut batch.records {
        record.fetched_at_micros = fetched_at_micros;
    }
    check_deadline(deadline, "output preparation")?;
    Ok(batch)
}

pub fn fetch_and_validate_stock_list(req: &ListRequest) -> Result<Vec<StockListing>, DuckAkiError> {
    fetch_and_validate_stock_list_with_cancel(req, || false)
}

pub fn fetch_and_validate_stock_list_with_cancel<F>(
    req: &ListRequest,
    is_cancelled: F,
) -> Result<Vec<StockListing>, DuckAkiError>
where
    F: FnMut() -> bool,
{
    let base_url = resolve_list_endpoint()?;
    let deadline = Instant::now() + request_timeout_for_url(&base_url, 180);
    fetch_and_validate_stock_list_from_url(req, &base_url, deadline, is_cancelled)
}

fn fetch_and_validate_stock_list_from_url<F>(
    _req: &ListRequest,
    base_url: &str,
    deadline: Instant,
    mut is_cancelled: F,
) -> Result<Vec<StockListing>, DuckAkiError>
where
    F: FnMut() -> bool,
{
    let mut pn = 1;
    let mut total_records: Option<usize> = None;
    let mut total_pages = 1;
    let mut seen_keys = HashSet::new();
    let mut raw_records_count = 0;
    let mut listings = Vec::new();

    while pn <= total_pages {
        if is_cancelled() {
            return Err(DuckAkiError::SourceAccess(format!(
                "[{SUPPORTED_SOURCE}] clist request interrupted before page {pn}"
            )));
        }
        check_deadline(deadline, "clist page fetch")?;
        let params = list_query_params(pn);
        let body = http_get_until_max_body(base_url, &params, deadline, MAX_LIST_BODY_SIZE)?;
        if is_cancelled() {
            return Err(DuckAkiError::SourceAccess(format!(
                "[{SUPPORTED_SOURCE}] clist request interrupted after page {pn}"
            )));
        }
        check_deadline(deadline, "clist JSON decode")?;

        let json: Value = serde_json::from_str(&body).map_err(|e| {
            DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] clist JSON decode error: {e}"))
        })?;

        let rc = json.get("rc").and_then(|v| v.as_i64()).ok_or_else(|| {
            DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] missing or invalid 'rc' in clist envelope"))
        })?;
        if rc != 0 {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] clist envelope error: rc={rc}"
            )));
        }

        let data = match json.get("data") {
            Some(Value::Object(map)) => map,
            _ => {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] clist envelope data is not an object"
                )));
            }
        };

        let page_total = data
            .get("total")
            .and_then(|v| v.as_i64())
            .filter(|t| *t > 0)
            .ok_or_else(|| {
                DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] missing or non-positive 'total' in clist data"
                ))
            })? as usize;

        if let Some(expected_total) = total_records {
            if page_total != expected_total {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] clist total changed between pages: expected {expected_total}, got {page_total} on page {pn}"
                )));
            }
        } else {
            if page_total > MAX_LIST_RECORDS {
                return Err(DuckAkiError::LimitExceeded(format!(
                    "[{SUPPORTED_SOURCE}] clist total {page_total} exceeds maximum {MAX_LIST_RECORDS}"
                )));
            }
            total_records = Some(page_total);
            total_pages = (page_total + 99) / 100;
            if total_pages > MAX_LIST_PAGES {
                return Err(DuckAkiError::LimitExceeded(format!(
                    "[{SUPPORTED_SOURCE}] clist page count {total_pages} exceeds maximum {MAX_LIST_PAGES}"
                )));
            }
        }

        let diff = match data.get("diff") {
            Some(Value::Array(arr)) => arr,
            _ => {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] missing 'diff' array in clist data"
                )));
            }
        };

        let expected_page_len = if pn == total_pages {
            let rem = total_records.unwrap() - (total_pages - 1) * 100;
            rem
        } else {
            100
        };

        if diff.len() != expected_page_len {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] clist page {pn} record count {} does not match expected {expected_page_len}",
                diff.len()
            )));
        }

        for item in diff {
            raw_records_count += 1;
            let f12 = item
                .get("f12")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    DuckAkiError::SourceData(format!(
                        "[{SUPPORTED_SOURCE}] missing or invalid 'f12' in clist item"
                    ))
                })?;
            if f12.len() != 6 || !f12.chars().all(|c| c.is_ascii_digit()) {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] invalid f12 code '{f12}' in clist item"
                )));
            }

            let f13 = item
                .get("f13")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| {
                    DuckAkiError::SourceData(format!(
                        "[{SUPPORTED_SOURCE}] missing or invalid 'f13' in clist item"
                    ))
                })?;
            if f13 != 0 && f13 != 1 {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] invalid f13 market {f13} in clist item"
                )));
            }

            let f14 = item
                .get("f14")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    DuckAkiError::SourceData(format!(
                        "[{SUPPORTED_SOURCE}] missing or invalid 'f14' in clist item"
                    ))
                })?;
            if f14.is_empty() {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] empty f14 name in clist item for {f12}"
                )));
            }

            if !seen_keys.insert((f13, f12.to_string())) {
                return Err(DuckAkiError::SourceData(format!(
                    "[{SUPPORTED_SOURCE}] duplicate clist record ({f13}, {f12})"
                )));
            }

            // Market check & exclusion rule
            if f13 == 1 {
                if is_stock_segment("sh", f12) {
                    listings.push(StockListing {
                        symbol: format!("sh{f12}"),
                        name: f14.to_string(),
                        exchange: "sh".to_string(),
                        source: SUPPORTED_SOURCE.to_string(),
                        fetched_at_micros: 0,
                    });
                } else if is_stock_segment("sz", f12) || is_stock_segment("bj", f12) {
                    return Err(DuckAkiError::SourceData(format!(
                        "[{SUPPORTED_SOURCE}] market f13=1 contradicts stock segment for {f12}"
                    )));
                }
                // non-stock segments are excluded
            } else {
                // f13 == 0
                if is_stock_segment("sz", f12) {
                    listings.push(StockListing {
                        symbol: format!("sz{f12}"),
                        name: f14.to_string(),
                        exchange: "sz".to_string(),
                        source: SUPPORTED_SOURCE.to_string(),
                        fetched_at_micros: 0,
                    });
                } else if is_stock_segment("bj", f12) {
                    listings.push(StockListing {
                        symbol: format!("bj{f12}"),
                        name: f14.to_string(),
                        exchange: "bj".to_string(),
                        source: SUPPORTED_SOURCE.to_string(),
                        fetched_at_micros: 0,
                    });
                } else if is_stock_segment("sh", f12) {
                    return Err(DuckAkiError::SourceData(format!(
                        "[{SUPPORTED_SOURCE}] market f13=0 contradicts stock segment for {f12}"
                    )));
                }
                // non-stock segments are excluded
            }
        }

        pn += 1;
    }

    if let Some(expected_total) = total_records {
        if raw_records_count != expected_total {
            return Err(DuckAkiError::SourceData(format!(
                "[{SUPPORTED_SOURCE}] total raw clist records {raw_records_count} != expected {expected_total}"
            )));
        }
    }

    let fetched_at_micros = Utc::now().timestamp_micros();
    for item in &mut listings {
        item.fetched_at_micros = fetched_at_micros;
    }

    Ok(listings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_url() {
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 10).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();
        let url = build_url("https://example.com/api", &req).unwrap();
        assert!(url.contains("secid=0.000001"));
        assert!(url.contains("beg=20240101"));
        assert!(url.contains("end=20240110"));
        assert!(url.contains("klt=101"));
        assert!(url.contains("fqt=0"));

        let sh_req = DailyRequest::new("sh600519", start, end, "eastmoney").unwrap();
        let sh_url = build_url("https://example.com/api", &sh_req).unwrap();
        assert!(sh_url.contains("secid=1.600519"));

        let list_url = build_list_page_url("https://example.com/clist", 2);
        assert!(list_url.contains("pn=2"));
        assert!(list_url.contains("fs=m%3A0%2Bt%3A6"));
    }

    fn spawn_mock_clist_server(
        pages: Vec<String>,
    ) -> (
        String,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let request_count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&request_count);
        let max_requests = pages.len();

        let handle = std::thread::spawn(move || {
            for _ in 0..max_requests {
                let (mut stream, _) = match listener.accept() {
                    Ok(conn) => conn,
                    Err(_) => break,
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                let _ = reader.read_line(&mut request_line);
                // Drain headers
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                        break;
                    }
                }
                let idx = counter.fetch_add(1, Ordering::SeqCst);
                let body = pages.get(idx).cloned().unwrap_or_else(|| {
                    r#"{"rc":0,"data":{"total":0,"diff":[]}}"#.to_string()
                });
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });

        (format!("http://{addr}/clist"), request_count, handle)
    }

    #[test]
    fn test_stock_list_zero_total_is_rejected() {
        let (url, request_count, handle) = spawn_mock_clist_server(vec![
            r#"{"rc":0,"data":{"total":0,"diff":[]}}"#.to_string(),
        ]);
        let req = ListRequest::new("eastmoney").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let err = fetch_and_validate_stock_list_from_url(&req, &url, deadline, || false)
            .unwrap_err();
        handle.join().unwrap();
        assert!(matches!(err, DuckAkiError::SourceData(_)), "got {err:?}");
        assert_eq!(request_count.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn test_stock_list_inter_page_cancellation_stops_before_page_two() {
        let mut page1_items = Vec::new();
        for i in 0..100 {
            page1_items.push(format!(
                r#"{{"f12":"600{:03}","f13":1,"f14":"Stock{}"}}"#,
                i, i
            ));
        }
        let page1 = format!(
            r#"{{"rc":0,"data":{{"total":200,"diff":[{}]}}}}"#,
            page1_items.join(",")
        );
        let (url, request_count, handle) = spawn_mock_clist_server(vec![page1]);
        let req = ListRequest::new("eastmoney").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let counter_for_cancel = std::sync::Arc::clone(&request_count);
        let err = fetch_and_validate_stock_list_from_url(&req, &url, deadline, move || {
            counter_for_cancel.load(std::sync::atomic::Ordering::SeqCst) >= 1
        })
        .unwrap_err();
        handle.join().unwrap();
        assert!(matches!(err, DuckAkiError::SourceAccess(_)), "got {err:?}");
        assert!(err.to_string().contains("interrupted"), "got {err}");
        assert_eq!(request_count.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn test_volume_conversion() {
        assert_eq!(parse_raw_volume_to_shares("12").unwrap(), 1200);
        assert_eq!(parse_raw_volume_to_shares("12.5").unwrap(), 1250);
        assert_eq!(parse_raw_volume_to_shares("0").unwrap(), 0);
        assert!(parse_raw_volume_to_shares("-1").is_err());
        assert!(parse_raw_volume_to_shares("12.555").is_err());
        assert!(parse_raw_volume_to_shares("-0.5").is_err());
        assert!(parse_raw_volume_to_shares("-0").is_err());
    }

    #[test]
    fn test_parse_g1_synthetic() {
        let json_body = r#"{
          "rc": 0,
          "data": {
            "code": "000001",
            "market": 0,
            "klines": [
              "2024-01-05,9.18,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01"
            ]
          }
        }"#;
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 10).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();
        let records = parse_kline_response(json_body, &req, 1234567890).unwrap();
        assert_eq!(records.len(), 1);
        let r = &records[0];
        assert_eq!(r.symbol, "sz000001");
        assert_eq!(r.trade_date, NaiveDate::from_ymd_opt(2024, 1, 5).unwrap());
        assert_eq!(r.open, 9.18);
        assert_eq!(r.volume_shares, Some(1200));
        assert_eq!(r.amount, Some(12000.0));
        assert_eq!(r.currency, "CNY");
        assert_eq!(r.source, "eastmoney");
        assert_eq!(r.adjustment, "none");
        assert_eq!(r.fetched_at_micros, 1234567890);
    }

    #[test]
    fn test_expired_deadline_after_json_parse_is_source_access() {
        let body = include_str!("../tests/fixtures/stock_daily.json");
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();
        let deadline = Instant::now() - Duration::from_millis(1);

        let err = parse_kline_response_until(body, &req, 0, deadline).unwrap_err();
        assert!(matches!(err, DuckAkiError::SourceAccess(_)));
    }

    #[test]
    fn test_parse_empty_klines() {
        let json_body = r#"{
          "rc": 0,
          "data": {
            "code": "000001",
            "market": 0,
            "klines": []
          }
        }"#;
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 10).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();
        let records = parse_kline_response(json_body, &req, 1234567890).unwrap();
        assert!(records.is_empty());
    }

    #[test]
    fn test_parse_stock_daily_fixture() {
        let fixture_raw = include_str!("../tests/fixtures/stock_daily.json");
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();
        let records = parse_kline_response(fixture_raw, &req, 1704441600000000).unwrap();
        assert_eq!(records.len(), 4);

        assert_eq!(records[0].trade_date, NaiveDate::from_ymd_opt(2024, 1, 2).unwrap());
        assert_eq!(records[0].open, 9.18);
        assert_eq!(records[0].high, 9.22);
        assert_eq!(records[0].low, 9.10);
        assert_eq!(records[0].close, 9.15);
        assert_eq!(records[0].volume_shares, Some(1234500));
        assert_eq!(records[0].amount, Some(11300000.5));

        assert_eq!(records[3].trade_date, NaiveDate::from_ymd_opt(2024, 1, 5).unwrap());
        assert_eq!(records[3].open, 9.10);
        assert_eq!(records[3].high, 9.28);
        assert_eq!(records[3].low, 9.08);
        assert_eq!(records[3].close, 9.25);
        assert_eq!(records[3].volume_shares, Some(4567800));
        assert_eq!(records[3].amount, Some(42100000.2));
    }

    #[test]
    fn test_date_filtering() {
        let fixture_raw = include_str!("../tests/fixtures/stock_daily.json");
        let start = NaiveDate::from_ymd_opt(2024, 1, 3).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 4).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();
        let records = parse_kline_response(fixture_raw, &req, 1704441600000000).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].trade_date, NaiveDate::from_ymd_opt(2024, 1, 3).unwrap());
        assert_eq!(records[1].trade_date, NaiveDate::from_ymd_opt(2024, 1, 4).unwrap());
    }

    #[test]
    fn test_out_of_range_rows_are_validated_before_filtering() {
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 10).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();

        let malformed = r#"{"rc":0,"data":{"code":"000001","market":0,"klines":[
            "2023-12-29,BROKEN,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01"
        ]}}"#;
        let err = parse_kline_response(malformed, &req, 0).unwrap_err();
        assert!(matches!(err, DuckAkiError::SourceData(_)));

        let duplicate = r#"{"rc":0,"data":{"code":"000001","market":0,"klines":[
            "2023-12-29,9.18,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01",
            "2023-12-29,9.18,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01"
        ]}}"#;
        let err = parse_kline_response(duplicate, &req, 0).unwrap_err();
        assert!(matches!(err, DuckAkiError::SourceData(_)));
    }

    #[test]
    fn test_duplicate_dates_rejected() {
        let json_body = r#"{
          "rc": 0,
          "data": {
            "code": "000001",
            "market": 0,
            "klines": [
              "2024-01-05,9.18,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01",
              "2024-01-05,9.18,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01"
            ]
          }
        }"#;
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 10).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();
        let res = parse_kline_response(json_body, &req, 1234567890);
        assert!(res.is_err());
        assert!(matches!(res.unwrap_err(), DuckAkiError::SourceData(_)));
    }

    #[test]
    fn test_source_errors_fixture() {
        let fixture_raw = include_str!("../tests/fixtures/source-errors.json");
        let fixture: serde_json::Value = serde_json::from_str(fixture_raw).unwrap();

        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        let req = DailyRequest::new("sz000001", start, end, "eastmoney").unwrap();

        for (case_name, body) in fixture.as_object().unwrap() {
            let body_str = serde_json::to_string(body).unwrap();
            let res = parse_kline_response(&body_str, &req, 1234567890);
            assert!(
                res.is_err(),
                "Case '{case_name}' should have returned error but succeeded"
            );
            let err = res.unwrap_err();
            assert!(
                matches!(err, DuckAkiError::SourceData(_)),
                "Case '{case_name}' expected SourceData, got: {err:?}"
            );
        }
    }
}
