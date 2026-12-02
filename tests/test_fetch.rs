//! Tests for payload decoding and HTTP transport behaviour.

mod common;

use std::path::PathBuf;

use common::raw_payloads;

use ashare_hots::fetch::decode_payload;
use ashare_hots::models::PlatformKey;
use ashare_hots::parsers::parse_platform;

#[test]
fn decode_payload_handles_utf8_json() {
    let value = decode_payload(br#"{"a": 1}"#).expect("UTF-8 JSON 应当解码成功");
    assert_eq!(value, serde_json::json!({"a": 1}));
}

#[test]
fn decode_payload_strips_bom() {
    let mut raw = vec![0xef, 0xbb, 0xbf];
    raw.extend_from_slice(br#"{"a": 1}"#);
    let value = decode_payload(&raw).expect("带 BOM 的 JSON 应当解码成功");
    assert_eq!(value, serde_json::json!({"a": 1}));
}

#[test]
fn decode_payload_falls_back_to_gbk() {
    let text = r#"{"name": "华胜天成"}"#;
    let (encoded, _, _) = encoding_rs::GBK.encode(text);
    let value = decode_payload(&encoded).expect("GBK JSON 应当解码成功");
    assert_eq!(value, serde_json::json!({"name": "华胜天成"}));
}

#[test]
fn decode_payload_rejects_garbage() {
    assert!(decode_payload(b"not json at all").is_err());
}

#[test]
fn transport_error_message_is_not_double_prefixed() {
    use ashare_hots::Error;

    let error = Error::Transport("请求失败：timeout".to_owned());
    assert_eq!(error.to_string(), "请求失败：timeout");
}

#[test]
fn fixtures_round_trip_through_decode() {
    let payloads = raw_payloads();
    for key in PlatformKey::ALL {
        let raw = std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("fixtures")
                .join(format!("{key}.json")),
        )
        .expect("fixture 应当可读");
        let decoded = decode_payload(&raw).expect("fixture 应当可解码");
        assert_eq!(decoded, payloads[&key], "{key} fixture 解码结果应当一致");
        parse_platform(key, &decoded).expect("解码后的 fixture 应当可解析");
    }
}
