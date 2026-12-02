//! Parsers turning raw platform payloads into [`HotStock`] records.
//!
//! Every parser mirrors the upstream Python implementation field by field so
//! that the aggregated result stays byte-compatible with the reference.

use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::models::{HotStock, PlatformKey};

/// Extract a six-digit A-share code from a platform identifier.
///
/// The longest digit run inside `value` is selected; the trailing six digits
/// of that run are returned when it is at least six digits long. Identifiers
/// without a six-digit run, such as Hong Kong tickers, yield an empty string.
///
/// # Arguments
///
/// * `value` - Raw identifier such as `SH600410` or `sz000158`.
///
/// # Returns
///
/// Six-digit A-share code, or an empty string.
pub fn extract_code(value: &str) -> String {
    let text = value.trim();
    let mut runs: Vec<&str> = Vec::new();
    let mut start: Option<usize> = None;
    for (position, character) in text.char_indices() {
        if character.is_ascii_digit() {
            start.get_or_insert(position);
        } else if let Some(from) = start.take() {
            runs.push(&text[from..position]);
        }
    }
    if let Some(from) = start {
        runs.push(&text[from..]);
    }

    let Some(longest) = runs.iter().max_by_key(|run| run.len()) else {
        return String::new();
    };
    if longest.len() >= 6 {
        longest[longest.len() - 6..].to_owned()
    } else {
        String::new()
    }
}

/// Convert a JSON value into a float, treating blank and boolean values as absent.
fn as_float(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Null => None,
        Value::Bool(_) => None,
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

/// Convert a JSON value into a strictly positive integer.
fn as_positive_int(value: Option<&Value>) -> Option<usize> {
    let number = as_float(value)?;
    if number <= 0.0 {
        return None;
    }
    Some(number as usize)
}

/// Convert a JSON value into trimmed text, treating blanks as absent.
fn as_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// Iterate the object entries of a JSON array, skipping non objects.
fn iter_mappings(value: Option<&Value>) -> impl Iterator<Item = &Map<String, Value>> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

/// Iterate the array entries of a JSON array, skipping non arrays.
fn iter_sequences(value: Option<&Value>) -> impl Iterator<Item = &Vec<Value>> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
}

/// Parse a JSON array encoded inside a string cell, keeping object entries.
fn json_list(value: Option<&Value>) -> Vec<Map<String, Value>> {
    let Some(text) = value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    else {
        return Vec::new();
    };
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(entries)) => entries
            .into_iter()
            .filter_map(|entry| match entry {
                Value::Object(object) => Some(object),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Return a truthy string value, treating blanks as absent.
fn truthy_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// Read a named column from a header driven row.
///
/// # Arguments
///
/// * `row` - Data row cells.
/// * `columns` - Column name to position mapping built from the header row.
/// * `name` - Column name to read.
///
/// # Returns
///
/// Cell value, or [`None`] when the column is missing or the row is short.
fn cell<'row>(row: &'row [Value], columns: &[(String, usize)], name: &str) -> Option<&'row Value> {
    columns
        .iter()
        .find_map(|(column, position)| (column == name).then_some(*position))
        .and_then(|position| row.get(position))
}

/// Parse the Eastmoney stock rank payload.
///
/// # Arguments
///
/// * `payload` - Decoded JSON with a `data` list ordered by rank.
///
/// # Returns
///
/// Stocks with the rank taken from `rk` when valid, else the list position.
pub fn parse_em(payload: &Value) -> Result<Vec<HotStock>> {
    let mut stocks = Vec::new();
    for (index, item) in iter_mappings(payload.get("data")).enumerate() {
        let position = index + 1;
        let code = extract_code(item.get("sc").and_then(Value::as_str).unwrap_or_default());
        if code.is_empty() {
            continue;
        }
        let rank = as_positive_int(item.get("rk")).unwrap_or(position);
        stocks.push(HotStock::new(rank, code));
    }
    Ok(stocks)
}

/// Parse the Tonghuashun hot stock payload.
///
/// # Arguments
///
/// * `payload` - Decoded JSON with `data.stock_list` entries.
///
/// # Returns
///
/// Stocks carrying the heat from `rate` and concept tags.
pub fn parse_ths(payload: &Value) -> Result<Vec<HotStock>> {
    let stock_list = payload
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("stock_list"));
    let mut stocks = Vec::new();
    for (index, item) in iter_mappings(stock_list).enumerate() {
        let position = index + 1;
        let code = extract_code(item.get("code").and_then(Value::as_str).unwrap_or_default());
        if code.is_empty() {
            continue;
        }
        let concepts = item
            .get("tag")
            .and_then(Value::as_object)
            .and_then(|tag| tag.get("concept_tag"))
            .and_then(Value::as_array)
            .map(|tags| {
                tags.iter()
                    .filter_map(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        stocks.push(HotStock {
            rank: as_positive_int(item.get("order")).unwrap_or(position),
            code,
            name: as_text(item.get("name")),
            heat: as_float(item.get("rate")),
            concepts,
            ..HotStock::new(position, String::new())
        });
    }
    Ok(stocks)
}

/// Parse the Kaipanla popularity payload.
///
/// # Arguments
///
/// * `payload` - Decoded JSON whose `List` rows look like
///   `[code, name, pct, flag, rank, 0, 0]`.
///
/// # Returns
///
/// Stocks with the rank taken from the fifth column when positive.
pub fn parse_kpl(payload: &Value) -> Result<Vec<HotStock>> {
    let mut stocks = Vec::new();
    for (index, row) in iter_sequences(payload.get("List")).enumerate() {
        let position = index + 1;
        if row.len() < 2 {
            continue;
        }
        let code = extract_code(row[0].as_str().unwrap_or_default());
        if code.is_empty() {
            continue;
        }
        let rank = if row.len() >= 5 {
            as_positive_int(row.get(4))
        } else {
            None
        };
        stocks.push(HotStock {
            rank: rank.unwrap_or(position),
            code,
            name: as_text(row.get(1)),
            pct: if row.len() >= 3 {
                as_float(row.get(2))
            } else {
                None
            },
            ..HotStock::new(position, String::new())
        });
    }
    Ok(stocks)
}

/// Parse the Tongdaxin payload laid out as header plus data rows.
///
/// # Arguments
///
/// * `payload` - Decoded JSON list containing a header row whose cells are
///   column names followed by string data rows.
///
/// # Returns
///
/// Stocks enriched with concepts, reason and consecutive-board text.
///
/// # Errors
///
/// Returns [`Error::Parse`] when the payload root is not a list.
pub fn parse_tdx(payload: &Value) -> Result<Vec<HotStock>> {
    let Some(entries) = payload.as_array() else {
        return Err(Error::Parse("通达信返回结构应为列表".to_owned()));
    };

    let mut header: Option<&Vec<Value>> = None;
    let mut rows: Vec<&Vec<Value>> = Vec::new();
    for item in entries {
        let Some(row) = item.as_array() else {
            continue;
        };
        if row.is_empty() {
            continue;
        }
        let Some(first) = row[0].as_str() else {
            continue;
        };
        if row.iter().any(|cell| cell.as_str() == Some("sec_code")) {
            header = Some(row);
        } else if !first.is_empty()
            && first
                .trim_start_matches('-')
                .chars()
                .all(|c| c.is_ascii_digit())
        {
            rows.push(row);
        }
    }

    let columns: Vec<(String, usize)> = header
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(position, name)| (name.as_str().unwrap_or_default().to_owned(), position))
                .collect()
        })
        .unwrap_or_default();

    let mut stocks = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let position = index + 1;
        let code = extract_code(
            cell(row, &columns, "sec_code")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        if code.is_empty() {
            continue;
        }
        let concepts = json_list(cell(row, &columns, "gnbk"))
            .into_iter()
            .filter_map(|entry| {
                entry
                    .get("name")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .collect();
        stocks.push(HotStock {
            rank: as_positive_int(cell(row, &columns, "ranking")).unwrap_or(position),
            code,
            name: as_text(cell(row, &columns, "stock_name")),
            price: as_float(cell(row, &columns, "now_price")),
            pct: as_float(cell(row, &columns, "chg")),
            concepts,
            reason: as_text(cell(row, &columns, "reason")),
            board: as_text(cell(row, &columns, "riseDay")),
            ..HotStock::new(position, String::new())
        });
    }
    Ok(stocks)
}

/// Parse the Xueqiu hot stock payload.
///
/// # Arguments
///
/// * `payload` - Decoded JSON with `data.items` ordered by rank.
///
/// # Returns
///
/// Stocks with the popularity value as heat and the change percentage.
pub fn parse_xq(payload: &Value) -> Result<Vec<HotStock>> {
    let items = payload
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("items"));
    let mut stocks = Vec::new();
    for (index, item) in iter_mappings(items).enumerate() {
        let position = index + 1;
        let raw = truthy_str(item.get("code"))
            .or_else(|| truthy_str(item.get("symbol")))
            .unwrap_or_default();
        let code = extract_code(raw);
        if code.is_empty() {
            continue;
        }
        stocks.push(HotStock {
            rank: position,
            code,
            name: as_text(item.get("name")),
            price: as_float(item.get("current")),
            pct: as_float(item.get("chg")),
            heat: as_float(item.get("value")),
            ..HotStock::new(position, String::new())
        });
    }
    Ok(stocks)
}

/// Parse the Cailianshe hot stock payload.
///
/// # Arguments
///
/// * `payload` - Decoded JSON with a `data` list ordered by rank.
///
/// # Returns
///
/// Stocks with the change percentage and the latest price.
pub fn parse_cls(payload: &Value) -> Result<Vec<HotStock>> {
    let mut stocks = Vec::new();
    for (index, item) in iter_mappings(payload.get("data")).enumerate() {
        let position = index + 1;
        let Some(stock) = item.get("stock").and_then(Value::as_object) else {
            continue;
        };
        let code = extract_code(
            stock
                .get("StockID")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        if code.is_empty() {
            continue;
        }
        let name = as_text(stock.get("name"))
            .map(|name| name.replace(' ', ""))
            .filter(|name| !name.is_empty());
        stocks.push(HotStock {
            rank: position,
            code,
            name,
            pct: as_float(stock.get("RiseRange")),
            price: as_float(stock.get("last")),
            ..HotStock::new(position, String::new())
        });
    }
    Ok(stocks)
}

/// Parse the Taoguba hot notice payload.
///
/// # Arguments
///
/// * `payload` - Decoded JSON with a `dto` list carrying `ranking`.
///
/// # Returns
///
/// Stocks enriched with concept tags, popularity and board text.
pub fn parse_tgb(payload: &Value) -> Result<Vec<HotStock>> {
    let mut stocks = Vec::new();
    for (index, item) in iter_mappings(payload.get("dto")).enumerate() {
        let position = index + 1;
        let code = extract_code(
            item.get("fullCode")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        if code.is_empty() {
            continue;
        }
        let concepts = iter_mappings(item.get("gnList"))
            .filter_map(|entry| entry.get("gnName").and_then(Value::as_str))
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        stocks.push(HotStock {
            rank: as_positive_int(item.get("ranking")).unwrap_or(position),
            code,
            name: as_text(item.get("stockName")),
            heat: as_float(item.get("popularValue")),
            concepts,
            reason: as_text(item.get("reason")),
            board: as_text(item.get("linkingBoard")),
            ..HotStock::new(position, String::new())
        });
    }
    Ok(stocks)
}

/// Parse the Dazhihui hot stock payload.
///
/// # Arguments
///
/// * `payload` - Decoded JSON whose `result` rows map a symbol to a score.
///
/// # Returns
///
/// Stocks with the platform score stored as heat.
pub fn parse_dzh(payload: &Value) -> Result<Vec<HotStock>> {
    let mut stocks = Vec::new();
    for (index, item) in iter_mappings(payload.get("result")).enumerate() {
        let position = index + 1;
        let Some((symbol, score)) = item.iter().next() else {
            continue;
        };
        let code = extract_code(symbol);
        if code.is_empty() {
            continue;
        }
        stocks.push(HotStock {
            rank: position,
            code,
            heat: as_float(Some(score)),
            ..HotStock::new(position, String::new())
        });
    }
    Ok(stocks)
}

/// Signature of a platform payload parser.
pub type Parser = fn(&Value) -> Result<Vec<HotStock>>;

/// Parser associated with each supported platform key.
pub const PARSERS: [(PlatformKey, Parser); 8] = [
    (PlatformKey::Em, parse_em),
    (PlatformKey::Ths, parse_ths),
    (PlatformKey::Kpl, parse_kpl),
    (PlatformKey::Tdx, parse_tdx),
    (PlatformKey::Xq, parse_xq),
    (PlatformKey::Cls, parse_cls),
    (PlatformKey::Tgb, parse_tgb),
    (PlatformKey::Dzh, parse_dzh),
];

/// Return the parser associated with `key`.
///
/// # Arguments
///
/// * `key` - Platform key.
///
/// # Returns
///
/// Parser turning that platform payload into stocks.
///
/// # Errors
///
/// Returns [`Error::UnknownPlatform`] when no parser is registered.
pub fn parser_for(key: PlatformKey) -> Result<Parser> {
    PARSERS
        .iter()
        .find_map(|(candidate, parser)| (*candidate == key).then_some(*parser))
        .ok_or_else(|| Error::UnknownPlatform(key.to_string()))
}

/// Parse a payload with the parser registered for `key`.
///
/// # Arguments
///
/// * `key` - Platform key.
/// * `payload` - Decoded JSON payload.
///
/// # Returns
///
/// Stocks parsed from that payload.
///
/// # Errors
///
/// Returns [`Error::UnknownPlatform`] when no parser is registered and
/// [`Error::Parse`] when the payload structure is unsupported.
pub fn parse_platform(key: PlatformKey, payload: &Value) -> Result<Vec<HotStock>> {
    parser_for(key)?(payload)
}
