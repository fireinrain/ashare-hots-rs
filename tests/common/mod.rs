//! Shared helpers loading the recorded platform payloads.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use ashare_hots::models::PlatformKey;

/// Return the directory holding the recorded payloads.
///
/// # Returns
///
/// Absolute path to `tests/fixtures`.
fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// Load every recorded platform payload keyed by platform.
///
/// # Returns
///
/// Decoded payload per platform, in canonical platform order.
pub fn raw_payloads() -> BTreeMap<PlatformKey, Value> {
    let dir = fixture_dir();
    PlatformKey::ALL
        .into_iter()
        .map(|key| {
            let path = dir.join(format!("{key}.json"));
            let raw = fs::read(&path)
                .unwrap_or_else(|error| panic!("读取 {} 失败：{error}", path.display()));
            let payload = serde_json::from_slice(&raw)
                .unwrap_or_else(|error| panic!("解析 {} 失败：{error}", path.display()));
            (key, payload)
        })
        .collect()
}
