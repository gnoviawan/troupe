use super::*;
use crate::acp::antigravity_accounts::usage::AntigravityUsageWindow;

fn ok(groups: &str) -> CliUsage {
    parse(&Output {
        ok: true,
        stdout: format!(
            r#"{{"conversation_id":"","status":"SUCCESS","response":"","command":{{"name":"usage","data":{{"groups":{groups}}}}}}}"#
        ),
        stderr: String::new(),
    })
}

fn failed(stderr: &str) -> CliUsage {
    parse(&Output {
        ok: false,
        stdout: String::new(),
        stderr: stderr.to_string(),
    })
}

fn window(label: &str, id: &str, percent: f64, reset: Option<&str>) -> AntigravityUsageWindow {
    meter(label, id, percent, reset.map(str::to_string))
}

#[test]
fn buckets_become_meters_of_percent_used() {
    let usage = ok(
        r#"[{"name":"Gemini Models","description":"Models within this group: Gemini","buckets":[
        {"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.6000000238418579,"reset_time":"2027-01-05T10:00:00Z"},
        {"id":"gemini-5h","window":"5h","remaining_fraction":0.12300000339746475,"reset_time":"1970-01-01T00:00:00Z"}]}]"#,
    );
    assert_eq!(
        usage,
        CliUsage::Report(QuotaReport::Meters {
            windows: vec![
                window("Gemini Models · Five Hour Limit", "gemini-5h", 87.7, None),
                window(
                    "Gemini Models · Weekly Limit",
                    "gemini-weekly",
                    40.0,
                    Some("2027-01-05T10:00:00Z")
                ),
            ],
            notes: vec![],
        })
    );
}

#[test]
fn counts_disabled_buckets_and_empty_groups_are_notes() {
    let usage = ok(r#"[{"name":"G","buckets":[
        {"id":"c","name":"Count","remaining_amount":42,"reset_time":"2027-01-02T07:00:00Z"},
        {"id":"d","name":"Off","disabled":true,"remaining_fraction":0.5}]},
        {"name":"Shared pool","description":"Ask your administrator.","buckets":[]}]"#);
    assert_eq!(
        usage,
        CliUsage::Report(QuotaReport::NoMeters(vec![
            "G · Count: 42 remaining (resets 2027-01-02T07:00:00Z)".to_string(),
            "G · Off: disabled".to_string(),
            "Shared pool: Ask your administrator.".to_string(),
        ]))
    );
}

#[test]
fn errors_are_sorted_by_cause() {
    assert_eq!(
        failed("Error: Please sign in to view account usage. Launch the CLI without arguments to sign in."),
        CliUsage::SignedOut
    );
    assert!(matches!(
        failed("Error: no quota summary is available for this account"),
        CliUsage::Report(QuotaReport::NoMeters(_))
    ));
    assert_eq!(
        failed("Error: retrieving quota summary: timeout"),
        CliUsage::Failed
    );
    let unknown = Output {
        ok: true,
        stdout: "hello".to_string(),
        stderr: String::new(),
    };
    assert_eq!(parse(&unknown), CliUsage::Failed);
}
