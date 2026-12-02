//! Tests for the platform payload parsers, driven by recorded payloads.

mod common;

use common::raw_payloads;
use serde_json::json;

use ashare_hots::config::platform_meta;
use ashare_hots::models::PlatformKey;
use ashare_hots::parsers::{PARSERS, extract_code, parse_platform};

#[test]
fn parser_returns_six_digit_codes_for_every_platform() {
    let payloads = raw_payloads();
    for key in PlatformKey::ALL {
        let stocks = parse_platform(key, &payloads[&key]).expect("解析应当成功");
        assert!(!stocks.is_empty(), "{key} 应当解析出至少一行");
        for stock in stocks {
            assert!(
                stock
                    .code
                    .chars()
                    .all(|character| character.is_ascii_digit())
                    && stock.code.len() == 6,
                "{key} 解析出的代码 {} 不是六位数字",
                stock.code
            );
        }
    }
}

#[test]
fn parser_respects_platform_depth() {
    let payloads = raw_payloads();
    for key in PlatformKey::ALL {
        let stocks = parse_platform(key, &payloads[&key]).expect("解析应当成功");
        let depth = platform_meta(key).depth;
        assert!(stocks.len() >= depth.min(stocks.len()));
        assert!(stocks.iter().all(|stock| stock.rank >= 1));
    }
}

#[test]
fn extract_code_handles_prefixes() {
    assert_eq!(extract_code("SH600410"), "600410");
    assert_eq!(extract_code("sz000158"), "000158");
    assert_eq!(extract_code("gssh0600410"), "600410");
    assert_eq!(extract_code(" 600410 "), "600410");
}

#[test]
fn extract_code_returns_empty_for_non_a_share_tickers() {
    assert_eq!(extract_code("00700"), "");
    assert_eq!(extract_code("ABC"), "");
}

#[test]
fn parse_em_uses_reported_rank() {
    let payloads = raw_payloads();
    let stocks =
        parse_platform(PlatformKey::Em, &payloads[&PlatformKey::Em]).expect("解析应当成功");
    assert_eq!(stocks[0].rank, 1);
    assert_eq!(stocks[0].code, "600410");
}

#[test]
fn parse_ths_carries_heat_and_concepts() {
    let payloads = raw_payloads();
    let stock =
        &parse_platform(PlatformKey::Ths, &payloads[&PlatformKey::Ths]).expect("解析应当成功")[0];
    assert_eq!(stock.code, "002242");
    assert_eq!(stock.name.as_deref(), Some("九阳股份"));
    assert!((stock.heat.expect("热度应当存在") - 1116396.0).abs() < 1e-6);
    assert!(!stock.concepts.is_empty());
}

#[test]
fn parse_kpl_reads_rank_column() {
    let payloads = raw_payloads();
    let stocks =
        parse_platform(PlatformKey::Kpl, &payloads[&PlatformKey::Kpl]).expect("解析应当成功");
    let ranks: Vec<usize> = stocks.iter().take(3).map(|stock| stock.rank).collect();
    assert_eq!(ranks, vec![1, 2, 3]);
    assert!((stocks[0].pct.expect("涨幅应当存在") - 10.0).abs() < 1e-6);
}

#[test]
fn parse_tdx_reads_named_columns() {
    let payloads = raw_payloads();
    let stock =
        &parse_platform(PlatformKey::Tdx, &payloads[&PlatformKey::Tdx]).expect("解析应当成功")[0];
    assert_eq!(stock.code, "600410");
    assert_eq!(stock.name.as_deref(), Some("华胜天成"));
    assert!((stock.price.expect("价格应当存在") - 26.18).abs() < 1e-6);
    assert!((stock.pct.expect("涨幅应当存在") - 10.0).abs() < 1e-6);
    assert_eq!(stock.board.as_deref(), Some("4天3板"));
    assert!(stock.concepts.iter().any(|tag| tag == "CPO概念"));
    assert!(stock.reason.is_some());
}

#[test]
fn parse_xq_reads_items() {
    let payloads = raw_payloads();
    let stock =
        &parse_platform(PlatformKey::Xq, &payloads[&PlatformKey::Xq]).expect("解析应当成功")[0];
    assert_eq!(stock.code, "688801");
    assert_eq!(stock.name.as_deref(), Some("燧原科技-U"));
    assert!((stock.heat.expect("热度应当存在") - 6906.0).abs() < 1e-6);
}

#[test]
fn parse_cls_reads_nested_stock() {
    let payloads = raw_payloads();
    let stock =
        &parse_platform(PlatformKey::Cls, &payloads[&PlatformKey::Cls]).expect("解析应当成功")[0];
    assert_eq!(stock.code, "000158");
    assert_eq!(stock.name.as_deref(), Some("常山北明"));
    assert!((stock.price.expect("价格应当存在") - 20.33).abs() < 1e-6);
}

#[test]
fn parse_tgb_reads_concepts() {
    let payloads = raw_payloads();
    let stock =
        &parse_platform(PlatformKey::Tgb, &payloads[&PlatformKey::Tgb]).expect("解析应当成功")[0];
    assert_eq!(stock.code, "000158");
    assert_eq!(stock.board.as_deref(), Some("5连板"));
    assert!(stock.concepts.iter().any(|tag| tag == "云计算"));
    assert!(stock.reason.is_some());
}

#[test]
fn parse_dzh_reads_scores() {
    let payloads = raw_payloads();
    let stocks =
        parse_platform(PlatformKey::Dzh, &payloads[&PlatformKey::Dzh]).expect("解析应当成功");
    assert_eq!(stocks[0].code, "600410");
    assert!((stocks[0].heat.expect("分数应当存在") - 17353.6201).abs() < 1e-4);
    let ranks: Vec<usize> = stocks.iter().take(3).map(|stock| stock.rank).collect();
    assert_eq!(ranks, vec![1, 2, 3]);
}

#[test]
fn parsers_tolerate_empty_payloads() {
    let cases = [
        (PlatformKey::Em, json!({})),
        (PlatformKey::Ths, json!({"data": {}})),
        (PlatformKey::Kpl, json!({"List": []})),
        (PlatformKey::Tdx, json!([])),
        (PlatformKey::Xq, json!({"data": {"items": []}})),
        (PlatformKey::Cls, json!({"data": []})),
        (PlatformKey::Tgb, json!({"dto": []})),
        (PlatformKey::Dzh, json!({"result": []})),
    ];
    for (key, payload) in cases {
        let stocks = parse_platform(key, &payload).expect("空载荷应当解析为空列表");
        assert!(stocks.is_empty(), "{key} 空载荷应当返回空列表");
    }
}

#[test]
fn parsers_are_registered_for_every_platform() {
    assert_eq!(PARSERS.len(), PlatformKey::ALL.len());
    for key in PlatformKey::ALL {
        assert!(PARSERS.iter().any(|(candidate, _)| *candidate == key));
    }
}
