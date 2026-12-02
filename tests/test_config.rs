//! Tests for data source configuration loading.

use std::collections::BTreeSet;
use std::fs;

use serde_json::json;

use ashare_hots::config::{DEFAULT_AGGREGATOR_PAGE, DEFAULT_URLS, load_sources_config};
use ashare_hots::error::Error;
use ashare_hots::models::PlatformKey;

/// Write a `sources.json` next to the test and return its path.
fn write_config(name: &str, payload: serde_json::Value) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ashare-hots-config-{name}"));
    fs::create_dir_all(&dir).expect("临时目录应当可创建");
    let path = dir.join("sources.json");
    fs::write(&path, payload.to_string()).expect("配置应当可写入");
    path
}

#[test]
fn defaults_cover_every_platform() {
    let config = load_sources_config(Some(&std::path::PathBuf::from(
        "tests/fixtures/nonexistent.json",
    )));
    assert!(matches!(config, Err(Error::ConfigNotFound(_))));

    let defaults = ashare_hots::config::SourcesConfig::default();
    assert_eq!(defaults.source, "builtin-defaults");
    assert!(defaults.disabled.is_empty());
    assert_eq!(defaults.aggregator_page, DEFAULT_AGGREGATOR_PAGE);
    assert_eq!(defaults.enabled(), PlatformKey::ALL.to_vec());
}

#[test]
fn overrides_urls_and_disables_platform() {
    let path = write_config(
        "overrides",
        json!({
            "urls": {"em": "https://example.test/em"},
            "disabled": ["cls"],
            "aggregator_page": "https://example.test/page",
        }),
    );

    let config = load_sources_config(Some(&path)).expect("配置应当加载成功");
    assert_eq!(
        config.url_for(PlatformKey::Em).expect("em 应当有地址"),
        "https://example.test/em"
    );
    assert_eq!(
        config
            .url_for(PlatformKey::Ths)
            .expect("ths 应当回退默认地址"),
        DEFAULT_URLS[1].1
    );
    let disabled: BTreeSet<PlatformKey> = [PlatformKey::Cls].into_iter().collect();
    assert_eq!(config.disabled, disabled);
    assert!(!config.enabled().contains(&PlatformKey::Cls));
    assert_eq!(config.aggregator_page, "https://example.test/page");
    assert_eq!(
        config.source,
        path.canonicalize()
            .expect("路径应当可规范化")
            .display()
            .to_string()
    );
}

#[test]
fn unknown_keys_are_ignored() {
    let path = write_config(
        "unknown",
        json!({"urls": {"unknown": "x"}, "disabled": ["unknown"]}),
    );

    let config = load_sources_config(Some(&path)).expect("配置应当加载成功");
    assert!(config.disabled.is_empty());
    let defaults = ashare_hots::config::SourcesConfig::default();
    assert_eq!(config.urls, defaults.urls);
}

#[test]
fn empty_objects_fall_back_to_defaults() {
    let path = write_config(
        "empty",
        json!({"urls": {}, "disabled": [], "aggregator_page": ""}),
    );

    let config = load_sources_config(Some(&path)).expect("配置应当加载成功");
    let defaults = ashare_hots::config::SourcesConfig::default();
    assert_eq!(config.urls, defaults.urls);
    assert_eq!(config.aggregator_page, DEFAULT_AGGREGATOR_PAGE);
}

#[test]
fn explicit_missing_path_raises() {
    let missing = std::env::temp_dir().join("ashare-hots-config-missing.json");
    assert!(matches!(
        load_sources_config(Some(&missing)),
        Err(Error::ConfigNotFound(_))
    ));
}

#[test]
fn non_object_root_raises() {
    let path = write_config("non-object", json!(["not", "an", "object"]));
    assert!(matches!(
        load_sources_config(Some(&path)),
        Err(Error::ConfigNotObject(_))
    ));
}
