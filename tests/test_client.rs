//! Tests for the orchestrating client using a fake transport.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use ashare_hots::client::HotRankClient;
use ashare_hots::config::SourcesConfig;
use ashare_hots::error::Error;
use ashare_hots::fetch::Transport;
use ashare_hots::models::{PlatformKey, PlatformStatus};

use common::raw_payloads;

/// Transport double returning recorded payloads without network access.
struct FakeTransport {
    payloads: BTreeMap<PlatformKey, Value>,
    failing: BTreeSet<PlatformKey>,
    page_error: Option<String>,
    calls: Arc<Mutex<Vec<PlatformKey>>>,
    probed: Arc<Mutex<Vec<String>>>,
}

impl FakeTransport {
    /// Build a fake transport over the recorded payloads.
    fn new(payloads: BTreeMap<PlatformKey, Value>) -> Self {
        Self {
            payloads,
            failing: BTreeSet::new(),
            page_error: None,
            calls: Arc::new(Mutex::new(Vec::new())),
            probed: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Mark platforms that must fail their request.
    fn with_failing(mut self, failing: BTreeSet<PlatformKey>) -> Self {
        self.failing = failing;
        self
    }

    /// Make the aggregation page probe fail with `error`.
    fn with_page_error(mut self, error: &str) -> Self {
        self.page_error = Some(error.to_owned());
        self
    }

    /// Share the call recorder so assertions survive the move into a client.
    fn calls_handle(&self) -> Arc<Mutex<Vec<PlatformKey>>> {
        Arc::clone(&self.calls)
    }

    /// Share the probe recorder so assertions survive the move into a client.
    fn probed_handle(&self) -> Arc<Mutex<Vec<String>>> {
        Arc::clone(&self.probed)
    }
}

impl Transport for FakeTransport {
    fn fetch(&self, key: PlatformKey, _url: &str, _timeout: f64) -> ashare_hots::Result<Value> {
        self.calls.lock().expect("调用记录可写").push(key);
        if self.failing.contains(&key) {
            return Err(Error::Transport(format!("{key} unreachable")));
        }
        self.payloads
            .get(&key)
            .cloned()
            .ok_or_else(|| Error::Transport(format!("缺少 {key} 的录制载荷")))
    }

    fn probe(&self, url: &str, _timeout: f64) -> ashare_hots::Result<()> {
        self.probed
            .lock()
            .expect("探活记录可写")
            .push(url.to_owned());
        match self.page_error.as_deref() {
            Some(error) => Err(Error::Transport(error.to_owned())),
            None => Ok(()),
        }
    }

    fn close(&self) {}
}

/// Build a client over the fake transport with optional disabled platforms.
fn client(transport: FakeTransport, disabled: BTreeSet<PlatformKey>) -> HotRankClient {
    let config = SourcesConfig {
        disabled,
        ..SourcesConfig::default()
    };
    HotRankClient::builder()
        .config(config)
        .transport(Arc::new(transport))
        .max_workers(4)
        .build()
}

#[test]
fn snapshot_aggregates_all_platforms() {
    let snapshot = client(client_transport(), BTreeSet::new())
        .snapshot(10, 3, None)
        .expect("快照应当成功");

    let keys: Vec<PlatformKey> = snapshot.results.keys().copied().collect();
    assert_eq!(keys, PlatformKey::ALL.to_vec());
    assert_eq!(snapshot.ok_platforms, PlatformKey::ALL.to_vec());
    assert!(snapshot.unavailable().is_empty());
    assert_eq!(snapshot.top.len(), 10);
    assert_eq!(snapshot.top[0].rank, 1);
    assert!(snapshot.top.iter().all(|stock| stock.platform_count >= 3));
}

#[test]
fn snapshot_records_failures_without_raising() {
    let mut failing = BTreeSet::new();
    failing.insert(PlatformKey::Cls);
    let snapshot = client(client_transport().with_failing(failing), BTreeSet::new())
        .snapshot(5, 3, None)
        .expect("单平台失败不应中断快照");

    let result = &snapshot.results[&PlatformKey::Cls];
    assert_eq!(result.status, PlatformStatus::Fail);
    assert!(
        result
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("unreachable")
    );
    assert!(result.status_text().starts_with("fail:"));
    assert!(!snapshot.ok_platforms.contains(&PlatformKey::Cls));
}

#[test]
fn snapshot_respects_disabled_platforms() {
    let mut disabled = BTreeSet::new();
    disabled.insert(PlatformKey::Cls);
    disabled.insert(PlatformKey::Tgb);
    let transport = client_transport();
    let calls = transport.calls_handle();

    let snapshot = client(transport, disabled)
        .snapshot(10, 3, None)
        .expect("快照应当成功");

    let cls = &snapshot.results[&PlatformKey::Cls];
    assert_eq!(cls.status, PlatformStatus::Disabled);
    assert_eq!(cls.status_text(), "disabled");
    assert!(
        !calls
            .lock()
            .expect("调用记录可读")
            .contains(&PlatformKey::Cls)
    );
    let unavailable: BTreeSet<PlatformKey> = snapshot
        .unavailable()
        .iter()
        .map(|result| result.key)
        .collect();
    let expected: BTreeSet<PlatformKey> =
        [PlatformKey::Cls, PlatformKey::Tgb].into_iter().collect();
    assert_eq!(unavailable, expected);
}

#[test]
fn snapshot_marks_empty_payloads() {
    let mut transport = client_transport();
    transport
        .payloads
        .insert(PlatformKey::Kpl, serde_json::json!({"List": []}));

    let snapshot = client(transport, BTreeSet::new())
        .snapshot(10, 3, None)
        .expect("快照应当成功");

    let result = &snapshot.results[&PlatformKey::Kpl];
    assert_eq!(result.status, PlatformStatus::Empty);
    assert_eq!(result.status_text(), "empty");
}

#[test]
fn snapshot_marks_parse_errors() {
    let mut transport = client_transport();
    transport
        .payloads
        .insert(PlatformKey::Tdx, serde_json::json!({"unexpected": "shape"}));

    let snapshot = client(transport, BTreeSet::new())
        .snapshot(10, 3, None)
        .expect("解析失败不应中断快照");

    assert_eq!(
        snapshot.results[&PlatformKey::Tdx].status,
        PlatformStatus::Fail
    );
}

#[test]
fn snapshot_restricts_to_requested_keys() {
    let keys = [PlatformKey::Em, PlatformKey::Ths];
    let snapshot = client(client_transport(), BTreeSet::new())
        .snapshot(10, 3, Some(&keys))
        .expect("快照应当成功");

    let present: Vec<PlatformKey> = snapshot.results.keys().copied().collect();
    assert_eq!(present, keys.to_vec());
    assert_eq!(snapshot.ok_platforms, keys.to_vec());
    assert!(
        snapshot
            .top
            .iter()
            .all(|stock| stock.platform_count <= keys.len())
    );
}

#[test]
fn platform_top_returns_single_platform() {
    let transport = client_transport();
    let calls = transport.calls_handle();

    let stocks = client(transport, BTreeSet::new()).platform_top(PlatformKey::Em, 3);
    assert_eq!(stocks.len(), 3);
    let recorded = calls.lock().expect("调用记录可读").clone();
    assert_eq!(recorded, vec![PlatformKey::Em]);
}

#[test]
fn check_reports_healthy() {
    let transport = client_transport();
    let probed = transport.probed_handle();

    let report = client(transport, BTreeSet::new())
        .check()
        .expect("自检应当成功");
    assert!(report.healthy());
    assert!(report.aggregator_ok);
    assert!(!probed.lock().expect("探活记录可读").is_empty());
}

#[test]
fn check_flags_failed_platform() {
    let mut failing = BTreeSet::new();
    failing.insert(PlatformKey::Ths);

    let report = client(client_transport().with_failing(failing), BTreeSet::new())
        .check()
        .expect("自检应当成功");
    assert!(!report.healthy());
    assert_eq!(
        report.platforms[&PlatformKey::Ths].status,
        PlatformStatus::Fail
    );
}

#[test]
fn check_flags_unreachable_aggregator() {
    let report = client(
        client_transport().with_page_error("page down"),
        BTreeSet::new(),
    )
    .check()
    .expect("自检应当成功");
    assert!(!report.healthy());
    assert!(
        report
            .aggregator_error
            .as_deref()
            .unwrap_or_default()
            .contains("page down")
    );
}

#[test]
fn check_ignores_disabled_platforms() {
    let mut failing = BTreeSet::new();
    failing.insert(PlatformKey::Cls);
    let mut disabled = BTreeSet::new();
    disabled.insert(PlatformKey::Cls);

    let report = client(client_transport().with_failing(failing), disabled)
        .check()
        .expect("自检应当成功");
    assert!(report.healthy());
}

#[test]
fn snapshot_backfills_platform_names() {
    let snapshot = client(client_transport(), BTreeSet::new())
        .snapshot(10, 3, None)
        .expect("快照应当成功");

    let em_top = snapshot.platform_top(PlatformKey::Em, 1);
    assert_eq!(em_top[0].name.as_deref(), Some("华胜天成"));
}

#[test]
fn snapshot_payload_matches_contract() {
    let payload = client(client_transport(), BTreeSet::new())
        .snapshot(10, 3, None)
        .expect("快照应当成功")
        .to_payload();

    assert!(payload["algorithm"].is_string());
    let ok_platforms = payload["ok_platforms"]
        .as_array()
        .expect("ok_platforms 应当是数组");
    assert_eq!(ok_platforms.len(), PlatformKey::ALL.len());
    assert!(
        payload["top10"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );
    let platform_top = payload["platform_top"]
        .as_object()
        .expect("platform_top 应当是对象");
    assert_eq!(platform_top.len(), PlatformKey::ALL.len());
    assert_eq!(payload["platform_status"]["em"], "ok");
}

/// Build the fake transport over every recorded payload.
fn client_transport() -> FakeTransport {
    FakeTransport::new(raw_payloads())
}
