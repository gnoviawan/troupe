//! The install-local store keeps the classic plugin-store file's other keys.

use super::*;

#[test]
fn the_store_round_trips_its_key_and_keeps_others() {
    let dir = std::env::temp_dir().join(format!("troupe-whats-new-test-{}", std::process::id()));
    let file = dir.join("whats-new.json");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&file, r#"{"other":true,"whatsNew.lastSeenVersion":"1.2.3"}"#).unwrap();
    assert_eq!(read(&file).as_deref(), Some("1.2.3"));
    let mut record = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(std::fs::read_to_string(&file).unwrap().as_str()).unwrap();
    record.insert(KEY.into(), serde_json::Value::String("1.2.4".into()));
    crate::launcher::record::write_private(&file, serde_json::to_vec(&record).unwrap().as_slice()).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["other"], true);
    assert_eq!(saved[KEY], "1.2.4");
    let _ = std::fs::remove_dir_all(&dir);
}
