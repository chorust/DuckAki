use crate::core::{
    BlockTradeBatch, BlockTradeRecord, BlockTradeRequest, DuckAkiError, MAX_BLOCK_TRADE_RECORDS,
    MAX_BLOCK_TRADE_REQUESTS, SUPPORTED_SOURCE,
};
use crate::source_http;
use chrono::{NaiveDate, NaiveDateTime, Utc};
use serde_json::Value;
use std::time::Instant;

pub const PROD_ENDPOINT: &str = "https://datacenter-web.eastmoney.com/api/data/v1/get";
pub const PAGE_SIZE: usize = 100;
pub const MAX_HEADER_SIZE: usize = source_http::MAX_HEADER_SIZE;
pub const MAX_BODY_SIZE: usize = source_http::MAX_BODY_SIZE;
const REQUEST_TIMEOUT_SECONDS: u64 = 30;
const COLUMNS: &str = "SECUCODE,SECURITY_CODE,SECURITY_TYPE_WEB,TRADE_DATE,DEAL_PRICE,DEAL_VOLUME,DEAL_AMT,PREMIUM_RATIO,BUYER_NAME,SELLER_NAME";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DateWindow {
    start: NaiveDate,
    end: NaiveDate,
}

impl DateWindow {
    fn split(self) -> Result<(Self, Self), DuckAkiError> {
        let days = (self.end - self.start).num_days();
        if days <= 0 {
            return Err(DuckAkiError::LimitExceeded(format!(
                "[{SUPPORTED_SOURCE}] a single trading date still has multiple pages"
            )));
        }
        let middle = self.start + chrono::Duration::days(days / 2);
        let right_start = middle + chrono::Duration::days(1);
        Ok((
            Self {
                start: self.start,
                end: middle,
            },
            Self {
                start: right_start,
                end: self.end,
            },
        ))
    }
}

#[derive(Debug)]
struct ParsedPage {
    count: usize,
    pages: usize,
    records: Vec<BlockTradeRecord>,
}

#[derive(Debug)]
enum ParsedResponse {
    Empty,
    Page(ParsedPage),
}

#[derive(Default)]
struct RequestBudget {
    used: usize,
}

fn source_data_error(message: impl std::fmt::Display) -> DuckAkiError {
    DuckAkiError::SourceData(format!("[{SUPPORTED_SOURCE}] {message}"))
}


fn query_params(request: &BlockTradeRequest, window: DateWindow) -> Vec<(&'static str, String)> {
    let market = if request.symbol.starts_with("sh") {
        "SH"
    } else {
        "SZ"
    };
    let code = &request.symbol[2..];
    vec![
        ("sortColumns", "TRADE_DATE,DAILY_RANK".to_string()),
        ("sortTypes", "1,1".to_string()),
        ("pageNumber", "1".to_string()),
        ("pageSize", PAGE_SIZE.to_string()),
        ("reportName", "RPT_DATA_BLOCKTRADE".to_string()),
        ("columns", COLUMNS.to_string()),
        ("source", "WEB".to_string()),
        ("client", "WEB".to_string()),
        (
            "filter",
            format!(
                "(SECUCODE=\"{code}.{market}\")(SECURITY_TYPE_WEB=\"1\")(TRADE_DATE>='{}')(TRADE_DATE<='{}')",
                window.start.format("%Y-%m-%d"),
                window.end.format("%Y-%m-%d")
            ),
        ),
    ]
}

fn validate_request(request: &BlockTradeRequest) -> Result<(), DuckAkiError> {
    BlockTradeRequest::new(
        request.symbol.as_str(),
        request.start_date,
        request.end_date,
        request.source.as_str(),
    )?;
    Ok(())
}

fn fetch_interval(
    request: &BlockTradeRequest,
    base_url: &str,
    window: DateWindow,
    deadline: Instant,
    budget: &mut RequestBudget,
) -> Result<ParsedPage, DuckAkiError> {
    source_http::check_deadline(SUPPORTED_SOURCE, deadline, "block-trade request")?;
    if budget.used >= MAX_BLOCK_TRADE_REQUESTS {
        return Err(DuckAkiError::LimitExceeded(format!(
            "[{SUPPORTED_SOURCE}] block-trade request count exceeds maximum {MAX_BLOCK_TRADE_REQUESTS}"
        )));
    }
    budget.used += 1;

    let params = query_params(request, window);
    let body = source_http::http_get_until_max_body(
        SUPPORTED_SOURCE,
        base_url,
        &params,
        deadline,
        MAX_BODY_SIZE,
    )?;
    source_http::check_deadline(SUPPORTED_SOURCE, deadline, "block-trade JSON decode")?;
    let parsed = parse_response(&body, request, window, deadline)?;
    let page = match parsed {
        ParsedResponse::Empty => ParsedPage {
            count: 0,
            pages: 0,
            records: Vec::new(),
        },
        ParsedResponse::Page(page) => page,
    };
    complete_interval(window, page, deadline, &mut |child_window| {
        fetch_interval(request, base_url, child_window, deadline, budget)
    })
}

fn complete_interval<F>(
    window: DateWindow,
    page: ParsedPage,
    deadline: Instant,
    fetch_child: &mut F,
) -> Result<ParsedPage, DuckAkiError>
where
    F: FnMut(DateWindow) -> Result<ParsedPage, DuckAkiError>,
{
    source_http::check_deadline(SUPPORTED_SOURCE, deadline, "block-trade interval validation")?;
    if page.pages <= 1 {
        return Ok(page);
    }
    if window.start == window.end {
        return Err(DuckAkiError::LimitExceeded(format!(
            "[{SUPPORTED_SOURCE}] one-day block-trade result exceeds page capacity"
        )));
    }

    let (left_window, right_window) = window.split()?;
    let left = fetch_child(left_window)?;
    let right = fetch_child(right_window)?;
    let children_count = left.count.checked_add(right.count).ok_or_else(|| {
        DuckAkiError::LimitExceeded(format!(
            "[{SUPPORTED_SOURCE}] block-trade child count overflow"
        ))
    })?;
    if children_count != page.count {
        return Err(source_data_error(format!(
            "child interval count {children_count} does not match parent count {}",
            page.count
        )));
    }
    let leaf_count = left.records.len().checked_add(right.records.len()).ok_or_else(|| {
        DuckAkiError::LimitExceeded(format!(
            "[{SUPPORTED_SOURCE}] block-trade record count overflow"
        ))
    })?;
    if leaf_count > MAX_BLOCK_TRADE_RECORDS {
        return Err(DuckAkiError::LimitExceeded(format!(
            "[{SUPPORTED_SOURCE}] block-trade record count {leaf_count} exceeds maximum {MAX_BLOCK_TRADE_RECORDS}"
        )));
    }
    let mut records = left.records;
    records.extend(right.records);
    Ok(ParsedPage {
        count: children_count,
        pages: 1,
        records,
    })
}

fn parse_response(
    body: &str,
    request: &BlockTradeRequest,
    window: DateWindow,
    deadline: Instant,
) -> Result<ParsedResponse, DuckAkiError> {
    source_http::check_deadline(SUPPORTED_SOURCE, deadline, "block-trade JSON decode")?;
    let json: Value = serde_json::from_str(body)
        .map_err(|error| source_data_error(format!("invalid JSON response: {error}")))?;
    let envelope = json.as_object().ok_or_else(|| source_data_error("response envelope is not an object"))?;
    let success = envelope.get("success").and_then(Value::as_bool).ok_or_else(|| {
        source_data_error("response envelope is missing boolean 'success'")
    })?;
    let code = envelope.get("code").and_then(Value::as_i64).ok_or_else(|| {
        source_data_error("response envelope is missing integer 'code'")
    })?;
    let result = envelope.get("result").ok_or_else(|| source_data_error("response envelope is missing 'result'"))?;

    if !success {
        if code == 9201
            && result.is_null()
            && envelope.get("message").and_then(Value::as_str) == Some("返回数据为空")
        {
            return Ok(ParsedResponse::Empty);
        }
        return Err(source_data_error(format!(
            "upstream reported unsuccessful response (code={code})"
        )));
    }
    if code != 0 {
        return Err(source_data_error(format!(
            "successful response has nonzero code {code}"
        )));
    }
    let result = result.as_object().ok_or_else(|| source_data_error("response result is not an object"))?;
    let count = result
        .get("count")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| source_data_error("response result has missing or invalid positive count"))?;
    if count > MAX_BLOCK_TRADE_RECORDS {
        return Err(DuckAkiError::LimitExceeded(format!(
            "[{SUPPORTED_SOURCE}] reported block-trade count {count} exceeds maximum {MAX_BLOCK_TRADE_RECORDS}"
        )));
    }
    let pages = result
        .get("pages")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| source_data_error("response result has missing or invalid positive pages"))?;
    for field in ["pageNo", "pageNumber"] {
        validate_optional_page_number(envelope, field)?;
        validate_optional_page_number(result, field)?;
    }
    let effective_page_limit = [envelope.get("pageSize"), result.get("pageSize")]
        .into_iter()
        .flatten()
        .try_fold(PAGE_SIZE, |limit, value| {
            let reported = value
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .filter(|v| *v > 0 && *v <= PAGE_SIZE)
                .ok_or_else(|| source_data_error("response has unexpected pageSize metadata"))?;
            Ok::<usize, DuckAkiError>(limit.min(reported))
        })?;

    let rows = result
        .get("data")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| source_data_error("positive result count has missing or empty data"))?;
    if rows.len() > effective_page_limit || rows.len() > count {
        return Err(source_data_error(format!(
            "response data length {} is inconsistent with count {count} or page size {effective_page_limit}",
            rows.len()
        )));
    }
    let expected_pages = count / rows.len() + usize::from(count % rows.len() != 0);
    if pages != expected_pages
        || (pages == 1 && rows.len() != count)
        || (pages > 1 && rows.len() >= count)
    {
        return Err(source_data_error(format!(
            "response page metadata is inconsistent: count={count}, pages={pages}, data length={}",
            rows.len()
        )));
    }

    let mut records = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        source_http::check_deadline(SUPPORTED_SOURCE, deadline, "block-trade row validation")?;
        records.push(parse_record(row, request, window).map_err(|error| {
            source_data_error(format!("invalid row {}: {error}", index + 1))
        })?);
    }
    Ok(ParsedResponse::Page(ParsedPage { count, pages, records }))
}

fn validate_optional_page_number(
    map: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<(), DuckAkiError> {
    if let Some(value) = map.get(field) {
        if value.as_u64() != Some(1) {
            return Err(source_data_error(format!(
                "response has unexpected {field} metadata"
            )));
        }
    }
    Ok(())
}

fn required_field<'a>(row: &'a Value, field: &str) -> Result<&'a Value, DuckAkiError> {
    row.as_object()
        .and_then(|object| object.get(field))
        .ok_or_else(|| source_data_error(format!("missing field '{field}'")))
}

fn parse_record(
    row: &Value,
    request: &BlockTradeRequest,
    window: DateWindow,
) -> Result<BlockTradeRecord, DuckAkiError> {
    let code = &request.symbol[2..];
    let suffix = if request.symbol.starts_with("sh") { "SH" } else { "SZ" };
    let expected_secucode = format!("{code}.{suffix}");
    let secucode = required_field(row, "SECUCODE")?
        .as_str()
        .ok_or_else(|| source_data_error("field 'SECUCODE' is not a string"))?;
    if secucode != expected_secucode {
        return Err(source_data_error(format!(
            "SECUCODE '{secucode}' does not match requested symbol '{}'",
            request.symbol
        )));
    }
    let security_code = required_field(row, "SECURITY_CODE")?
        .as_str()
        .ok_or_else(|| source_data_error("field 'SECURITY_CODE' is not a string"))?;
    if security_code != code {
        return Err(source_data_error(format!(
            "SECURITY_CODE '{security_code}' does not match requested symbol '{}'",
            request.symbol
        )));
    }
    let security_type = required_field(row, "SECURITY_TYPE_WEB")?;
    if !matches!(security_type, Value::String(value) if value == "1")
        && !matches!(security_type, Value::Number(value) if value.as_i64() == Some(1))
    {
        return Err(source_data_error("field 'SECURITY_TYPE_WEB' is not A-share type 1"));
    }
    let trade_date = parse_trade_date(required_field(row, "TRADE_DATE")?)?;
    if trade_date < window.start || trade_date > window.end {
        return Err(source_data_error(format!(
            "trade date {trade_date} is outside requested interval {}..{}",
            window.start, window.end
        )));
    }
    let deal_price = parse_finite_number(required_field(row, "DEAL_PRICE")?, "DEAL_PRICE")?;
    if deal_price <= 0.0 {
        return Err(source_data_error("field 'DEAL_PRICE' must be positive"));
    }
    let volume_shares = parse_exact_integer(required_field(row, "DEAL_VOLUME")?, "DEAL_VOLUME")?;
    if volume_shares <= 0 {
        return Err(source_data_error("field 'DEAL_VOLUME' must be a positive integer"));
    }
    let amount = parse_finite_number(required_field(row, "DEAL_AMT")?, "DEAL_AMT")?;
    if amount <= 0.0 {
        return Err(source_data_error("field 'DEAL_AMT' must be positive"));
    }
    let premium_ratio = parse_optional_number(required_field(row, "PREMIUM_RATIO")?, "PREMIUM_RATIO")?;
    let buyer_branch = parse_optional_name(required_field(row, "BUYER_NAME")?, "BUYER_NAME")?;
    let seller_branch = parse_optional_name(required_field(row, "SELLER_NAME")?, "SELLER_NAME")?;

    Ok(BlockTradeRecord {
        symbol: request.symbol.clone(),
        trade_date,
        deal_price,
        volume_shares,
        amount,
        premium_ratio,
        buyer_branch,
        seller_branch,
        currency: "CNY".to_string(),
        source: request.source.clone(),
        fetched_at_micros: 0,
    })
}

fn parse_trade_date(value: &Value) -> Result<NaiveDate, DuckAkiError> {
    let value = value
        .as_str()
        .ok_or_else(|| source_data_error("field 'TRADE_DATE' is not a string"))?;
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .or_else(|_| {
            NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")
                .map(|datetime| datetime.date())
        })
        .map_err(|_| source_data_error(format!("invalid TRADE_DATE '{value}'")))
}

fn numeric_lexeme(value: &Value, field: &str) -> Result<String, DuckAkiError> {
    let text = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        _ => return Err(source_data_error(format!("field '{field}' is not numeric"))),
    };
    if !is_decimal_lexeme(&text) {
        return Err(source_data_error(format!("field '{field}' has invalid numeric value '{text}'")));
    }
    Ok(text)
}

fn is_decimal_lexeme(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = usize::from(bytes.first() == Some(&b'-'));
    let integer_start = index;
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        index += 1;
    }
    if index == integer_start {
        return false;
    }
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let fraction_start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if index == fraction_start {
            return false;
        }
    }
    if bytes
        .get(index)
        .is_some_and(|byte| matches!(*byte, b'e' | b'E'))
    {
        index += 1;
        if bytes
            .get(index)
            .is_some_and(|byte| matches!(*byte, b'+' | b'-'))
        {
            index += 1;
        }
        let exponent_start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if index == exponent_start {
            return false;
        }
    }
    index == bytes.len()
}

fn parse_finite_number(value: &Value, field: &str) -> Result<f64, DuckAkiError> {
    let text = numeric_lexeme(value, field)?;
    let number = text
        .parse::<f64>()
        .map_err(|_| source_data_error(format!("field '{field}' is outside numeric range")))?;
    if !number.is_finite() {
        return Err(source_data_error(format!("field '{field}' is not finite")));
    }
    Ok(number)
}

fn parse_optional_number(value: &Value, field: &str) -> Result<Option<f64>, DuckAkiError> {
    if value.is_null() {
        return Ok(None);
    }
    parse_finite_number(value, field).map(Some)
}

fn parse_exact_integer(value: &Value, field: &str) -> Result<i64, DuckAkiError> {
    let integer = match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|value| i64::try_from(value).ok())),
        Value::String(text) if is_decimal_lexeme(text) => {
            source_http::parse_scaled_decimal_i64(text, 1)
        }
        Value::String(_) => None,
        _ => None,
    };
    integer.ok_or_else(|| {
        source_data_error(format!("field '{field}' is not an exact i64 integer"))
    })
}

fn parse_optional_name(value: &Value, field: &str) -> Result<Option<String>, DuckAkiError> {
    match value {
        Value::Null => Ok(None),
        Value::String(name)
            if !name.trim().is_empty() && !matches!(name.trim(), "-" | "--") =>
        {
            Ok(Some(name.clone()))
        }
        Value::String(_) => Err(source_data_error(format!(
            "field '{field}' has an undocumented empty marker"
        ))),
        _ => Err(source_data_error(format!("field '{field}' is not a string or null"))),
    }
}

pub fn fetch_and_validate(request: &BlockTradeRequest) -> Result<BlockTradeBatch, DuckAkiError> {
    validate_request(request)?;
    let base_url =
        source_http::resolve_endpoint("DUCKAKI_TEST_BLOCK_TRADE_ENDPOINT", PROD_ENDPOINT)?;
    let deadline = Instant::now()
        + source_http::request_timeout_for_url(&base_url, REQUEST_TIMEOUT_SECONDS)
            .min(std::time::Duration::from_secs(REQUEST_TIMEOUT_SECONDS));
    let window = DateWindow {
        start: request.start_date,
        end: request.end_date,
    };
    let mut budget = RequestBudget::default();
    let mut result = fetch_interval(request, &base_url, window, deadline, &mut budget)?;
    if result.records.len() != result.count {
        return Err(source_data_error(format!(
            "complete leaf records {} do not match requested interval count {}",
            result.records.len(), result.count
        )));
    }
    source_http::check_deadline(SUPPORTED_SOURCE, deadline, "block-trade batch finalization")?;
    let fetched_at_micros = Utc::now().timestamp_micros();
    for record in &mut result.records {
        record.fetched_at_micros = fetched_at_micros;
    }
    BlockTradeBatch::validate_and_create_with_deadline(
        result.records,
        request,
        fetched_at_micros,
        deadline,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/eastmoney_block_trades.json")).unwrap()
    }

    fn fixture_request(case: &Value) -> BlockTradeRequest {
        let request = &case["request"];
        BlockTradeRequest {
            symbol: request["symbol"].as_str().unwrap().to_string(),
            start_date: NaiveDate::parse_from_str(request["start_date"].as_str().unwrap(), "%Y-%m-%d")
                .unwrap(),
            end_date: NaiveDate::parse_from_str(request["end_date"].as_str().unwrap(), "%Y-%m-%d")
                .unwrap(),
            source: SUPPORTED_SOURCE.to_string(),
        }
    }

    fn fixture_page(
        response: &Value,
        request: &BlockTradeRequest,
        window: DateWindow,
    ) -> Result<ParsedPage, DuckAkiError> {
        match parse_response(
            &response.to_string(),
            request,
            window,
            Instant::now() + std::time::Duration::from_secs(30),
        )? {
            ParsedResponse::Empty => Ok(ParsedPage {
                count: 0,
                pages: 0,
                records: Vec::new(),
            }),
            ParsedResponse::Page(page) => Ok(page),
        }
    }

    fn fixture_partition(
        window: DateWindow,
        responses: &serde_json::Map<String, Value>,
        request: &BlockTradeRequest,
        deadline: Instant,
        request_count: &mut usize,
    ) -> Result<ParsedPage, DuckAkiError> {
        *request_count += 1;
        let key = format!("{}/{}", window.start, window.end);
        let response = responses
            .get(&key)
            .ok_or_else(|| source_data_error(format!("missing fixture interval '{key}'")))?;
        let page = fixture_page(response, request, window)?;
        complete_interval(
            window,
            page,
            deadline,
            &mut |child_window| {
                fixture_partition(child_window, responses, request, deadline, request_count)
            },
        )
    }

    #[test]
    fn parses_synthetic_single_page_cases_and_rejects_bad_rows() {
        let fixture = fixture();
        let ordinary = &fixture["ordinary_one_page"];
        let req = fixture_request(ordinary);
        let window = DateWindow {
            start: req.start_date,
            end: req.end_date,
        };
        let page = fixture_page(&ordinary["response"], &req, window).unwrap();
        assert_eq!(page.count, 3);
        assert_eq!(page.records.len(), 3);
        assert_eq!(page.records[0].symbol, "sz000001");
        assert_eq!(page.records[0].trade_date, req.start_date);
        assert_eq!(page.records[0].volume_shares, 1001);

        let identical = &fixture["identical_projected_fields"];
        let req = fixture_request(identical);
        let page = fixture_page(
            &identical["response"],
            &req,
            DateWindow {
                start: req.start_date,
                end: req.end_date,
            },
        )
        .unwrap();
        assert_eq!(page.records.len(), 2);
        assert_eq!(page.records[0], page.records[1]);

        let empty = &fixture["verified_empty"];
        let req = fixture_request(empty);
        assert!(matches!(
            fixture_page(
                &empty["response"],
                &req,
                DateWindow {
                    start: req.start_date,
                    end: req.end_date,
                }
            ),
            Ok(ParsedPage { count: 0, .. })
        ));

        for name in [
            "malformed_empty_marker",
            "out_of_window_record",
            "page_metadata_contradiction",
        ] {
            let case = &fixture[name];
            let req = fixture_request(case);
            let error = fixture_page(
                &case["response"],
                &req,
                DateWindow {
                    start: req.start_date,
                    end: req.end_date,
                },
            )
            .unwrap_err();
            assert!(matches!(error, DuckAkiError::SourceData(_)), "{name}: {error:?}");
        }
    }

    #[test]
    fn partitions_synthetic_page_and_detects_count_drift() {
        let fixture = fixture();
        let case = &fixture["multi_page_parent"];
        let req = fixture_request(case);
        let mut request_count = 0;
        let result = fixture_partition(
            DateWindow {
                start: req.start_date,
                end: req.end_date,
            },
            case["responses_by_window"].as_object().unwrap(),
            &req,
            Instant::now() + std::time::Duration::from_secs(30),
            &mut request_count,
        )
        .unwrap();
        assert_eq!(request_count, 3);
        assert_eq!(result.count, 101);
        assert_eq!(result.records.len(), 101);

        let drift = &fixture["child_count_drift"];
        let req = fixture_request(drift);
        let mut request_count = 0;
        let error = fixture_partition(
            DateWindow {
                start: req.start_date,
                end: req.end_date,
            },
            drift["responses_by_window"].as_object().unwrap(),
            &req,
            Instant::now() + std::time::Duration::from_secs(30),
            &mut request_count,
        )
        .unwrap_err();
        assert_eq!(request_count, 3);
        assert!(matches!(error, DuckAkiError::SourceData(_)));

        let over_page = &fixture["one_day_over_page"];
        let req = fixture_request(over_page);
        let window = DateWindow {
            start: req.start_date,
            end: req.end_date,
        };
        let page = fixture_page(&over_page["response"], &req, window).unwrap();
        let error = complete_interval(window, page, Instant::now() + std::time::Duration::from_secs(30), &mut |_| {
            unreachable!("a single-day interval cannot be split")
        })
        .unwrap_err();
        assert!(matches!(error, DuckAkiError::LimitExceeded(_)));
    }

    #[test]
    fn accepts_server_clamped_page_size_and_rejects_oversized_or_contradictory_page_size() {
        let req = request("2026-11-27", "2026-11-28");
        let window = date_window("2026-11-27", "2026-11-28");
        let deadline = Instant::now() + Duration::from_secs(1);

        let clamped_rows: Vec<Value> = (0..50).map(|_| valid_row("2026-11-27")).collect();
        let clamped_body = serde_json::json!({
            "success": true,
            "code": 0,
            "result": {
                "count": 120,
                "pages": 3,
                "pageNo": 1,
                "pageSize": 50,
                "data": clamped_rows
            }
        })
        .to_string();
        match parse_response(&clamped_body, &req, window, deadline).unwrap() {
            ParsedResponse::Page(page) => {
                assert_eq!(page.count, 120);
                assert_eq!(page.pages, 3);
                assert_eq!(page.records.len(), 50);
            }
            ParsedResponse::Empty => panic!("expected clamped page"),
        }

        let oversized_page_size = serde_json::json!({
            "success": true,
            "code": 0,
            "result": {
                "count": 1,
                "pages": 1,
                "pageNo": 1,
                "pageSize": PAGE_SIZE + 1,
                "data": [valid_row("2026-11-27")]
            }
        })
        .to_string();
        assert!(matches!(
            parse_response(&oversized_page_size, &req, window, deadline),
            Err(DuckAkiError::SourceData(_))
        ));

        let rows_exceed_reported_page_size = serde_json::json!({
            "success": true,
            "code": 0,
            "result": {
                "count": 2,
                "pages": 1,
                "pageNo": 1,
                "pageSize": 1,
                "data": [valid_row("2026-11-27"), valid_row("2026-11-27")]
            }
        })
        .to_string();
        assert!(matches!(
            parse_response(&rows_exceed_reported_page_size, &req, window, deadline),
            Err(DuckAkiError::SourceData(_))
        ));
    }

    #[test]
    fn collects_the_full_synthetic_partition_vector() {
        let fixture = fixture();
        let case = &fixture["multi_vector_output"];
        let req = fixture_request(case);
        let mut request_count = 0;
        let result = fixture_partition(
            DateWindow {
                start: req.start_date,
                end: req.end_date,
            },
            case["responses_by_window"].as_object().unwrap(),
            &req,
            Instant::now() + std::time::Duration::from_secs(30),
            &mut request_count,
        )
        .unwrap();
        assert_eq!(request_count, 41);
        assert!(request_count <= MAX_BLOCK_TRADE_REQUESTS);
        assert_eq!(result.count, 2049);
        assert_eq!(result.records.len(), 2049);
    }

    fn request(start: &str, end: &str) -> BlockTradeRequest {
        BlockTradeRequest {
            symbol: "sh601318".to_string(),
            start_date: NaiveDate::parse_from_str(start, "%Y-%m-%d").unwrap(),
            end_date: NaiveDate::parse_from_str(end, "%Y-%m-%d").unwrap(),
            source: SUPPORTED_SOURCE.to_string(),
        }
    }

    fn date_window(start: &str, end: &str) -> DateWindow {
        DateWindow {
            start: NaiveDate::parse_from_str(start, "%Y-%m-%d").unwrap(),
            end: NaiveDate::parse_from_str(end, "%Y-%m-%d").unwrap(),
        }
    }

    fn valid_row(date: &str) -> Value {
        serde_json::json!({
            "TRADE_DATE": date,
            "SECURITY_CODE": "601318",
            "SECUCODE": "601318.SH",
            "SECURITY_TYPE_WEB": "1",
            "DEAL_PRICE": 54.58,
            "DEAL_VOLUME": 120000,
            "DEAL_AMT": 6549600,
            "PREMIUM_RATIO": -0.007816760589,
            "BUYER_NAME": "机构专用",
            "SELLER_NAME": null
        })
    }

    fn response(count: usize, pages: usize, rows: Vec<Value>) -> String {
        serde_json::json!({
            "success": true,
            "code": 0,
            "result": {
                "count": count,
                "pages": pages,
                "pageNo": 1,
                "pageSize": PAGE_SIZE,
                "data": rows
            }
        })
        .to_string()
    }

    #[test]
    fn parses_verified_single_page_and_preserves_duplicate_rows() {
        let req = request("2026-11-27", "2026-11-27");
        let row = valid_row("2026-11-27 00:00:00");
        let body = response(2, 1, vec![row.clone(), row]);
        let parsed = parse_response(
            &body,
            &req,
            date_window("2026-11-27", "2026-11-27"),
            Instant::now() + Duration::from_secs(1),
        )
        .unwrap();
        match parsed {
            ParsedResponse::Page(page) => {
                assert_eq!(page.count, 2);
                assert_eq!(page.records.len(), 2);
                assert_eq!(page.records[0].volume_shares, 120000);
                assert_eq!(page.records[0].buyer_branch.as_deref(), Some("机构专用"));
                assert_eq!(page.records[0].seller_branch, None);
            }
            ParsedResponse::Empty => panic!("expected a data page"),
        }
    }

    #[test]
    fn accepts_only_the_verified_empty_envelope() {
        let req = request("2026-11-13", "2026-11-13");
        let deadline = Instant::now() + Duration::from_secs(1);
        let valid = r#"{"success":false,"code":9201,"result":null,"message":"返回数据为空"}"#;
        assert!(matches!(
            parse_response(valid, &req, date_window("2026-11-13", "2026-11-13"), deadline),
            Ok(ParsedResponse::Empty)
        ));
        let malformed = r#"{"success":false,"code":9201,"result":null,"message":"暂无数据"}"#;
        assert!(matches!(
            parse_response(malformed, &req, date_window("2026-11-13", "2026-11-13"), deadline),
            Err(DuckAkiError::SourceData(_))
        ));
    }

    #[test]
    fn rejects_identity_date_and_page_metadata_contradictions() {
        let req = request("2026-11-27", "2026-11-27");
        let window = date_window("2026-11-27", "2026-11-27");
        let deadline = Instant::now() + Duration::from_secs(1);

        let mut unknown_missing_marker = valid_row("2026-11-27");
        unknown_missing_marker["BUYER_NAME"] = Value::String("--".to_string());
        assert!(matches!(
            parse_response(&response(1, 1, vec![unknown_missing_marker]), &req, window, deadline),
            Err(DuckAkiError::SourceData(_))
        ));

        let mut wrong_identity = valid_row("2026-11-27");
        wrong_identity["SECUCODE"] = Value::String("601318.SZ".to_string());
        assert!(matches!(
            parse_response(&response(1, 1, vec![wrong_identity]), &req, window, deadline),
            Err(DuckAkiError::SourceData(_))
        ));
        assert!(matches!(
            parse_response(
                &response(1, 1, vec![valid_row("2026-11-28")]),
                &req,
                window,
                deadline
            ),
            Err(DuckAkiError::SourceData(_))
        ));
        assert!(matches!(
            parse_response(&response(2, 1, vec![valid_row("2026-11-27")]), &req, window, deadline),
            Err(DuckAkiError::SourceData(_))
        ));
    }

    #[test]
    fn splits_inclusive_windows_without_gaps_or_overlap() {
        let window = date_window("2026-11-01", "2026-11-10");
        let (left, right) = window.split().unwrap();
        assert_eq!(left, date_window("2026-11-01", "2026-11-05"));
        assert_eq!(right, date_window("2026-11-06", "2026-11-10"));
        assert!(date_window("2026-11-27", "2026-11-27").split().is_err());
    }

    #[test]
    fn rejects_nonintegral_and_out_of_range_volume() {
        assert_eq!(source_http::parse_scaled_decimal_i64("120000.000", 1), Some(120000));
        assert_eq!(source_http::parse_scaled_decimal_i64("1.2e3", 1), Some(1200));
        assert_eq!(source_http::parse_scaled_decimal_i64("120000.01", 1), None);
        assert_eq!(source_http::parse_scaled_decimal_i64("9223372036854775808", 1), None);
    }

    #[test]
    fn builds_fixed_ordered_query_for_each_window() {
        let req = request("2026-11-01", "2026-11-10");
        let params = query_params(&req, date_window("2026-11-06", "2026-11-10"));
        assert_eq!(params[0], ("sortColumns", "TRADE_DATE,DAILY_RANK".to_string()));
        assert_eq!(params[2], ("pageNumber", "1".to_string()));
        assert_eq!(params[3], ("pageSize", "100".to_string()));
        assert_eq!(params[5], ("columns", COLUMNS.to_string()));
        assert_eq!(
            params.last().unwrap().1,
            "(SECUCODE=\"601318.SH\")(SECURITY_TYPE_WEB=\"1\")(TRADE_DATE>='2026-11-06')(TRADE_DATE<='2026-11-10')"
        );
    }
}
