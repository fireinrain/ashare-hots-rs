//! Data models describing hot stock rankings and snapshots.
//!
//! The structs mirror the frozen Pydantic models of the upstream Python
//! package one to one, including the JSON payload contract produced by
//! [`HotRankSnapshot::to_payload`].

use std::collections::BTreeMap;
use std::fmt;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Platform keys supported by the aggregator.
///
/// The declaration order is the platform order used by every ordering
/// sensitive API (results, payloads and the CLI), matching the upstream
/// `ORDER` constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformKey {
    /// Eastmoney (`em`).
    Em,
    /// Tonghuashun (`ths`).
    Ths,
    /// Kaipanla (`kpl`).
    Kpl,
    /// Tongdaxin (`tdx`).
    Tdx,
    /// Xueqiu (`xq`).
    Xq,
    /// Cailianshe (`cls`).
    Cls,
    /// Taoguba (`tgb`).
    Tgb,
    /// Dazhihui (`dzh`).
    Dzh,
}

impl PlatformKey {
    /// Every platform key in canonical order.
    pub const ALL: [Self; 8] = [
        Self::Em,
        Self::Ths,
        Self::Kpl,
        Self::Tdx,
        Self::Xq,
        Self::Cls,
        Self::Tgb,
        Self::Dzh,
    ];

    /// Return the short platform key such as `em`.
    ///
    /// # Returns
    ///
    /// The identifier used by configuration files and JSON payloads.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Em => "em",
            Self::Ths => "ths",
            Self::Kpl => "kpl",
            Self::Tdx => "tdx",
            Self::Xq => "xq",
            Self::Cls => "cls",
            Self::Tgb => "tgb",
            Self::Dzh => "dzh",
        }
    }

    /// Resolve a platform key from its short identifier.
    ///
    /// # Arguments
    ///
    /// * `value` - Short identifier such as `em`.
    ///
    /// # Returns
    ///
    /// The matching key, or [`None`] when the identifier is unknown.
    pub fn from_key(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.as_str() == value)
    }
}

impl fmt::Display for PlatformKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Fetch outcome of a single platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformStatus {
    /// Payload fetched and parsed into at least one row.
    Ok,
    /// Platform disabled through configuration and never requested.
    Disabled,
    /// Payload fetched but the parser produced no rows.
    Empty,
    /// Request or parsing failed.
    Fail,
}

impl PlatformStatus {
    /// Return the status string used by the JSON payload contract.
    ///
    /// # Returns
    ///
    /// `ok`, `disabled` or `empty`; failure results append the reason through
    /// [`PlatformResult::status_text`].
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Disabled => "disabled",
            Self::Empty => "empty",
            Self::Fail => "fail",
        }
    }
}

impl fmt::Display for PlatformStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One stock entry taken from a platform ranking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HotStock {
    /// Position inside the platform ranking, 1 is the hottest.
    pub rank: usize,
    /// Six-digit A-share code without exchange prefix.
    pub code: String,
    /// Stock name when the platform exposes it.
    pub name: Option<String>,
    /// Latest price when the platform payload carries it.
    pub price: Option<f64>,
    /// Change percentage when the platform payload carries it.
    pub pct: Option<f64>,
    /// Platform-native popularity score, unit differs per platform.
    pub heat: Option<f64>,
    /// Concept or sector tags attached to the stock.
    pub concepts: Vec<String>,
    /// Short reason or analysis note from the platform.
    pub reason: Option<String>,
    /// Consecutive limit-up description such as `5连板`.
    pub board: Option<String>,
}

impl HotStock {
    /// Build a minimal stock entry carrying only rank and code.
    ///
    /// # Arguments
    ///
    /// * `rank` - Position inside the platform ranking.
    /// * `code` - Six-digit A-share code.
    ///
    /// # Returns
    ///
    /// A stock whose optional fields are all empty.
    pub fn new(rank: usize, code: impl Into<String>) -> Self {
        Self {
            rank,
            code: code.into(),
            name: None,
            price: None,
            pct: None,
            heat: None,
            concepts: Vec::new(),
            reason: None,
            board: None,
        }
    }
}

/// Parsed ranking of one platform together with its fetch status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlatformResult {
    /// Platform identifier.
    pub key: PlatformKey,
    /// Chinese display name.
    pub label: String,
    /// Number of rows the endpoint is expected to return.
    pub depth: usize,
    /// Fetch outcome.
    pub status: PlatformStatus,
    /// Failure reason, only set when `status` is [`PlatformStatus::Fail`].
    pub error: Option<String>,
    /// Parsed ranking rows.
    pub stocks: Vec<HotStock>,
}

impl PlatformResult {
    /// Build a result without rows, used for disabled or failed platforms.
    ///
    /// # Arguments
    ///
    /// * `key` - Platform identifier.
    /// * `label` - Chinese display name.
    /// * `depth` - Expected row count.
    /// * `status` - Fetch outcome.
    ///
    /// # Returns
    ///
    /// A result carrying an empty stock list.
    pub fn empty(
        key: PlatformKey,
        label: impl Into<String>,
        depth: usize,
        status: PlatformStatus,
    ) -> Self {
        Self {
            key,
            label: label.into(),
            depth,
            status,
            error: None,
            stocks: Vec::new(),
        }
    }

    /// Return the status string used by the JSON payload contract.
    ///
    /// # Returns
    ///
    /// `ok`, `disabled`, `empty` or `fail: <reason>`.
    pub fn status_text(&self) -> String {
        match (self.status, self.error.as_deref()) {
            (PlatformStatus::Fail, Some(reason)) => format!("fail: {reason}"),
            _ => self.status.as_str().to_owned(),
        }
    }

    /// Return the leading `n` stocks of this platform ranking.
    ///
    /// # Arguments
    ///
    /// * `n` - Number of entries to keep.
    ///
    /// # Returns
    ///
    /// Leading slice of the platform ranking; shorter than `n` when the
    /// ranking itself is shorter.
    pub fn top(&self, n: usize) -> &[HotStock] {
        &self.stocks[..n.min(self.stocks.len())]
    }
}

/// A stock ranked by the multi-platform consensus score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AggregateStock {
    /// Consensus rank, 1 is the hottest.
    pub rank: usize,
    /// Six-digit A-share code.
    pub code: String,
    /// Stock name resolved from any platform.
    pub name: Option<String>,
    /// Mean of the ranks on every platform that listed the stock.
    pub avg_rank: f64,
    /// Number of platforms listing the stock.
    pub platform_count: usize,
    /// Rank per platform; [`None`] when the platform did not list the stock.
    pub ranks: BTreeMap<PlatformKey, Option<usize>>,
    /// Chinese labels of the platforms holding the best rank.
    pub best_platforms: Vec<String>,
    /// Latest price resolved from any platform.
    pub price: Option<f64>,
    /// Change percentage resolved from any platform.
    pub pct: Option<f64>,
    /// Concept tags resolved from any platform.
    pub concepts: Vec<String>,
    /// Reason resolved from any platform.
    pub reason: Option<String>,
    /// Consecutive limit-up description resolved from any platform.
    pub board: Option<String>,
}

/// Immutable snapshot of one multi-platform hot-ranking fetch.
#[derive(Debug, Clone, PartialEq)]
pub struct HotRankSnapshot {
    /// Snapshot time in China Standard Time.
    pub snapshot_time: DateTime<FixedOffset>,
    /// Description of the consensus algorithm in use.
    pub algorithm: String,
    /// Minimum platform count required by the aggregation.
    pub min_platforms: usize,
    /// Size of the aggregated top list.
    pub top_n: usize,
    /// Human readable origin of the active configuration.
    pub config_source: String,
    /// Per-platform results in platform order.
    pub results: BTreeMap<PlatformKey, PlatformResult>,
    /// Platforms that answered with rows.
    pub ok_platforms: Vec<PlatformKey>,
    /// Aggregated top list.
    pub top: Vec<AggregateStock>,
}

impl HotRankSnapshot {
    /// Return platforms that are disabled, empty or failed.
    ///
    /// # Returns
    ///
    /// Non-ok platform results in platform order.
    pub fn unavailable(&self) -> Vec<&PlatformResult> {
        self.results
            .values()
            .filter(|result| result.status != PlatformStatus::Ok)
            .collect()
    }

    /// Return the leading `n` stocks of one platform.
    ///
    /// # Arguments
    ///
    /// * `key` - Platform key such as [`PlatformKey::Em`].
    /// * `n` - Number of entries to keep.
    ///
    /// # Returns
    ///
    /// Leading slice of the requested platform ranking, empty when the
    /// platform is not part of this snapshot.
    pub fn platform_top(&self, key: PlatformKey, n: usize) -> &[HotStock] {
        self.results.get(&key).map_or(&[], |result| result.top(n))
    }

    /// Build a JSON payload compatible with the stock-hots contract.
    ///
    /// # Returns
    ///
    /// JSON object with snapshot time, per-platform status, the aggregated
    /// top list and every platform top list.
    pub fn to_payload(&self) -> Value {
        let mut payload = Map::new();
        payload.insert("source".to_owned(), Value::from("ashare-hots-sdk"));
        payload.insert("config".to_owned(), Value::from(self.config_source.clone()));
        payload.insert(
            "snapshot_time".to_owned(),
            Value::from(self.snapshot_time_text()),
        );
        payload.insert("algorithm".to_owned(), Value::from(self.algorithm.clone()));
        payload.insert("min_platforms".to_owned(), Value::from(self.min_platforms));
        payload.insert(
            "depths".to_owned(),
            Value::Object(
                self.results
                    .values()
                    .map(|result| (result.key.to_string(), Value::from(result.depth)))
                    .collect(),
            ),
        );
        payload.insert(
            "platform_status".to_owned(),
            Value::Object(
                self.results
                    .values()
                    .map(|result| (result.key.to_string(), Value::from(result.status_text())))
                    .collect(),
            ),
        );
        payload.insert(
            "ok_platforms".to_owned(),
            Value::Array(
                self.ok_platforms
                    .iter()
                    .map(|key| Value::from(key.to_string()))
                    .collect(),
            ),
        );
        payload.insert(
            format!("top{}", self.top_n),
            Value::Array(self.top.iter().map(aggregate_value).collect()),
        );
        payload.insert(
            "platform_top".to_owned(),
            Value::Object(
                self.results
                    .values()
                    .map(|result| {
                        let mut entry = Map::new();
                        entry.insert("label".to_owned(), Value::from(result.label.clone()));
                        entry.insert(
                            "top".to_owned(),
                            Value::Array(
                                result
                                    .top(self.top_n)
                                    .iter()
                                    .map(|stock| {
                                        let mut row = Map::new();
                                        row.insert("rank".to_owned(), Value::from(stock.rank));
                                        row.insert(
                                            "code".to_owned(),
                                            Value::from(stock.code.clone()),
                                        );
                                        row.insert(
                                            "name".to_owned(),
                                            option_value(stock.name.as_deref()),
                                        );
                                        Value::Object(row)
                                    })
                                    .collect(),
                            ),
                        );
                        (result.key.to_string(), Value::Object(entry))
                    })
                    .collect(),
            ),
        );
        Value::Object(payload)
    }

    /// Render the snapshot time using the upstream `isoformat()` layout.
    ///
    /// # Returns
    ///
    /// Timestamp such as `2026-12-02T18:13:03.123456+08:00`.
    pub fn snapshot_time_text(&self) -> String {
        self.snapshot_time
            .format("%Y-%m-%dT%H:%M:%S%.6f%:z")
            .to_string()
    }
}

/// Serialise one aggregated stock using the payload field layout.
fn aggregate_value(stock: &AggregateStock) -> Value {
    let mut row = Map::new();
    row.insert("rank".to_owned(), Value::from(stock.rank));
    row.insert("code".to_owned(), Value::from(stock.code.clone()));
    row.insert("name".to_owned(), option_value(stock.name.as_deref()));
    row.insert("avg_rank".to_owned(), Value::from(stock.avg_rank));
    row.insert(
        "platform_count".to_owned(),
        Value::from(stock.platform_count),
    );
    row.insert("price".to_owned(), option_value(stock.price));
    row.insert("pct".to_owned(), option_value(stock.pct));
    row.insert(
        "platforms".to_owned(),
        Value::Object(
            stock
                .ranks
                .iter()
                .map(|(key, rank)| (key.to_string(), option_value(*rank)))
                .collect(),
        ),
    );
    row.insert(
        "best_platform".to_owned(),
        Value::Array(
            stock
                .best_platforms
                .iter()
                .map(|label| Value::from(label.clone()))
                .collect(),
        ),
    );
    row.insert(
        "concepts".to_owned(),
        Value::Array(
            stock
                .concepts
                .iter()
                .map(|tag| Value::from(tag.clone()))
                .collect(),
        ),
    );
    row.insert("reason".to_owned(), option_value(stock.reason.as_deref()));
    row.insert("board".to_owned(), option_value(stock.board.as_deref()));
    Value::Object(row)
}

/// Convert an optional value into a JSON value, mapping `None` to `null`.
fn option_value<T: Into<Value>>(value: Option<T>) -> Value {
    value.map_or(Value::Null, Into::into)
}

/// Result of the data source self-check.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthReport {
    /// Human readable origin of the active configuration.
    pub config_source: String,
    /// Per-platform probe results in platform order.
    pub platforms: BTreeMap<PlatformKey, PlatformResult>,
    /// URL of the fallback aggregation page.
    pub aggregator_page: String,
    /// Whether the aggregation page answered with HTTP 2xx.
    pub aggregator_ok: bool,
    /// Failure reason when the page probe failed.
    pub aggregator_error: Option<String>,
}

impl HealthReport {
    /// Return whether every enabled platform and the page are usable.
    ///
    /// # Returns
    ///
    /// `true` when no enabled platform failed or came back empty and the
    /// aggregation page probe succeeded.
    pub fn healthy(&self) -> bool {
        let platform_ok = self
            .platforms
            .values()
            .all(|result| matches!(result.status, PlatformStatus::Ok | PlatformStatus::Disabled));
        platform_ok && self.aggregator_ok
    }
}
