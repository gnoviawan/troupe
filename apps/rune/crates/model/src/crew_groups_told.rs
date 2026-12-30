//! What the host tells of every group at once (the `groups` scope): how busy it is, when somebody
//! last wrote in it, and whether its talk is long.

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Told {
    pub group_id: String,
    /// How many turns run now.
    #[serde(default)]
    pub running: u32,
    /// Epoch milliseconds. 0 when nobody wrote yet.
    #[serde(default)]
    pub last_at: i64,
    /// The talk is long enough that answers can get slower.
    #[serde(default)]
    pub is_long: bool,
}

/// The groups in a `groups` frame. It replaces the one before.
#[must_use]
pub fn read(value: &Value) -> Vec<Told> {
    let rows = value.get("groups").and_then(Value::as_array);
    rows.into_iter().flatten().filter_map(|row| Told::deserialize(row).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_a_group_does_not_say_is_off() {
        let rows = read(&json!({"groups": [{"groupId": "shop-team", "running": 2, "lastAt": 9, "isLong": true}, {"groupId": "month-end"}]}));
        let quiet = Told { group_id: "month-end".into(), ..Told::default() };
        assert_eq!(rows, [Told { group_id: "shop-team".into(), running: 2, last_at: 9, is_long: true }, quiet]);
    }
}
