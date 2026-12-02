//! High level client orchestrating fetch, parse, rank and self-check.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use chrono::{DateTime, FixedOffset};

use crate::config::{SourcesConfig, load_sources_config, platform_meta};
use crate::error::{Error, Result};
use crate::fetch::{DEFAULT_TIMEOUT, HttpTransport, Transport, shared_transport};
use crate::models::{
    HealthReport, HotRankSnapshot, HotStock, PlatformKey, PlatformResult, PlatformStatus,
};
use crate::parsers::parser_for;
use crate::ranking::{ALGORITHM, aggregate, fill_names};

/// Maximum number of parallel platform requests by default.
pub const DEFAULT_MAX_WORKERS: usize = 8;

/// Fixed offset of China Standard Time, UTC+8.
const CST_OFFSET_SECONDS: i32 = 8 * 60 * 60;

/// Return the current time in China Standard Time.
///
/// # Returns
///
/// Timezone-aware timestamp fixed to UTC+8.
pub fn now_cst() -> DateTime<FixedOffset> {
    let offset = FixedOffset::east_opt(CST_OFFSET_SECONDS).expect("UTC+8 is a valid fixed offset");
    chrono::Utc::now().with_timezone(&offset)
}

/// Fetch and aggregate A-share hot stock rankings.
pub struct HotRankClient {
    config: SourcesConfig,
    transport: Arc<dyn Transport>,
    timeout: f64,
    max_workers: usize,
}

impl std::fmt::Debug for HotRankClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HotRankClient")
            .field("config", &self.config)
            .field("timeout", &self.timeout)
            .field("max_workers", &self.max_workers)
            .finish_non_exhaustive()
    }
}

impl HotRankClient {
    /// Initialise the client with built-in defaults and an HTTP transport.
    ///
    /// # Returns
    ///
    /// Client ready to fetch every platform.
    pub fn new() -> Self {
        Self::builder().build()
    }

    /// Start building a client with custom settings.
    ///
    /// # Returns
    ///
    /// Builder defaulting to `sources.json` discovery, an HTTP transport,
    /// [`DEFAULT_TIMEOUT`] and [`DEFAULT_MAX_WORKERS`].
    pub fn builder() -> HotRankClientBuilder {
        HotRankClientBuilder::default()
    }

    /// Return the active data source configuration.
    ///
    /// # Returns
    ///
    /// Resolved configuration used by this client.
    pub fn config(&self) -> &SourcesConfig {
        &self.config
    }

    /// Return the configured per-request timeout in seconds.
    ///
    /// # Returns
    ///
    /// Timeout applied to every platform request.
    pub fn timeout(&self) -> f64 {
        self.timeout
    }

    /// Return the maximum number of parallel platform requests.
    ///
    /// # Returns
    ///
    /// Worker count used when fetching.
    pub fn max_workers(&self) -> usize {
        self.max_workers
    }

    /// Fetch and parse one platform.
    ///
    /// Disabled platforms short circuit to [`PlatformStatus::Disabled`], while
    /// transport and parser failures are captured as [`PlatformStatus::Fail`]
    /// with the reason recorded on the result, so one broken source never
    /// aborts the whole snapshot.
    ///
    /// # Arguments
    ///
    /// * `key` - Platform key to fetch.
    ///
    /// # Returns
    ///
    /// Parsed platform result.
    pub fn fetch_one(&self, key: PlatformKey) -> PlatformResult {
        let meta = platform_meta(key);
        if !self.config.is_enabled(key) {
            return PlatformResult::empty(key, meta.label, meta.depth, PlatformStatus::Disabled);
        }

        let url = match self.config.url_for(key) {
            Ok(url) => url,
            Err(error) => {
                return PlatformResult {
                    error: Some(error.to_string()),
                    ..PlatformResult::empty(key, meta.label, meta.depth, PlatformStatus::Fail)
                };
            }
        };

        let payload = match self.transport.fetch(key, url, self.timeout) {
            Ok(payload) => payload,
            Err(error) => {
                eprintln!("ERROR ashare_hots.client: 平台 {key} 取数失败：{error}");
                return PlatformResult {
                    error: Some(error.to_string()),
                    ..PlatformResult::empty(key, meta.label, meta.depth, PlatformStatus::Fail)
                };
            }
        };

        let stocks = match parser_for(key).and_then(|parser| parser(&payload)) {
            Ok(stocks) => stocks,
            Err(error) => {
                eprintln!("ERROR ashare_hots.client: 平台 {key} 解析失败：{error}");
                return PlatformResult {
                    error: Some(error.to_string()),
                    ..PlatformResult::empty(key, meta.label, meta.depth, PlatformStatus::Fail)
                };
            }
        };

        let status = if stocks.is_empty() {
            PlatformStatus::Empty
        } else {
            PlatformStatus::Ok
        };
        PlatformResult {
            stocks,
            ..PlatformResult::empty(key, meta.label, meta.depth, status)
        }
    }

    /// Fetch and parse the requested platforms in parallel.
    ///
    /// # Arguments
    ///
    /// * `keys` - Platform keys to fetch; every platform when omitted.
    ///
    /// # Returns
    ///
    /// Parsed results keyed by platform, in platform order.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownPlatform`] when `keys` contains an unsupported
    /// platform key.
    pub fn fetch(
        &self,
        keys: Option<&[PlatformKey]>,
    ) -> Result<BTreeMap<PlatformKey, PlatformResult>> {
        let selected: Vec<PlatformKey> = match keys {
            Some(keys) => keys.to_vec(),
            None => PlatformKey::ALL.to_vec(),
        };

        // Threads are spawned explicitly instead of using a rayon scope so the
        // worker cap stays exactly `max_workers`, mirroring the upstream pool.
        let workers = self.max_workers.min(selected.len()).max(1);
        let mut results: Vec<PlatformResult> = Vec::with_capacity(selected.len());
        let selected = Arc::new(selected);
        let mut handles = Vec::with_capacity(workers);

        for worker in 0..workers {
            let client = Arc::new(self.clone_shared());
            let queue = Arc::clone(&selected);
            handles.push(thread::spawn(move || {
                let mut produced = Vec::new();
                for position in (worker..queue.len()).step_by(workers) {
                    produced.push((position, client.fetch_one(queue[position])));
                }
                produced
            }));
        }

        for handle in handles {
            let produced = handle
                .join()
                .map_err(|_| Error::Transport("并发取数线程异常退出".to_owned()))?;
            results.extend(produced.into_iter().map(|(_, result)| result));
        }

        Ok(results
            .into_iter()
            .map(|result| (result.key, result))
            .collect())
    }

    /// Fetch every platform and build an aggregated ranking snapshot.
    ///
    /// # Arguments
    ///
    /// * `top_n` - Size of the aggregated top list.
    /// * `min_platforms` - Minimum platform count for a stock to qualify.
    /// * `keys` - Platform keys to fetch; every platform when omitted.
    ///
    /// # Returns
    ///
    /// Snapshot with per-platform results, aggregated top list and the list of
    /// usable platforms.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] when `top_n` or `min_platforms` is
    /// not positive and [`Error::UnknownPlatform`] for unsupported keys.
    pub fn snapshot(
        &self,
        top_n: usize,
        min_platforms: usize,
        keys: Option<&[PlatformKey]>,
    ) -> Result<HotRankSnapshot> {
        let results = self.fetch(keys)?;

        let stocks: BTreeMap<PlatformKey, Vec<HotStock>> = results
            .iter()
            .map(|(key, result)| (*key, result.stocks.clone()))
            .collect();
        let named = fill_names(&stocks);
        let results: BTreeMap<PlatformKey, PlatformResult> = results
            .into_iter()
            .map(|(key, result)| {
                let stocks = named.get(&key).cloned().unwrap_or_default();
                (key, PlatformResult { stocks, ..result })
            })
            .collect();

        let top = aggregate(&named, top_n, min_platforms)?;
        let ok_platforms: Vec<PlatformKey> = PlatformKey::ALL
            .into_iter()
            .filter(|key| {
                results
                    .get(key)
                    .is_some_and(|result| result.status == PlatformStatus::Ok)
            })
            .collect();

        Ok(HotRankSnapshot {
            snapshot_time: now_cst(),
            algorithm: ALGORITHM.to_owned(),
            min_platforms,
            top_n,
            config_source: self.config.source.clone(),
            results,
            ok_platforms,
            top,
        })
    }

    /// Fetch a single platform and return its leading `n` stocks.
    ///
    /// # Arguments
    ///
    /// * `key` - Platform key.
    /// * `n` - Number of entries to return.
    ///
    /// # Returns
    ///
    /// Leading slice of that platform ranking, empty when unavailable.
    pub fn platform_top(&self, key: PlatformKey, n: usize) -> Vec<HotStock> {
        self.fetch_one(key).top(n).to_vec()
    }

    /// Probe every enabled platform and the fallback aggregation page.
    ///
    /// # Returns
    ///
    /// Health report whose [`HealthReport::healthy`] flag is `true` only when
    /// every enabled platform returns rows and the page is reachable.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownPlatform`] when the configuration misses a
    /// platform endpoint.
    pub fn check(&self) -> Result<HealthReport> {
        let platforms = self.fetch(None)?;
        let (aggregator_ok, aggregator_error) = self.probe_page(&self.config.aggregator_page);
        Ok(HealthReport {
            config_source: self.config.source.clone(),
            platforms,
            aggregator_page: self.config.aggregator_page.clone(),
            aggregator_ok,
            aggregator_error,
        })
    }

    /// Probe the fallback aggregation page, converting failures into a tuple.
    fn probe_page(&self, url: &str) -> (bool, Option<String>) {
        match self.transport.probe(url, self.timeout) {
            Ok(()) => (true, None),
            Err(error) => {
                eprintln!("ERROR ashare_hots.client: 聚合页探活失败：{error}");
                (false, Some(error.to_string()))
            }
        }
    }

    /// Release resources held by the transport.
    pub fn close(&self) {
        self.transport.close();
    }

    /// Build a shallow clone sharing the transport handle across threads.
    fn clone_shared(&self) -> Self {
        Self {
            config: self.config.clone(),
            transport: Arc::clone(&self.transport),
            timeout: self.timeout,
            max_workers: self.max_workers,
        }
    }
}

impl Default for HotRankClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Builder collecting the [`HotRankClient`] construction settings.
#[derive(Default)]
pub struct HotRankClientBuilder {
    config: Option<SourcesConfig>,
    transport: Option<Arc<dyn Transport>>,
    http_transport: Option<HttpTransport>,
    timeout: Option<f64>,
    max_workers: Option<usize>,
}

impl std::fmt::Debug for HotRankClientBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HotRankClientBuilder")
            .field("config", &self.config)
            .field("http_transport", &self.http_transport)
            .field("timeout", &self.timeout)
            .field("max_workers", &self.max_workers)
            .finish_non_exhaustive()
    }
}

impl HotRankClientBuilder {
    /// Set the data source configuration.
    ///
    /// # Arguments
    ///
    /// * `config` - Resolved configuration.
    ///
    /// # Returns
    ///
    /// This builder.
    pub fn config(mut self, config: SourcesConfig) -> Self {
        self.config = Some(config);
        self
    }

    /// Set the data source configuration from a `sources.json` path.
    ///
    /// # Arguments
    ///
    /// * `path` - Optional explicit path; [`None`] triggers discovery.
    ///
    /// # Returns
    ///
    /// This builder.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ConfigNotFound`] when an explicit path is missing and
    /// the other configuration errors of [`load_sources_config`].
    pub fn config_path(mut self, path: Option<&Path>) -> Result<Self> {
        self.config = Some(load_sources_config(path)?);
        Ok(self)
    }

    /// Set a custom transport, primarily for offline tests.
    ///
    /// # Arguments
    ///
    /// * `transport` - Transport implementation.
    ///
    /// # Returns
    ///
    /// This builder.
    pub fn transport(mut self, transport: Arc<dyn Transport>) -> Self {
        self.transport = Some(transport);
        self
    }

    /// Set a pre-configured HTTP transport.
    ///
    /// # Arguments
    ///
    /// * `transport` - HTTP transport sharing its connection pool.
    ///
    /// # Returns
    ///
    /// This builder.
    pub fn http_transport(mut self, transport: HttpTransport) -> Self {
        self.http_transport = Some(transport);
        self
    }

    /// Set the per-request timeout in seconds.
    ///
    /// # Arguments
    ///
    /// * `timeout` - Timeout in seconds.
    ///
    /// # Returns
    ///
    /// This builder.
    pub fn timeout(mut self, timeout: f64) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Set the maximum number of parallel platform requests.
    ///
    /// # Arguments
    ///
    /// * `max_workers` - Worker count, clamped to at least 1.
    ///
    /// # Returns
    ///
    /// This builder.
    pub fn max_workers(mut self, max_workers: usize) -> Self {
        self.max_workers = Some(max_workers);
        self
    }

    /// Finalise the client.
    ///
    /// # Returns
    ///
    /// Configured client; a missing configuration falls back to
    /// [`load_sources_config`] discovery and a missing transport to an
    /// [`HttpTransport`].
    pub fn build(self) -> HotRankClient {
        let config = self.config.unwrap_or_else(|| {
            load_sources_config(None).unwrap_or_else(|error| {
                eprintln!("WARN 读取默认配置失败，回退到内置默认值：{error}");
                SourcesConfig::default()
            })
        });
        let transport = self.transport.unwrap_or_else(|| match self.http_transport {
            Some(http) => Arc::new(http),
            None => shared_transport(None),
        });
        HotRankClient {
            config,
            transport,
            timeout: self.timeout.unwrap_or(DEFAULT_TIMEOUT),
            max_workers: self.max_workers.unwrap_or(DEFAULT_MAX_WORKERS).max(1),
        }
    }
}

/// Return one aggregated snapshot using default settings.
///
/// # Arguments
///
/// * `top_n` - Size of the aggregated top list.
/// * `min_platforms` - Minimum platform count for a stock to qualify.
/// * `config_path` - Optional path to `sources.json`.
///
/// # Returns
///
/// Aggregated ranking snapshot.
///
/// # Errors
///
/// Propagates configuration, argument and fetch errors.
pub fn snapshot(
    top_n: usize,
    min_platforms: usize,
    config_path: Option<&Path>,
) -> Result<HotRankSnapshot> {
    let config = load_sources_config(config_path)?;
    let client = HotRankClient::builder().config(config).build();
    client.snapshot(top_n, min_platforms, None)
}

/// Run the data source self-check using default settings.
///
/// # Arguments
///
/// * `config_path` - Optional path to `sources.json`.
///
/// # Returns
///
/// Health report for every configured source.
///
/// # Errors
///
/// Propagates configuration and fetch errors.
pub fn check(config_path: Option<&Path>) -> Result<HealthReport> {
    let config = load_sources_config(config_path)?;
    let client = HotRankClient::builder().config(config).build();
    client.check()
}

/// Return one platform top list using default settings.
///
/// # Arguments
///
/// * `key` - Platform key.
/// * `n` - Number of entries to return.
/// * `config_path` - Optional path to `sources.json`.
///
/// # Returns
///
/// Leading slice of the requested platform ranking.
///
/// # Errors
///
/// Propagates configuration errors.
pub fn platform_top(
    key: PlatformKey,
    n: usize,
    config_path: Option<&Path>,
) -> Result<Vec<HotStock>> {
    let config = load_sources_config(config_path)?;
    let client = HotRankClient::builder().config(config).build();
    Ok(client.platform_top(key, n))
}
