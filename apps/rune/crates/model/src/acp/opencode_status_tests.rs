//! `opencodeStatusLine`: a retry wins over compaction, a cleared notice says nothing, a retry
//! with a known time counts down, and the provider's error follows a middle dot (#2951).

use super::{Compaction, OpencodeNotice, opencode_detail};

const AT: f64 = 1_790_000_000_000.0;

fn notice(compaction: Option<Compaction>, retry_attempt: Option<f64>) -> OpencodeNotice {
    OpencodeNotice { compaction, retry_attempt, ..OpencodeNotice::default() }
}

#[test]
fn the_status_line_names_a_retry_before_compaction() {
    assert_eq!(notice(Some(Compaction::Started), Some(2.0)).status_line(0.0).as_deref(), Some("Retrying, attempt 2"));
    assert_eq!(notice(None, Some(1.5)).status_line(0.0).as_deref(), Some("Retrying, attempt 1.5"));
    assert_eq!(notice(Some(Compaction::Started), None).status_line(0.0).as_deref(), Some("Compacting context"));
    assert_eq!(notice(Some(Compaction::Failed), None).status_line(0.0).as_deref(), Some("Compaction failed"));
    assert_eq!(notice(None, None).status_line(0.0), None);
}

#[test]
fn a_retry_counts_down_in_whole_seconds_then_drops_the_countdown() {
    let n = OpencodeNotice { retry_at: Some(AT), ..notice(None, Some(1.0)) };
    assert_eq!(n.status_line(AT - 4200.0).as_deref(), Some("Retrying in 5s, attempt 1"));
    assert_eq!(n.status_line(AT - 1000.0).as_deref(), Some("Retrying in 1s, attempt 1"));
    assert_eq!(n.status_line(AT).as_deref(), Some("Retrying, attempt 1"));
    assert_eq!(n.status_line(AT + 3000.0).as_deref(), Some("Retrying, attempt 1"));
}

#[test]
fn the_provider_error_and_the_compaction_reason_are_shown() {
    let retry = OpencodeNotice { retry_at: Some(AT), retry_error: Some("Rate limit exceeded".into()), ..notice(None, Some(2.0)) };
    assert_eq!(retry.status_line(AT - 2000.0).as_deref(), Some("Retrying in 2s, attempt 2 \u{b7} Rate limit exceeded"));
    let auto = OpencodeNotice { compaction_reason: Some("auto".into()), ..notice(Some(Compaction::Started), None) };
    assert_eq!(auto.status_line(0.0).as_deref(), Some("Compacting context automatically"));
    let manual = OpencodeNotice { compaction_reason: Some("manual".into()), ..notice(Some(Compaction::Started), None) };
    assert_eq!(manual.status_line(0.0).as_deref(), Some("Compacting context"));
    let failed = OpencodeNotice { compaction_error: Some("context too large".into()), ..notice(Some(Compaction::Failed), None) };
    assert_eq!(failed.status_line(0.0).as_deref(), Some("Compaction failed \u{b7} context too large"));
}

#[test]
fn a_provider_error_is_kept_to_one_short_line() {
    assert_eq!(opencode_detail(Some("  line one\n\tline two  ")).as_deref(), Some("line one line two"));
    assert_eq!(opencode_detail(Some("   ")), None);
    assert_eq!(opencode_detail(None), None);
    let long = opencode_detail(Some(&"x".repeat(500))).expect("clipped");
    assert_eq!(long.chars().count(), 120);
    assert!(long.ends_with('\u{2026}'));
}

#[test]
fn the_countdown_wakes_at_each_turnover_until_the_retry_time() {
    let n = OpencodeNotice { retry_at: Some(AT), ..notice(None, Some(1.0)) };
    assert_eq!(n.next_tick_ms(AT - 2500.0), Some(500.0));
    assert_eq!(n.next_tick_ms(AT - 2000.0), Some(1000.0));
    assert_eq!(n.next_tick_ms(AT), None);
    assert_eq!(notice(Some(Compaction::Started), None).next_tick_ms(0.0), None);
}
