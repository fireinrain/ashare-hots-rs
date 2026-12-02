//! Platform metadata, default endpoints and data source configuration.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::models::PlatformKey;

/// File name searched in the working directory when no path is given.
pub const CONFIG_FILENAME: &str = "sources.json";

/// Fallback aggregation page used by the self-check.
pub const DEFAULT_AGGREGATOR_PAGE: &str = "http://wzslinker.top/companys/情绪为王-01八一热榜.html";

/// Request body required by the Eastmoney endpoint.
pub const EM_REQUEST_BODY: &str = r#"{"pageNo":1,"pageSize":100}"#;

/// HTTP method a platform endpoint requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Plain GET request.
    Get,
    /// POST request carrying [`EM_REQUEST_BODY`] as a JSON body.
    Post,
}

/// Static description of one hot-ranking platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformMeta {
    /// Chinese display name.
    pub label: &'static str,
    /// Number of rows the endpoint is expected to return.
    pub depth: usize,
    /// HTTP method the endpoint requires.
    pub method: Method,
}

/// Platform metadata for every supported key.
///
/// A `const` array is used instead of a lazy map so lookups stay allocation
/// free; the array order doubles as the canonical platform order.
pub const PLATFORMS: [(PlatformKey, PlatformMeta); 8] = [
    (
        PlatformKey::Em,
        PlatformMeta {
            label: "东财",
            depth: 100,
            method: Method::Post,
        },
    ),
    (
        PlatformKey::Ths,
        PlatformMeta {
            label: "同花顺",
            depth: 100,
            method: Method::Get,
        },
    ),
    (
        PlatformKey::Kpl,
        PlatformMeta {
            label: "开盘啦",
            depth: 50,
            method: Method::Get,
        },
    ),
    (
        PlatformKey::Tdx,
        PlatformMeta {
            label: "通达信",
            depth: 100,
            method: Method::Get,
        },
    ),
    (
        PlatformKey::Xq,
        PlatformMeta {
            label: "雪球",
            depth: 100,
            method: Method::Get,
        },
    ),
    (
        PlatformKey::Cls,
        PlatformMeta {
            label: "财联社",
            depth: 30,
            method: Method::Get,
        },
    ),
    (
        PlatformKey::Tgb,
        PlatformMeta {
            label: "淘股吧",
            depth: 50,
            method: Method::Get,
        },
    ),
    (
        PlatformKey::Dzh,
        PlatformMeta {
            label: "大智慧",
            depth: 100,
            method: Method::Get,
        },
    ),
];

/// Return the static metadata of one platform.
///
/// # Arguments
///
/// * `key` - Platform identifier.
///
/// # Returns
///
/// The label, depth and HTTP method of that platform.
pub fn platform_meta(key: PlatformKey) -> &'static PlatformMeta {
    PLATFORMS
        .iter()
        .find_map(|(candidate, meta)| (*candidate == key).then_some(meta))
        .expect("PLATFORMS covers every PlatformKey variant")
}

/// Default endpoint of every supported platform.
pub const DEFAULT_URLS: [(PlatformKey, &str); 8] = [
    (
        PlatformKey::Em,
        "https://emappdata.eastmoney.com/stockrank/getAllCurrentList",
    ),
    (
        PlatformKey::Ths,
        "https://eq.10jqka.com.cn/open/api/hot_list/v1/hot_stock/a/hour/data.txt?_=1",
    ),
    (
        PlatformKey::Kpl,
        "http://wzslinker.top/companys/api-proxy.php?type=longhuvip&endpoint=get_hot_phb",
    ),
    (
        PlatformKey::Tdx,
        "http://wzslinker.top/companys/api-proxy.php?type=tdx",
    ),
    (
        PlatformKey::Xq,
        "http://wzslinker.top/companys/api-proxy.php?type=xueqiu&size=100&_type=10&_=1",
    ),
    (
        PlatformKey::Cls,
        "http://wzslinker.top/companys/api-proxy.php?type=cls_hot_stock",
    ),
    (
        PlatformKey::Tgb,
        "http://wzslinker.top/companys/api-proxy.php?type=tgb_notice&_=1",
    ),
    (
        PlatformKey::Dzh,
        "https://imsearch.dzh.com.cn/stock/top?size=100&type=0&time=h&_=1",
    ),
];

/// Resolved data source configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcesConfig {
    /// Endpoint per platform key.
    pub urls: BTreeMap<PlatformKey, String>,
    /// Platform keys that must not be requested.
    pub disabled: BTreeSet<PlatformKey>,
    /// Fallback aggregation page used by the self-check.
    pub aggregator_page: String,
    /// Human readable origin of this configuration.
    pub source: String,
}

impl Default for SourcesConfig {
    fn default() -> Self {
        Self {
            urls: DEFAULT_URLS
                .iter()
                .map(|(key, url)| (*key, (*url).to_owned()))
                .collect(),
            disabled: BTreeSet::new(),
            aggregator_page: DEFAULT_AGGREGATOR_PAGE.to_owned(),
            source: "builtin-defaults".to_owned(),
        }
    }
}

impl SourcesConfig {
    /// Return the endpoint configured for `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - Platform key.
    ///
    /// # Returns
    ///
    /// Endpoint URL.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownPlatform`] when the platform has no endpoint.
    pub fn url_for(&self, key: PlatformKey) -> Result<&str> {
        self.urls
            .get(&key)
            .map(String::as_str)
            .ok_or_else(|| Error::UnknownPlatform(key.to_string()))
    }

    /// Return whether `key` is enabled.
    ///
    /// # Arguments
    ///
    /// * `key` - Platform key.
    ///
    /// # Returns
    ///
    /// `true` unless the platform is disabled in configuration.
    pub fn is_enabled(&self, key: PlatformKey) -> bool {
        !self.disabled.contains(&key)
    }

    /// Return platform keys that are enabled, in canonical platform order.
    ///
    /// # Returns
    ///
    /// Enabled platform keys.
    pub fn enabled(&self) -> Vec<PlatformKey> {
        PlatformKey::ALL
            .into_iter()
            .filter(|key| self.is_enabled(*key))
            .collect()
    }
}

/// Load the data source configuration.
///
/// When `path` is [`None`] the working directory is searched for
/// [`CONFIG_FILENAME`]. A missing implicit file falls back to built-in
/// defaults, while an explicit path that does not exist raises
/// [`Error::ConfigNotFound`].
///
/// # Arguments
///
/// * `path` - Optional explicit path to `sources.json`.
///
/// # Returns
///
/// Resolved configuration with built-in defaults merged in.
///
/// # Errors
///
/// Returns [`Error::ConfigNotFound`] when an explicit path is missing,
/// [`Error::ConfigNotObject`] when the root node is not an object,
/// [`Error::ConfigJson`] when the file is not valid JSON and [`Error::Io`]
/// when the file cannot be read.
pub fn load_sources_config(path: Option<&Path>) -> Result<SourcesConfig> {
    let config_path = match path {
        Some(explicit) => {
            if !explicit.is_file() {
                return Err(Error::ConfigNotFound(explicit.to_path_buf()));
            }
            explicit.to_path_buf()
        }
        None => {
            let candidate = PathBuf::from(CONFIG_FILENAME);
            if !candidate.is_file() {
                return Ok(SourcesConfig::default());
            }
            candidate
        }
    };

    let raw = fs::read_to_string(&config_path)?;
    let root: Value =
        serde_json::from_str(&raw).map_err(|error| Error::ConfigJson(error.to_string()))?;
    let Some(object) = root.as_object() else {
        return Err(Error::ConfigNotObject(config_path));
    };

    let urls = parse_urls(object.get("urls"));
    let disabled = parse_disabled(object.get("disabled"), &urls);
    let aggregator_page = object
        .get("aggregator_page")
        .and_then(Value::as_str)
        .filter(|page| !page.is_empty())
        .map_or_else(|| DEFAULT_AGGREGATOR_PAGE.to_owned(), ToOwned::to_owned);

    Ok(SourcesConfig {
        urls,
        disabled,
        aggregator_page,
        source: absolute_path(&config_path),
    })
}

/// Merge the configured `urls` object over the built-in defaults.
///
/// Unknown platform keys are ignored, matching the upstream behaviour of
/// logging and skipping them.
fn parse_urls(raw: Option<&Value>) -> BTreeMap<PlatformKey, String> {
    let mut urls: BTreeMap<PlatformKey, String> = DEFAULT_URLS
        .iter()
        .map(|(key, url)| (*key, (*url).to_owned()))
        .collect();
    let Some(Value::Object(entries)) = raw else {
        return urls;
    };
    for (key, value) in entries {
        let Some(platform) = PlatformKey::from_key(key) else {
            continue;
        };
        if let Some(url) = value.as_str().filter(|url| !url.is_empty()) {
            urls.insert(platform, url.to_owned());
        }
    }
    urls
}

/// Collect the `disabled` list, dropping unknown platform keys.
fn parse_disabled(
    raw: Option<&Value>,
    urls: &BTreeMap<PlatformKey, String>,
) -> BTreeSet<PlatformKey> {
    let Some(Value::Array(entries)) = raw else {
        return BTreeSet::new();
    };
    entries
        .iter()
        .filter_map(Value::as_str)
        .filter_map(PlatformKey::from_key)
        .filter(|key| urls.contains_key(key))
        .collect()
}

/// Render the configuration origin the way the upstream `resolve()` call does.
fn absolute_path(path: &Path) -> String {
    match fs::canonicalize(path) {
        Ok(resolved) => resolved.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

/// Helper exposing the defaults as a JSON object, used by the CLI docs.
///
/// # Returns
///
/// JSON object containing the default endpoint of every platform.
pub fn default_urls_payload() -> Value {
    Value::Object(
        DEFAULT_URLS
            .iter()
            .map(|(key, url)| (key.to_string(), Value::from(*url)))
            .collect::<Map<String, Value>>(),
    )
}
