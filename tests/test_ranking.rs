//! Tests for the consensus ranking algorithm.

use std::collections::BTreeMap;

use ashare_hots::models::{HotStock, PlatformKey};
use ashare_hots::ranking::{aggregate, build_rank_index, fill_names};

/// Build a minimal stock entry for ranking tests.
fn stock(code: &str, rank: usize, name: Option<&str>) -> HotStock {
    HotStock {
        name: name.map(ToOwned::to_owned),
        ..HotStock::new(rank, code)
    }
}

#[test]
fn build_rank_index_collects_present_platforms() {
    let mut results = BTreeMap::new();
    results.insert(
        PlatformKey::Em,
        vec![stock("600410", 1, None), stock("000158", 2, None)],
    );
    results.insert(PlatformKey::Ths, vec![stock("000158", 3, None)]);

    let index = build_rank_index(&results);
    let em_only = index.get("600410").expect("代码应当入索引");
    assert_eq!(em_only.get(&PlatformKey::Em), Some(&1));
    assert_eq!(em_only.get(&PlatformKey::Ths), None);
    let shared = index.get("000158").expect("代码应当入索引");
    assert_eq!(shared.get(&PlatformKey::Em), Some(&2));
    assert_eq!(shared.get(&PlatformKey::Ths), Some(&3));
}

#[test]
fn build_rank_index_drops_rows_beyond_depth() {
    let mut results = BTreeMap::new();
    results.insert(
        PlatformKey::Cls,
        vec![stock("600410", 31, None), stock("000158", 5, None)],
    );

    let index = build_rank_index(&results);
    assert!(!index.contains_key("600410"), "超出平台深度的行应当被丢弃");
    assert_eq!(
        index
            .get("000158")
            .expect("代码应当入索引")
            .get(&PlatformKey::Cls),
        Some(&5)
    );
}

#[test]
fn aggregate_requires_minimum_platforms() {
    let mut results = BTreeMap::new();
    results.insert(PlatformKey::Em, vec![stock("600410", 1, None)]);
    results.insert(PlatformKey::Ths, vec![stock("600410", 2, None)]);

    assert!(aggregate(&results, 10, 3).expect("参数合法").is_empty());
    assert_eq!(
        aggregate(&results, 10, 2).expect("参数合法")[0].code,
        "600410"
    );
}

#[test]
fn aggregate_orders_by_mean_rank() {
    let mut results = BTreeMap::new();
    results.insert(
        PlatformKey::Em,
        vec![stock("600410", 1, None), stock("000158", 4, None)],
    );
    results.insert(
        PlatformKey::Ths,
        vec![stock("000158", 2, None), stock("600410", 9, None)],
    );
    results.insert(
        PlatformKey::Kpl,
        vec![stock("600410", 3, None), stock("000158", 6, None)],
    );

    let ranked = aggregate(&results, 2, 3).expect("参数合法");
    assert_eq!(
        ranked
            .iter()
            .map(|entry| entry.code.as_str())
            .collect::<Vec<_>>(),
        vec!["000158", "600410"]
    );
    assert!((ranked[0].avg_rank - 4.0).abs() < 1e-9);
    assert!((ranked[1].avg_rank - 4.33).abs() < 1e-9);
    assert_eq!(ranked[0].platform_count, 3);
}

#[test]
fn aggregate_breaks_ties_by_platform_count() {
    let mut results = BTreeMap::new();
    results.insert(
        PlatformKey::Em,
        vec![stock("600410", 5, None), stock("000158", 5, None)],
    );
    results.insert(PlatformKey::Ths, vec![stock("600410", 5, None)]);
    results.insert(PlatformKey::Kpl, vec![stock("000158", 5, None)]);
    results.insert(PlatformKey::Tdx, vec![stock("000158", 5, None)]);

    let ranked = aggregate(&results, 2, 2).expect("参数合法");
    assert_eq!(ranked[0].code, "000158");
    assert_eq!(ranked[0].platform_count, 3);
}

#[test]
fn aggregate_marks_best_platforms() {
    let mut results = BTreeMap::new();
    results.insert(PlatformKey::Em, vec![stock("600410", 1, None)]);
    results.insert(PlatformKey::Ths, vec![stock("600410", 1, None)]);
    results.insert(PlatformKey::Kpl, vec![stock("600410", 7, None)]);

    let entry = &aggregate(&results, 10, 3).expect("参数合法")[0];
    assert_eq!(entry.best_platforms, vec!["东财", "同花顺"]);
    assert_eq!(entry.ranks.get(&PlatformKey::Em), Some(&Some(1)));
    assert_eq!(entry.ranks.get(&PlatformKey::Kpl), Some(&Some(7)));
    assert_eq!(entry.ranks.get(&PlatformKey::Dzh), Some(&None));
}

#[test]
fn aggregate_enriches_details_from_any_platform() {
    let mut results = BTreeMap::new();
    results.insert(PlatformKey::Em, vec![stock("600410", 1, None)]);
    results.insert(
        PlatformKey::Tdx,
        vec![HotStock {
            rank: 2,
            code: "600410".to_owned(),
            name: Some("华胜天成".to_owned()),
            price: Some(26.18),
            pct: Some(10.0),
            heat: None,
            concepts: vec!["CPO概念".to_owned()],
            reason: Some("华为算力".to_owned()),
            board: Some("4天3板".to_owned()),
        }],
    );
    results.insert(PlatformKey::Ths, vec![stock("600410", 3, None)]);

    let entry = &aggregate(&results, 10, 3).expect("参数合法")[0];
    assert_eq!(entry.name.as_deref(), Some("华胜天成"));
    assert!((entry.price.expect("价格应当回填") - 26.18).abs() < 1e-9);
    assert_eq!(entry.concepts, vec!["CPO概念"]);
    assert_eq!(entry.board.as_deref(), Some("4天3板"));
}

#[test]
fn aggregate_rejects_invalid_arguments() {
    let empty = BTreeMap::new();
    assert!(aggregate(&empty, 0, 3).is_err());
    assert!(aggregate(&empty, 10, 0).is_err());
}

#[test]
fn fill_names_backfills_from_other_platforms() {
    let mut results = BTreeMap::new();
    results.insert(
        PlatformKey::Em,
        vec![stock("600410", 1, None), stock("999999", 2, None)],
    );
    results.insert(PlatformKey::Ths, vec![stock("600410", 1, Some("华胜天成"))]);

    let named = fill_names(&results);
    assert_eq!(named[&PlatformKey::Em][0].name.as_deref(), Some("华胜天成"));
    assert_eq!(named[&PlatformKey::Em][1].name, None);
    assert_eq!(
        named[&PlatformKey::Ths][0].name.as_deref(),
        Some("华胜天成")
    );
}

#[test]
fn fill_names_keeps_existing_names() {
    let mut results = BTreeMap::new();
    results.insert(PlatformKey::Em, vec![stock("600410", 1, Some("东财名"))]);
    results.insert(PlatformKey::Ths, vec![stock("600410", 1, Some("同花顺名"))]);

    let named = fill_names(&results);
    assert_eq!(named[&PlatformKey::Em][0].name.as_deref(), Some("东财名"));
    assert_eq!(
        named[&PlatformKey::Ths][0].name.as_deref(),
        Some("同花顺名")
    );
}

#[test]
fn aggregate_returns_every_platform_key() {
    let mut results = BTreeMap::new();
    results.insert(PlatformKey::Em, vec![stock("600410", 1, None)]);
    results.insert(PlatformKey::Ths, vec![stock("600410", 2, None)]);
    results.insert(PlatformKey::Kpl, vec![stock("600410", 3, None)]);

    let entry = &aggregate(&results, 10, 3).expect("参数合法")[0];
    let keys: Vec<PlatformKey> = entry.ranks.keys().copied().collect();
    assert_eq!(keys, PlatformKey::ALL.to_vec());
}
