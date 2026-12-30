//! `group_devices` answers every case in `src/shared/remote-access/device-groups-vectors.json`,
//! which React's `device-groups.test.ts` replays too.

use std::path::PathBuf;

use serde_json::Value;
use troupe_protocol::ws::DevicePublic;

use super::*;

fn vectors() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../src/shared/remote-access/device-groups-vectors.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("the vectors parse")
}

fn ids(devices: &[DevicePublic]) -> Vec<String> {
    devices.iter().map(|d| d.id.clone()).collect()
}

fn expected(case: &Value, group: &str) -> Vec<String> {
    case["expect"][group].as_array().expect("an id list").iter().map(|id| id.as_str().expect("an id").to_owned()).collect()
}

#[test]
fn the_stale_threshold_is_the_shared_one() {
    assert_eq!(vectors()["staleAfterMs"].as_u64(), Some(STALE_AFTER_MS));
}

#[test]
fn every_shared_case_groups_the_same_way() {
    let vectors = vectors();
    let now = vectors["now"].as_u64().expect("now");
    let cases = vectors["cases"].as_array().expect("cases");
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().expect("a name");
        let devices: Vec<DevicePublic> = serde_json::from_value(case["devices"].clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let groups = group_devices(&devices, now, case["thisDeviceId"].as_str());
        assert_eq!(ids(&groups.active), expected(case, "active"), "{name}: active");
        assert_eq!(ids(&groups.stale), expected(case, "stale"), "{name}: stale");
        assert_eq!(ids(&groups.legacy), expected(case, "legacy"), "{name}: legacy");
        assert_eq!(Some(groups.removed_count as u64), case["expect"]["removedCount"].as_u64(), "{name}: removed");
    }
}
