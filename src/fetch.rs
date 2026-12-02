//! HTTP transport for retrieving raw platform payloads.
//!
//! The [`Transport`] trait is the only place where network access happens, so
//! callers can swap in a fixture backed implementation for offline tests.

use std::sync::Arc;
use std::time::Duration;

use encoding_rs::{GB18030, GBK, UTF_8};
use serde_json::Value;
use ureq::Agent;

use crate::config::{EM_REQUEST_BODY, Method, platform_meta};
use crate::error::{Error, Result};
use crate::models::PlatformKey;

/// Browser-like user agent sent with every request.
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";

/// Default per-request timeout in seconds.
pub const DEFAULT_TIMEOUT: f64 = 20.0;

/// Value of the `Accept` header sent with every request.
pub const ACCEPT: &str = "application/json, text/plain, */*";

/// Upper bound applied when reading a response body.
const BODY_LIMIT: u64 = 64 * 1024 * 1024;

/// Interface for retrieving platform payloads and probing pages.
pub trait Transport: Send + Sync {
    /// Fetch and decode a platform payload.
    ///
    /// # Arguments
    ///
    /// * `key` - Platform key selecting request specifics.
    /// * `url` - Endpoint URL.
    /// * `timeout` - Request timeout in seconds.
    ///
    /// # Returns
    ///
    /// Decoded JSON payload.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Transport`] when the request fails or the body cannot
    /// be decoded as JSON.
    fn fetch(&self, key: PlatformKey, url: &str, timeout: f64) -> Result<Value>;

    /// Check that a page answers with a success status.
    ///
    /// # Arguments
    ///
    /// * `url` - Page URL.
    /// * `timeout` - Request timeout in seconds.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Transport`] when the page cannot be reached or answers
    /// with a non success status.
    fn probe(&self, url: &str, timeout: f64) -> Result<()>;

    /// Release resources held by the transport.
    fn close(&self);
}

/// Decode raw response bytes into JSON.
///
/// The encodings are tried in the same order as upstream: UTF-8 first, then
/// GBK and finally GB18030. A leading byte order mark is stripped before the
/// JSON parse is attempted.
///
/// # Arguments
///
/// * `raw` - Response body.
///
/// # Returns
///
/// Decoded JSON value.
///
/// # Errors
///
/// Returns [`Error::InvalidJson`] when no encoding yields valid JSON.
pub fn decode_payload(raw: &[u8]) -> Result<Value> {
    for encoding in [UTF_8, GBK, GB18030] {
        let Some(decoded) = encoding.decode_without_bom_handling_and_without_replacement(raw)
        else {
            continue;
        };
        let text = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            return Ok(value);
        }
    }
    Err(Error::InvalidJson)
}

/// Retrieve platform payloads over HTTP using a shared agent.
#[derive(Debug, Clone)]
pub struct HttpTransport {
    agent: Agent,
}

impl HttpTransport {
    /// Build a transport with browser-like default headers.
    ///
    /// # Returns
    ///
    /// Transport owning its own connection pool.
    pub fn new() -> Self {
        let agent: Agent = Agent::config_builder()
            .user_agent(USER_AGENT)
            .accept(ACCEPT)
            .http_status_as_error(true)
            .build()
            .into();
        Self { agent }
    }

    /// Build a transport around an existing agent.
    ///
    /// # Arguments
    ///
    /// * `agent` - Pre-configured agent, usually sharing a connection pool.
    ///
    /// # Returns
    ///
    /// Transport delegating to the supplied agent.
    pub fn with_agent(agent: Agent) -> Self {
        Self { agent }
    }

    /// Map a transport failure to the crate error type.
    fn map_request_error(error: ureq::Error) -> Error {
        Error::Transport(format!("请求失败：{error}"))
    }
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for HttpTransport {
    fn fetch(&self, key: PlatformKey, url: &str, timeout: f64) -> Result<Value> {
        let method = platform_meta(key).method;
        let duration = timeout_duration(timeout);
        let response = match method {
            Method::Post => self
                .agent
                .post(url)
                .header("Content-Type", "application/json")
                .config()
                .timeout_global(Some(duration))
                .build()
                .send(EM_REQUEST_BODY),
            Method::Get => self
                .agent
                .get(url)
                .config()
                .timeout_global(Some(duration))
                .build()
                .call(),
        }
        .map_err(Self::map_request_error)?;

        let mut response = response;
        let raw = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(|error| Error::Transport(format!("请求失败：{error}")))?;
        decode_payload(&raw)
    }

    fn probe(&self, url: &str, timeout: f64) -> Result<()> {
        let mut response = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(timeout_duration(timeout)))
            .build()
            .call()
            .map_err(|error| Error::Transport(format!("探活失败：{error}")))?;
        response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(|error| Error::Transport(format!("探活失败：{error}")))?;
        Ok(())
    }

    fn close(&self) {}
}

/// Build a transport handle shared between the client and its worker threads.
///
/// # Arguments
///
/// * `transport` - Optional transport; a [`HttpTransport`] is used when
///   omitted.
///
/// # Returns
///
/// Shared transport handle.
pub fn shared_transport(transport: Option<HttpTransport>) -> Arc<dyn Transport> {
    Arc::new(transport.unwrap_or_default())
}

/// Convert a timeout expressed in seconds into a duration.
fn timeout_duration(timeout: f64) -> Duration {
    if timeout <= 0.0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(timeout)
}
