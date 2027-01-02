use serde_json::json;

use super::value;

#[test]
fn a_setting_is_read_from_the_record_the_clients_write() {
    let stored = json!({ "_version": 1, "data": { "openUiCards": true }, "openUiCards": false });
    assert_eq!(value(&stored, "openUiCards"), Some(json!(true)));
    assert_eq!(value(&stored, "acpV2Agents"), None);
    assert_eq!(value(&json!(null), "openUiCards"), None);
}
