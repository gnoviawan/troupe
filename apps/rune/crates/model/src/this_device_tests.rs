//! `describe_this_device` answers every case in
//! `src/shared/remote-access/this-device-vectors.json`, which React's
//! `describe-this-device.test.ts` replays too.

use std::path::PathBuf;

use serde_json::Value;

use super::*;

#[test]
fn every_shared_case_names_the_device_the_same_way() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../src/shared/remote-access/this-device-vectors.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let vectors: Value = serde_json::from_str(&text).expect("the vectors parse");
    let cases = vectors["cases"].as_array().expect("cases");
    assert!(!cases.is_empty());
    for case in cases {
        let input = case["input"].as_str().expect("an input");
        let app = case["app"].as_str();
        assert_eq!(describe_this_device(input, app), case["name"].as_str().expect("a name"), "{input:?} with {app:?}");
    }
}
