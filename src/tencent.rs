use crate::core::{DailyRecord, DailyRequest, DuckAkiError, FetchBatch, TENCENT_SOURCE};
use crate::source_http;
use chrono::{NaiveDate, Utc};
use serde_json::{Map, Value};
use std::time::Instant;

pub const MAX_HEADER_SIZE: usize = source_http::MAX_HEADER_SIZE;
pub const MAX_BODY_SIZE: usize = source_http::MAX_BODY_SIZE;
pub const MAX_RAW_ROWS: usize = 640;
pub const PROD_ENDPOINT: &str = "https://proxy.finance.qq.com/ifzqgtimg/appstock/app/newfqkline/get";

const SOURCE: &str = TENCENT_SOURCE;
const ADJUSTMENT_KEYS: [&str; 3] = ["day", "qfqday", "hfqday"];

struct RawDailyRow {
    trade_date: String,
    open: String,
    close: String,
    high: String,
    low: String,
    volume: String,
    amount: String,
}

fn requested_adjustment_key(req: &DailyRequest) -> &'static str {
    match req.adjust {
        crate::core::Adjustment::None => "day",
        crate::core::Adjustment::Qfq => "qfqday",
        crate::core::Adjustment::Hfq => "hfqday",
    }
}

fn request_query(req: &DailyRequest) -> Vec<(&'static str, String)> {
    let adjust = match req.adjust {
        crate::core::Adjustment::None => "",
        crate::core::Adjustment::Qfq => "qfq",
        crate::core::Adjustment::Hfq => "hfq",
    };
    vec![(
        "param",
        format!(
            "{},day,{},{},{MAX_RAW_ROWS},{}",
            req.symbol,
            req.start_date.format("%Y-%m-%d"),
            req.end_date.format("%Y-%m-%d"),
            adjust
        ),
    )]
}

fn check_deadline(deadline: Option<Instant>, stage: &str) -> Result<(), DuckAkiError> {
    if let Some(deadline) = deadline {
        source_http::check_deadline(SOURCE, deadline, stage)?;
    }
    Ok(())
}

fn source_data_error(message: impl Into<String>) -> DuckAkiError {
    DuckAkiError::SourceData(format!("[{SOURCE}] {}", message.into()))
}

fn validate_quote_identity(
    node: &Map<String, Value>,
    req: &DailyRequest,
) -> Result<bool, DuckAkiError> {
    let Some(qt) = node.get("qt") else {
        return Ok(false);
    };
    let identities = qt
        .as_object()
        .ok_or_else(|| source_data_error("quote identity is not an object"))?;
    let identity = identities
        .get(&req.symbol)
        .ok_or_else(|| source_data_error("quote identity does not match requested symbol"))?;
    let identity = identity
        .as_array()
        .ok_or_else(|| source_data_error("quote identity is not an array"))?;
    if identity.len() < 3 {
        return Err(source_data_error("quote identity is incomplete"));
    }
    let market_type = identity[0]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| source_data_error("quote identity has no market type"))?;
    let name = identity[1]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| source_data_error("quote identity has no security name"))?;
    let code = identity[2]
        .as_str()
        .ok_or_else(|| source_data_error("quote identity has no security code"))?;
    let requested_code = req.symbol.get(2..).unwrap_or_default();
    if code != requested_code {
        return Err(source_data_error("quote identity security code mismatch"));
    }
    let _ = (market_type, name);
    Ok(true)
}

fn parse_finite_number(value: &str, field: &str, date: NaiveDate) -> Result<f64, DuckAkiError> {
    let number = value
        .trim()
        .parse::<f64>()
        .map_err(|_| source_data_error(format!("invalid {field} on {date}")))?;
    if !number.is_finite() {
        return Err(source_data_error(format!("non-finite {field} on {date}")));
    }
    Ok(number)
}

fn parse_row_field(row: &[Value], index: usize) -> Result<String, DuckAkiError> {
    match &row[index] {
        Value::String(value) => Ok(value.clone()),
        Value::Number(value) => Ok(value.to_string()),
        _ => Err(source_data_error(format!(
            "daily row field {index} has an invalid type"
        ))),
    }
}

fn parse_row_fields(row: &Value) -> Result<RawDailyRow, DuckAkiError> {
    let row = row
        .as_array()
        .ok_or_else(|| source_data_error("daily row is not an array"))?;
    if row.len() < 9 {
        return Err(source_data_error(format!(
            "daily row has {} fields; expected at least 9",
            row.len()
        )));
    }

    Ok(RawDailyRow {
        trade_date: parse_row_field(row, 0)?,
        open: parse_row_field(row, 1)?,
        close: parse_row_field(row, 2)?,
        high: parse_row_field(row, 3)?,
        low: parse_row_field(row, 4)?,
        volume: parse_row_field(row, 5)?,
        amount: parse_row_field(row, 8)?,
    })
}

fn parse_daily_response_until(
    body: &str,
    req: &DailyRequest,
    fetched_at_micros: i64,
    deadline: Option<Instant>,
) -> Result<Vec<DailyRecord>, DuckAkiError> {
    check_deadline(deadline, "response parsing")?;
    let response: Value = serde_json::from_str(body)
        .map_err(|_| source_data_error("response is not valid JSON"))?;
    let envelope = response
        .as_object()
        .ok_or_else(|| source_data_error("response envelope is not an object"))?;
    let code = envelope
        .get("code")
        .and_then(Value::as_i64)
        .ok_or_else(|| source_data_error("response code is missing or invalid"))?;
    if code != 0 {
        return Err(source_data_error("response code indicates failure"));
    }
    let message = envelope
        .get("msg")
        .and_then(Value::as_str)
        .ok_or_else(|| source_data_error("response message is missing or invalid"))?;
    if !message.is_empty() {
        return Err(source_data_error("response message is not empty"));
    }
    let data = envelope
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| source_data_error("response data is not an object"))?;
    let node = data
        .get(&req.symbol)
        .and_then(Value::as_object)
        .ok_or_else(|| source_data_error("requested symbol node is missing or invalid"))?;

    let quote_identity_matches = validate_quote_identity(node, req)?;
    let requested_key = requested_adjustment_key(req);
    let mut series_by_key: [Option<&Vec<Value>>; 3] = [None, None, None];
    for (index, key) in ADJUSTMENT_KEYS.iter().enumerate() {
        if let Some(value) = node.get(*key) {
            let rows = value
                .as_array()
                .ok_or_else(|| source_data_error(format!("series '{key}' is not an array")))?;
            series_by_key[index] = Some(rows);
        }
    }

    let day_rows = series_by_key[0];
    let requested_index = ADJUSTMENT_KEYS
        .iter()
        .position(|key| *key == requested_key)
        .unwrap();
    let requested_rows = series_by_key[requested_index];

    let has_any_nonempty = series_by_key
        .iter()
        .flatten()
        .any(|rows| !rows.is_empty());

    // Verified empty shape: `day: []` with complete matching `qt` identity and no conflicting non-empty series.
    if !has_any_nonempty {
        if day_rows.is_some_and(|rows| rows.is_empty())
            && series_by_key[1].is_none()
            && series_by_key[2].is_none()
            && quote_identity_matches
        {
            check_deadline(deadline, "response validation")?;
            return Ok(Vec::new());
        }
        return Err(source_data_error(
            "unverified empty series shape or missing matching quote identity",
        ));
    }

    let requested_rows = requested_rows.ok_or_else(|| {
        source_data_error(format!("requested series '{requested_key}' is missing"))
    })?;
    if requested_rows.is_empty() {
        return Err(source_data_error(format!(
            "requested series '{requested_key}' is empty while another series is non-empty"
        )));
    }

    for (index, other) in series_by_key.iter().enumerate() {
        if index == requested_index {
            continue;
        }
        if let Some(other) = other {
            if !other.is_empty() && *other != requested_rows {
                return Err(source_data_error("conflicting adjustment series"));
            }
        }
    }
    if requested_rows.len() > MAX_RAW_ROWS {
        return Err(DuckAkiError::LimitExceeded(format!(
            "[{SOURCE}] raw row count {} exceeds maximum {MAX_RAW_ROWS}",
            requested_rows.len()
        )));
    }

    let (market, code) = req.symbol.split_at(2);
    let volume_multiplier = if market == "sh" && (code.starts_with("688") || code.starts_with("689")) {
        1
    } else {
        100
    };
    let adjustment = req.adjust.as_str().to_string();
    let mut records = Vec::with_capacity(requested_rows.len());
    let mut previous_date = None;

    for row in requested_rows {
        check_deadline(deadline, "record parsing")?;
        let fields = parse_row_fields(row)?;
        let trade_date = NaiveDate::parse_from_str(fields.trade_date.trim(), "%Y-%m-%d")
            .map_err(|_| source_data_error("daily row has an invalid date"))?;
        if trade_date > req.end_date {
            return Err(source_data_error(format!(
                "daily row date {trade_date} exceeds requested end date {}",
                req.end_date
            )));
        }
        if let Some(previous_date) = previous_date {
            if trade_date == previous_date {
                return Err(source_data_error(format!("duplicate trade date {trade_date}")));
            }
            if trade_date < previous_date {
                return Err(source_data_error("trade dates are not strictly increasing"));
            }
        }
        previous_date = Some(trade_date);

        let open = parse_finite_number(&fields.open, "open", trade_date)?;
        let close = parse_finite_number(&fields.close, "close", trade_date)?;
        let high = parse_finite_number(&fields.high, "high", trade_date)?;
        let low = parse_finite_number(&fields.low, "low", trade_date)?;
        let volume = source_http::parse_scaled_decimal_i64(&fields.volume, volume_multiplier)
            .ok_or_else(|| {
                source_data_error(format!("invalid or non-integral volume on {trade_date}"))
            })?;
        if volume < 0 {
            return Err(source_data_error(format!("negative volume on {trade_date}")));
        }
        let raw_amount = parse_finite_number(&fields.amount, "amount", trade_date)?;
        if raw_amount < 0.0 {
            return Err(source_data_error(format!("negative amount on {trade_date}")));
        }
        let amount = raw_amount * 10_000.0;
        if !amount.is_finite() {
            return Err(source_data_error(format!("amount overflows CNY on {trade_date}")));
        }

        records.push(DailyRecord {
            symbol: req.symbol.clone(),
            trade_date,
            open,
            high,
            low,
            close,
            volume_shares: Some(volume),
            amount: Some(amount),
            currency: "CNY".to_string(),
            source: SOURCE.to_string(),
            adjustment: adjustment.clone(),
            fetched_at_micros,
        });
    }

    if requested_rows.len() == MAX_RAW_ROWS
        && records
            .first()
            .is_some_and(|record| record.trade_date > req.start_date)
    {
        return Err(source_data_error(
            "640-row response does not cover the requested start date",
        ));
    }
    check_deadline(deadline, "record validation")?;
    records.retain(|record| record.trade_date >= req.start_date);
    check_deadline(deadline, "date filtering")?;
    Ok(records)
}

#[cfg(test)]
fn parse_daily_response(
 body: &str,
 req: &DailyRequest,
 fetched_at_micros: i64,
) -> Result<Vec<DailyRecord>, DuckAkiError> {
    parse_daily_response_until(body, req, fetched_at_micros, None)
}

pub(crate) fn fetch_and_validate(req: &DailyRequest) -> Result<FetchBatch, DuckAkiError> {
    if req.source != SOURCE {
        return Err(DuckAkiError::InvalidArgument(format!(
            "Tencent adapter received source '{}'",
            req.source
        )));
    }
    let endpoint = source_http::resolve_endpoint("DUCKAKI_TEST_TENCENT_ENDPOINT", PROD_ENDPOINT)?;
    let deadline = Instant::now() + source_http::request_timeout_for_url(&endpoint, 30);
    let query = request_query(req);
    let body = source_http::http_get_until_max_body(
        SOURCE,
        &endpoint,
        &query,
        deadline,
        MAX_BODY_SIZE,
    )?;
    let records = parse_daily_response_until(&body, req, 0, Some(deadline))?;
    let mut batch = FetchBatch::validate_and_create_with_deadline(records, req, 0, deadline)?;
    check_deadline(Some(deadline), "output preparation")?;

    let fetched_at_micros = Utc::now().timestamp_micros();
    batch.fetched_at_micros = fetched_at_micros;
    for record in &mut batch.records {
        record.fetched_at_micros = fetched_at_micros;
    }
    check_deadline(Some(deadline), "output preparation")?;
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Adjustment;
    use chrono::NaiveDate;
    use serde_json::json;

    const FIXTURE: &str = include_str!("../tests/fixtures/tencent_daily.json");

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    fn request(symbol: &str, start: &str, end: &str, adjust: Adjustment) -> DailyRequest {
        DailyRequest {
            symbol: symbol.to_string(),
            start_date: date(start),
            end_date: date(end),
            source: SOURCE.to_string(),
            adjust,
        }
    }

    fn fixture_case(name: &str) -> Value {
        serde_json::from_str::<Value>(FIXTURE).unwrap()[name].clone()
    }

    fn parse_fixture(
        name: &str,
        req: &DailyRequest,
    ) -> Result<Vec<DailyRecord>, DuckAkiError> {
        let body = serde_json::to_string(&fixture_case(name)).unwrap();
        parse_daily_response(&body, req, 123)
    }

    fn set_first_row_field(case: &mut Value, symbol: &str, key: &str, index: usize, value: &str) {
        case["data"][symbol][key][0][index] = json!(value);
    }

    fn set_row_field(case: &mut Value, key: &str, row_index: usize, index: usize, value: &str) {
        case["data"]["sh600000"][key][row_index][index] = json!(value);
    }

    #[test]
    fn ignores_uncontracted_array_indexes() {
        let mut case = fixture_case("none_day");
        case["data"]["sh600000"]["day"][0][6] = json!({"extra": true});
        case["data"]["sh600000"]["day"][0][7] = json!(["not", "numeric"]);
        case["data"]["sh600000"]["day"][0][9] = Value::Null;
        let req = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::None);
        let body = serde_json::to_string(&case).unwrap();
        assert_eq!(parse_daily_response(&body, &req, 0).unwrap().len(), 1);
    }

    #[test]
    fn rejects_comma_separated_rows() {
        let mut case = fixture_case("none_day");
        case["data"]["sh600000"]["day"][0] = json!(
            "2024-01-02,10.00,9.90,10.10,10.20,100,{},0,10100.00,"
        );
        let req = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::None);
        let body = serde_json::to_string(&case).unwrap();
        assert!(matches!(
            parse_daily_response(&body, &req, 0),
            Err(DuckAkiError::SourceData(_))
        ));
    }

    #[test]
    fn parses_adjustment_series_and_converts_units() {
        let none = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::None);
        let records = parse_fixture("none_day", &none).unwrap();
        assert_eq!(records[0].adjustment, "none");
        assert_eq!(records[0].volume_shares, Some(10_000));
        assert_eq!(records[0].amount, Some(101_000_000.0));
        assert_eq!(records[0].fetched_at_micros, 123);

        let qfq = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::Qfq);
        assert_eq!(parse_fixture("qfq_qfqday", &qfq).unwrap()[0].adjustment, "qfq");
        let hfq = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::Hfq);
        assert_eq!(parse_fixture("hfq_hfqday", &hfq).unwrap()[0].adjustment, "hfq");

        let sh688 = request("sh688012", "2024-02-01", "2024-02-01", Adjustment::None);
        assert_eq!(
            parse_fixture("sh688_volume_shares", &sh688).unwrap()[0].volume_shares,
            Some(12_345)
        );
        let sh689 = request("sh689009", "2024-02-01", "2024-02-01", Adjustment::None);
        assert_eq!(
            parse_fixture("sh689_volume_cdrs", &sh689).unwrap()[0].volume_shares,
            Some(2_345)
        );
        let other = request("sz000001", "2024-02-01", "2024-02-01", Adjustment::None);
        assert_eq!(
            parse_fixture("other_code_volume_lots", &other).unwrap()[0].volume_shares,
            Some(1_234_500)
        );
    }

    #[test]
    fn parses_upstream_array_rows_and_maps_ohlc_positions() {
        let body = json!({
            "code": 0,
            "msg": "",
            "data": {
                "sh600000": {
                    "qfqday": [[
                        "2021-10-29",
                        "1602.06",
                        "1603.14",
                        "1625.06",
                        "1590.06",
                        "28775.86",
                        {},
                        "0.23",
                        "526689.90",
                        ""
                    ]]
                }
            }
        });
        let req = request("sh600000", "2021-10-29", "2021-10-29", Adjustment::Qfq);
        let body = serde_json::to_string(&body).unwrap();
        let records = parse_daily_response(&body, &req, 123).unwrap();
        assert_eq!(records[0].open, 1602.06);
        assert_eq!(records[0].close, 1603.14);
        assert_eq!(records[0].high, 1625.06);
        assert_eq!(records[0].low, 1590.06);
        assert_eq!(records[0].volume_shares, Some(2_877_586));
        assert_eq!(records[0].amount, Some(5_266_899_000.0));
    }

    #[test]
    fn accepts_negative_adjusted_prices_and_filters_only_after_validation() {
        let qfq = request("sh600000", "1991-04-03", "1991-04-04", Adjustment::Qfq);
        let records = parse_fixture("finite_negative_qfq_prices", &qfq).unwrap();
        assert_eq!(records.len(), 2);
        assert!(records[0].open < 0.0 && records[1].close < 0.0);

        let range = request("sh600000", "2024-01-02", "2024-01-03", Adjustment::None);
        let records = parse_fixture("pre_start_rows_request_2024_01_02_to_2024_01_03", &range).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].trade_date, date("2024-01-02"));

        let mut invalid_pre_start =
            fixture_case("pre_start_rows_request_2024_01_02_to_2024_01_03");
        set_row_field(&mut invalid_pre_start, "day", 0, 1, "NaN");
        let body = serde_json::to_string(&invalid_pre_start).unwrap();
        assert!(parse_daily_response(&body, &range, 0).is_err());
    }

    #[test]
    fn accepts_only_proven_empty_shapes() {
        for adjust in [Adjustment::None, Adjustment::Qfq, Adjustment::Hfq] {
            let req = request("sh689009", "2024-01-01", "2024-01-31", adjust);
            assert!(parse_fixture("prelisting_empty_matching_qt_identity", &req)
                .unwrap()
                .is_empty());
            assert!(parse_fixture("ambiguous_empty_day_without_identity", &req).is_err());
            assert!(parse_fixture("ambiguous_empty_missing_symbol_data", &req).is_err());
        }

        // Unverified `qfqday: []` / `hfqday: []` must be rejected even with matching qt identity.
        for (key, adjust) in [("qfqday", Adjustment::Qfq), ("hfqday", Adjustment::Hfq)] {
            let unverified = json!({
                "code": 0,
                "msg": "",
                "data": {
                    "sh689009": {
                        key: [],
                        "qt": {
                            "sh689009": ["1", "九号公司-WD", "689009"]
                        }
                    }
                }
            });
            let req = request("sh689009", "2024-01-01", "2024-01-31", adjust);
            assert!(parse_daily_response(&unverified.to_string(), &req, 0).is_err());
        }
    }

    #[test]
    fn rejects_bad_symbol_identity_adjustment_and_date_shapes() {
        let daily = request("sh600000", "2024-04-01", "2024-05-02", Adjustment::None);
        assert!(parse_fixture("identity_mismatch_in_qt", &daily).is_err());
        assert!(parse_fixture("missing_requested_symbol_node", &daily).is_err());
        assert!(parse_fixture("conflicting_nonempty_adjustment_series", &daily).is_err());
        let end_bound = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::None);
        assert!(parse_fixture("end_date_overflow_request_2024_01_02", &end_bound).is_err());
        let qfq = request("sh688981", "2026-02-12", "2026-02-12", Adjustment::Qfq);
        assert!(parse_fixture("ordinary_day_fallback_for_qfq_request", &qfq).is_err());
        assert!(parse_fixture(
            "duplicate_dates",
            &request("sh600000", "2024-03-01", "2024-03-01", Adjustment::None)
        )
        .is_err());
        let mut decreasing = fixture_case("duplicate_dates");
        set_row_field(&mut decreasing, "day", 1, 0, "2024-02-29");
        let body = serde_json::to_string(&decreasing).unwrap();
        let march_range = request("sh600000", "2024-02-29", "2024-03-01", Adjustment::None);
        assert!(parse_daily_response(&body, &march_range, 0).is_err());
    }

    #[test]
    fn checks_full_640_row_lookback_coverage() {
        let sufficient = request(
            "sh600000",
            "2024-06-01",
            "2025-10-01",
            Adjustment::None,
        );
        assert_eq!(
            parse_fixture("full_640_sufficient_lookback_start_2024_06_01_end_2025_10_01", &sufficient)
                .unwrap()
                .len(),
            488
        );
        let insufficient = request(
            "sh600000",
            "2024-01-01",
            "2025-11-01",
            Adjustment::None,
        );
        assert!(parse_fixture(
            "full_640_insufficient_lookback_start_2024_01_01_end_2025_11_01",
            &insufficient
        )
        .is_err());
    }

    #[test]
    fn rejects_invalid_numeric_fields_and_nonintegral_or_overflowing_volume() {
        for (index, invalid) in [
            (1, "NaN"),
            (2, "inf"),
            (3, "bad"),
            (4, "NaN"),
            (5, "not-volume"),
            (8, "1e9999"),
        ] {
            let mut case = fixture_case("none_day");
            set_first_row_field(&mut case, "sh600000", "day", index, invalid);
            let body = serde_json::to_string(&case).unwrap();
            let req = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::None);
            assert!(parse_daily_response(&body, &req, 0).is_err());
        }

        let mut fractional = fixture_case("other_code_volume_lots");
        set_first_row_field(&mut fractional, "sz000001", "day", 5, "0.001");
        let body = serde_json::to_string(&fractional).unwrap();
        let req = request("sz000001", "2024-02-01", "2024-02-01", Adjustment::None);
        assert!(parse_daily_response(&body, &req, 0).is_err());

        let mut overflow = fixture_case("other_code_volume_lots");
        set_first_row_field(
            &mut overflow,
            "sz000001",
            "day",
            5,
            "999999999999999999999999999999999999999999",
        );
        let body = serde_json::to_string(&overflow).unwrap();
        assert!(parse_daily_response(&body, &req, 0).is_err());
    }

    #[test]
    fn validates_envelope_status_and_message() {
        let req = request("sh600000", "2024-01-02", "2024-01-02", Adjustment::None);
        let mut bad_code = fixture_case("none_day");
        bad_code["code"] = json!(1);
        let body = serde_json::to_string(&bad_code).unwrap();
        assert!(parse_daily_response(&body, &req, 0).is_err());

        let mut bad_message = fixture_case("none_day");
        bad_message["msg"] = json!("source error");
        let body = serde_json::to_string(&bad_message).unwrap();
        assert!(parse_daily_response(&body, &req, 0).is_err());
    }

    #[test]
    fn builds_the_fixed_tencent_request_parameter() {
        let req = request("sh600000", "2024-01-02", "2024-01-03", Adjustment::None);
        assert_eq!(
            request_query(&req),
            vec![(
                "param",
                "sh600000,day,2024-01-02,2024-01-03,640,".to_string()
            )]
        );
        let qfq = request("sh600000", "2024-01-02", "2024-01-03", Adjustment::Qfq);
        assert!(request_query(&qfq)[0].1.ends_with(",640,qfq"));
    }
}
