//! Consensus ranking across platform hot lists.
//!
//! The score of a stock is the arithmetic mean of the ranks it holds on the
//! platforms that listed it, so a lower score is hotter. Ties are resolved by
//! preferring the stock listed on more platforms.

use std::collections::BTreeMap;

use crate::config::{PLATFORMS, platform_meta};
use crate::error::{Error, Result};
use crate::models::{AggregateStock, HotStock, PlatformKey};

/// Description of the consensus algorithm, surfaced in snapshots and payloads.
pub const ALGORITHM: &str = "avg-rank (mean of present platform ranks; more platforms first)";

/// Default minimum platform count for a stock to qualify.
pub const DEFAULT_MIN_PLATFORMS: usize = 3;

/// Detail fields merged across platforms, in upstream merge order.
const DETAIL_FIELDS: [&str; 6] = ["name", "price", "pct", "concepts", "reason", "board"];

/// Details collected for one stock code across platforms.
#[derive(Debug, Clone, Default, PartialEq)]
struct Details {
    name: Option<String>,
    price: Option<f64>,
    pct: Option<f64>,
    concepts: Vec<String>,
    reason: Option<String>,
    board: Option<String>,
}

impl Details {
    /// Return whether the field named `field` already holds a truthy value.
    fn is_filled(&self, field: &str) -> bool {
        match field {
            "name" => self.name.is_some(),
            "price" => self.price.is_some_and(|value| value != 0.0),
            "pct" => self.pct.is_some_and(|value| value != 0.0),
            "concepts" => !self.concepts.is_empty(),
            "reason" => self.reason.is_some(),
            "board" => self.board.is_some(),
            _ => false,
        }
    }

    /// Copy the truthy fields of `stock` into the gaps of this entry.
    fn absorb(&mut self, stock: &HotStock) {
        for field in DETAIL_FIELDS {
            if self.is_filled(field) {
                continue;
            }
            match field {
                "name" => self.name.clone_from(&stock.name),
                "price" => {
                    if stock.price.is_some_and(|value| value != 0.0) {
                        self.price = stock.price;
                    }
                }
                "pct" => {
                    if stock.pct.is_some_and(|value| value != 0.0) {
                        self.pct = stock.pct;
                    }
                }
                "concepts" => {
                    if !stock.concepts.is_empty() {
                        self.concepts.clone_from(&stock.concepts);
                    }
                }
                "reason" => self.reason.clone_from(&stock.reason),
                "board" => self.board.clone_from(&stock.board),
                _ => {}
            }
        }
    }
}

/// Collect per-stock platform ranks, honouring each platform depth.
///
/// Rows whose rank exceeds the platform depth are dropped, matching the
/// upstream guard against stale or padded payloads.
///
/// # Arguments
///
/// * `results` - Parsed stocks per platform key.
///
/// # Returns
///
/// Mapping of stock code to its rank on every platform that listed it.
pub fn build_rank_index(
    results: &BTreeMap<PlatformKey, Vec<HotStock>>,
) -> BTreeMap<String, BTreeMap<PlatformKey, usize>> {
    let mut index: BTreeMap<String, BTreeMap<PlatformKey, usize>> = BTreeMap::new();
    for key in PlatformKey::ALL {
        let depth = platform_meta(key).depth;
        let Some(stocks) = results.get(&key) else {
            continue;
        };
        for stock in stocks {
            if stock.code.is_empty() || stock.rank > depth {
                continue;
            }
            index
                .entry(stock.code.clone())
                .or_default()
                .insert(key, stock.rank);
        }
    }
    index
}

/// Merge the detail fields of one code across platforms.
///
/// The first platform in canonical order that supplies a truthy value wins,
/// which keeps the output deterministic regardless of fetch completion order.
fn merge_details(results: &BTreeMap<PlatformKey, Vec<HotStock>>) -> BTreeMap<String, Details> {
    let mut details: BTreeMap<String, Details> = BTreeMap::new();
    for key in PlatformKey::ALL {
        let Some(stocks) = results.get(&key) else {
            continue;
        };
        for stock in stocks {
            if stock.code.is_empty() {
                continue;
            }
            details.entry(stock.code.clone()).or_default().absorb(stock);
        }
    }
    details
}

/// Backfill missing stock names using names seen on other platforms.
///
/// # Arguments
///
/// * `results` - Parsed stocks per platform key.
///
/// # Returns
///
/// Copy of the results where entries without a name inherit one from any
/// platform that resolved the same code.
pub fn fill_names(
    results: &BTreeMap<PlatformKey, Vec<HotStock>>,
) -> BTreeMap<PlatformKey, Vec<HotStock>> {
    let names: BTreeMap<String, String> = merge_details(results)
        .into_iter()
        .filter_map(|(code, details)| details.name.map(|name| (code, name)))
        .collect();

    results
        .iter()
        .map(|(key, stocks)| {
            let filled = stocks
                .iter()
                .map(|stock| {
                    if stock.name.is_some() {
                        return stock.clone();
                    }
                    match names.get(&stock.code) {
                        Some(name) => HotStock {
                            name: Some(name.clone()),
                            ..stock.clone()
                        },
                        None => stock.clone(),
                    }
                })
                .collect();
            (*key, filled)
        })
        .collect()
}

/// Return the Chinese labels of the platforms holding the best rank.
fn best_platforms(ranks: &BTreeMap<PlatformKey, Option<usize>>) -> Vec<String> {
    let Some(best) = ranks.values().flatten().min() else {
        return Vec::new();
    };
    ranks
        .iter()
        .filter(|(_, rank)| **rank == Some(*best))
        .map(|(key, _)| platform_meta(*key).label.to_owned())
        .collect()
}

/// Round a value to two decimals using Python's round-half-to-even rule.
///
/// Rust's [`f64::round`] rounds ties away from zero, while Python's `round`
/// rounds ties to even. Formatting with two decimals performs the exact
/// decimal conversion and ties to even, so parsing the result reproduces the
/// upstream value.
///
/// # Arguments
///
/// * `value` - Value to round.
///
/// # Returns
///
/// Value rounded to two decimal places.
fn round2(value: f64) -> f64 {
    format!("{value:.2}").parse::<f64>().unwrap_or(value)
}

/// Rank stocks by consensus across platforms.
///
/// A stock qualifies when it appears on at least `min_platforms` platforms.
/// Its score is the mean of those ranks, so lower is hotter; ties are broken
/// by the number of platforms listing it, then by stock code.
///
/// # Arguments
///
/// * `results` - Parsed stocks per platform key.
/// * `top_n` - Maximum number of aggregated stocks to return.
/// * `min_platforms` - Minimum number of platforms a stock must appear on.
///
/// # Returns
///
/// Aggregated stocks sorted from hottest to coldest, ranked from 1.
///
/// # Errors
///
/// Returns [`Error::InvalidArgument`] when `top_n` or `min_platforms` is not
/// a positive integer.
pub fn aggregate(
    results: &BTreeMap<PlatformKey, Vec<HotStock>>,
    top_n: usize,
    min_platforms: usize,
) -> Result<Vec<AggregateStock>> {
    if top_n < 1 {
        return Err(Error::InvalidArgument("top_n 必须为正整数".to_owned()));
    }
    if min_platforms < 1 {
        return Err(Error::InvalidArgument(
            "min_platforms 必须为正整数".to_owned(),
        ));
    }

    let index = build_rank_index(results);
    let details = merge_details(results);

    let mut candidates: Vec<(f64, usize, &str)> = index
        .iter()
        .filter(|(_, ranks)| ranks.len() >= min_platforms)
        .map(|(code, ranks)| {
            let sum: usize = ranks.values().sum();
            (sum as f64 / ranks.len() as f64, ranks.len(), code.as_str())
        })
        .collect();

    candidates.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| left.2.cmp(right.2))
    });
    candidates.truncate(top_n);

    let mut aggregated = Vec::with_capacity(candidates.len());
    for (position, (avg, count, code)) in candidates.into_iter().enumerate() {
        let code_ranks = index
            .get(code)
            .expect("candidates are drawn from the rank index");
        let ranks: BTreeMap<PlatformKey, Option<usize>> = PlatformKey::ALL
            .into_iter()
            .map(|key| (key, code_ranks.get(&key).copied()))
            .collect();
        let detail = details.get(code).cloned().unwrap_or_default();
        aggregated.push(AggregateStock {
            rank: position + 1,
            code: code.to_owned(),
            name: detail.name,
            avg_rank: round2(avg),
            platform_count: count,
            best_platforms: best_platforms(&ranks),
            price: detail.price,
            pct: detail.pct,
            concepts: detail.concepts,
            reason: detail.reason,
            board: detail.board,
            ranks,
        });
    }
    Ok(aggregated)
}

/// Number of platforms defined by the crate, exposed for validation helpers.
pub const PLATFORM_COUNT: usize = PLATFORMS.len();
