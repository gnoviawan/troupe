use super::super::{Finding, FindingAbout, FindingKind, Found};
use super::Looks;

fn found(kinds: &[FindingKind]) -> Found {
    let finding = |kind: &FindingKind| Finding {
        kind: *kind,
        about: FindingAbout::To,
        value: Some("rani@shop.example".into()),
        says: "New here: rani@shop.example.".into(),
    };
    Found {
        findings: kinds.iter().map(finding).collect(),
        ..Found::default()
    }
}

#[test]
fn the_log_has_one_line_for_each_day_with_counts_alone() {
    use FindingKind::{Alike, New};
    let looks = Looks::default();
    assert_eq!(looks.count(5, &found(&[])), None);
    assert_eq!(looks.count(5, &found(&[Alike, New, New])), None);
    assert_eq!(looks.count(5, &found(&[New])), None);
    let line = looks.count(6, &found(&[]));
    assert_eq!(
        line.as_deref(),
        Some("3 requests looked into that day, 2 with something strange [Alike 1, New 2]")
    );
    assert_eq!(looks.count(6, &found(&[New])), None);
    let line = looks.count(9, &found(&[]));
    assert_eq!(
        line.as_deref(),
        Some("2 requests looked into that day, 1 with something strange [New 1]")
    );
}
