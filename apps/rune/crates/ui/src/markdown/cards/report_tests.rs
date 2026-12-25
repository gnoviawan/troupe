use super::*;

#[test]
fn a_number_in_brackets_links_the_source_it_counts_to() {
    let sources = [("One".to_owned(), "https://one.test/a".to_owned()), ("Two".to_owned(), String::new())];
    assert_eq!(cited("Fast [1].", &sources), "Fast [\\[1\\]](<https://one.test/a>).");
    for same in ["No address [2]", "No source [3]", "No number [x] [", "A link [1](https://b.test)", "[0]"] {
        assert_eq!(cited(same, &sources), same);
    }
}
