//! Multi-platform A-share hot stock ranking SDK.
//!
//! The crate aggregates eight public A-share popularity rankings into one
//! consensus list. A stock qualifies when at least three platforms list it,
//! and candidates are ordered by the mean of the ranks it holds, ties broken
//! by the number of platforms listing it.
//!
pub mod client;
pub mod config;
pub mod error;
pub mod fetch;
pub mod models;
pub mod parsers;
pub mod ranking;

pub use client::{
    DEFAULT_MAX_WORKERS, HotRankClient, HotRankClientBuilder, check, now_cst, platform_top,
    snapshot,
};
pub use config::{
    CONFIG_FILENAME, DEFAULT_AGGREGATOR_PAGE, DEFAULT_URLS, EM_REQUEST_BODY, PLATFORMS,
    PlatformMeta, SourcesConfig, load_sources_config, platform_meta,
};
pub use error::{Error, Result};
pub use fetch::{DEFAULT_TIMEOUT, HttpTransport, Transport, decode_payload};
pub use models::{
    AggregateStock, HealthReport, HotRankSnapshot, HotStock, PlatformKey, PlatformResult,
    PlatformStatus,
};
pub use parsers::{extract_code, parse_platform, parser_for};
pub use ranking::{ALGORITHM, DEFAULT_MIN_PLATFORMS, aggregate, fill_names};

/// Crate version reported by the CLI and by `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
