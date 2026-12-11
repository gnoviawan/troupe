use super::rows;

#[test]
fn the_rows_pair_each_family_dark_then_light() {
    let all = rows("");
    assert_eq!(all.len(), 20);
    assert_eq!(
        (all[0].tokens.id, all[1].tokens.id),
        ("termul", "termul-light")
    );
    assert_eq!(all[1].family, "Troupe");
    let nord: Vec<&str> = rows("nord")
        .iter()
        .map(|r| r.tokens.name.as_str())
        .collect();
    assert_eq!(nord, ["Nord", "Nord Light"]);
}
