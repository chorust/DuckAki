use crate::core::DuckAkiError;
use std::io::Read;
use std::time::{Duration, Instant};

pub const MAX_HEADER_SIZE: usize = 32 * 1024;
pub const MAX_BODY_SIZE: usize = 1024 * 1024;

#[cfg(feature = "test-support")]
pub fn is_loopback_url(url: &str) -> bool {
    if url.contains('#') {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if scheme != "http" && scheme != "https" {
        return false;
    }
    let authority_end = rest
        .find(|character| matches!(character, '/' | '?'))
        .unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.contains('@') {
        return false;
    }
    let port = if let Some(port) = authority.strip_prefix("[::1]:") {
        port
    } else if let Some(port) = authority.strip_prefix("localhost:") {
        port
    } else if let Some(port) = authority.strip_prefix("127.0.0.1:") {
        port
    } else {
        return false;
    };
    port.parse::<u16>().is_ok_and(|port| port != 0)
}

#[cfg(feature = "test-support")]
pub fn resolve_endpoint(env_var: &str, prod_endpoint: &str) -> Result<String, DuckAkiError> {
    if let Ok(endpoint) = std::env::var(env_var) {
        let endpoint = endpoint.trim();
        if !endpoint.is_empty() {
            if is_loopback_url(endpoint) {
                return Ok(endpoint.to_string());
            }
            return Err(DuckAkiError::Internal(format!(
                "{env_var} must be a loopback URL, got: {endpoint}"
            )));
        }
    }
    Ok(prod_endpoint.to_string())
}

#[cfg(not(feature = "test-support"))]
pub fn resolve_endpoint(_env_var: &str, prod_endpoint: &str) -> Result<String, DuckAkiError> {
    Ok(prod_endpoint.to_string())
}

#[cfg(feature = "test-support")]
pub fn request_timeout_for_url(url: &str, default_secs: u64) -> Duration {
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
pub fn request_timeout_for_url(_url: &str, default_secs: u64) -> Duration {
    Duration::from_secs(default_secs)
}

pub fn check_deadline(
    source: &str,
    deadline: Instant,
    stage: &str,
) -> Result<(), DuckAkiError> {
    if Instant::now() >= deadline {
        return Err(DuckAkiError::SourceAccess(format!(
            "[{source}] request deadline exceeded during {stage}"
        )));
    }
    Ok(())
}

pub fn http_get_until_max_body(
    source: &str,
    base_url: &str,
    query_pairs: &[(&str, String)],
    deadline: Instant,
    max_body_size: usize,
) -> Result<String, DuckAkiError> {
    check_deadline(source, deadline, "request setup")?;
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
        .query_pairs(query_pairs.iter().map(|(key, value)| (*key, value.as_str())));

    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::LargeResponseHeader(actual, limit)) => {
            return Err(DuckAkiError::LimitExceeded(format!(
                "[{source}] response header size {actual} exceeds {limit} bytes limit"
            )));
        }
        Err(error) => {
            let message = error.to_string();
            return Err(DuckAkiError::SourceAccess(format!(
                "[{source}] connection/request error: {message}"
            )));
        }
    };

    check_deadline(source, deadline, "response headers")?;
    let status = response.status().as_u16();
    if status < 200 || status >= 300 {
        return Err(DuckAkiError::SourceAccess(format!(
            "[{source}] http_status={status}"
        )));
    }

    let reader = response.into_body().into_reader();
    let mut buffer = Vec::new();
    let take_limit = (max_body_size + 1) as u64;
    match reader.take(take_limit).read_to_end(&mut buffer) {
        Ok(_) => {
            if buffer.len() > max_body_size {
                return Err(DuckAkiError::LimitExceeded(format!(
                    "[{source}] response body exceeds {max_body_size} bytes limit"
                )));
            }
        }
        Err(error) => {
            return Err(DuckAkiError::SourceAccess(format!(
                "[{source}] read body failed: {error}"
            )));
        }
    }
    check_deadline(source, deadline, "response body")?;

    String::from_utf8(buffer).map_err(|error| {
        DuckAkiError::SourceData(format!("[{source}] body is not valid UTF-8: {error}"))
    })
}

pub fn parse_scaled_decimal_i64(text: &str, multiplier: i128) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (negative, unsigned) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (mantissa, exponent) = match unsigned.find(|c| matches!(c, 'e' | 'E')) {
        Some(index) => {
            let exp_str = &unsigned[index + 1..];
            let exp_digits = exp_str
                .strip_prefix('+')
                .or_else(|| exp_str.strip_prefix('-'))
                .unwrap_or(exp_str);
            if exp_digits.is_empty() || !exp_digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (&unsigned[..index], exp_str.parse::<i32>().ok()?)
        }
        None => (unsigned, 0),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((w, f)) => {
            if f.contains('.') || (w.is_empty() && f.is_empty()) {
                return None;
            }
            (w, f)
        }
        None => {
            if mantissa.is_empty() {
                return None;
            }
            (mantissa, "")
        }
    };
    if !whole.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let scale_shift: i32 = match multiplier {
        1 => 0,
        100 => 2,
        _ => return None,
    };
    let digits = format!("{whole}{fraction}");
    if digits.bytes().all(|b| b == b'0') {
        return Some(0);
    }
    let decimal_position = i64::try_from(whole.len())
        .ok()?
        .checked_add(i64::from(exponent))?
        .checked_add(i64::from(scale_shift))?;
    if decimal_position < 0 {
        return None;
    }
    let digit_count = i64::try_from(digits.len()).ok()?;
    if decimal_position < digit_count
        && digits.as_bytes()[decimal_position as usize..]
            .iter()
            .any(|b| *b != b'0')
    {
        return None;
    }
    let integer_digits = if decimal_position >= digit_count {
        let added_zeroes = usize::try_from(decimal_position - digit_count).ok()?;
        if added_zeroes > 20 {
            return None;
        }
        format!("{digits}{}", "0".repeat(added_zeroes))
    } else {
        digits[..decimal_position as usize].to_string()
    };
    let significant = integer_digits.trim_start_matches('0');
    let magnitude = if significant.is_empty() {
        0i128
    } else {
        significant.parse::<i128>().ok()?
    };
    let signed = if negative {
        magnitude.checked_neg()?
    } else {
        magnitude
    };
    i64::try_from(signed).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "test-support")]
    #[test]
    fn loopback_url_accepts_only_exact_loopback_authorities() {
        assert!(is_loopback_url("http://127.0.0.1:38123/api"));
        assert!(is_loopback_url("https://[::1]:38123/api"));
        assert!(is_loopback_url("http://localhost:8080/path?x=1"));
        assert!(!is_loopback_url("http://127.0.0.1.attacker:38123/api"));
        assert!(!is_loopback_url("http://localhost:38123.attacker/api"));
        assert!(!is_loopback_url("http://user@127.0.0.1:38123/api"));
        assert!(!is_loopback_url("http://127.0.0.1:0/api"));
        assert!(!is_loopback_url("http://127.0.0.1:8080/api#frag"));
        assert!(!is_loopback_url("https://data.eastmoney.com:443/api"));
    }

    #[test]
    fn scaled_decimal_parsing_handles_exact_and_rejected_values() {
        assert_eq!(parse_scaled_decimal_i64("100", 100), Some(10_000));
        assert_eq!(parse_scaled_decimal_i64("28775.86", 100), Some(2_877_586));
        assert_eq!(parse_scaled_decimal_i64("0.001", 100), None);
        assert_eq!(parse_scaled_decimal_i64("1.2e3", 1), Some(1200));
        assert_eq!(parse_scaled_decimal_i64("12345", 1), Some(12_345));
        assert_eq!(parse_scaled_decimal_i64("12345.5", 1), None);
        assert_eq!(
            parse_scaled_decimal_i64("999999999999999999999999999", 100),
            None
        );
    }
}
