use crate::Rope;
use crate::highlight::{Highlights, Tag, language_for_path, whole};

fn tags(spans: &[(std::ops::Range<usize>, Tag)], line: &str) -> Vec<(String, Tag)> {
    spans.iter().map(|(r, t)| (line[r.clone()].to_owned(), *t)).collect()
}

#[test]
fn languages_follow_the_react_editors_map() {
    assert_eq!(language_for_path("src/main.rs"), Some("rust"));
    assert_eq!(language_for_path("a/b.TSX"), Some("typescript"));
    assert_eq!(language_for_path("styles.scss"), Some("css"));
    assert_eq!(language_for_path("README.md"), Some("markdown"));
    assert_eq!(language_for_path("Page.astro"), Some("astro"));
    assert_eq!(language_for_path("a/b.ASTRO"), Some("astro"));
    assert_eq!(language_for_path("go.mod"), None);
    assert_eq!(language_for_path("main.go"), None);
    assert_eq!(language_for_path(".env"), None);
}

#[test]
fn rust_tokens_get_codemirrors_styles() {
    let line = "fn add(a: i32) -> i32 { a + 1 } // sum";
    let spans = &whole("x.rs", line)[0];
    let got = tags(spans, line);
    assert!(got.contains(&("fn".to_owned(), Tag::Keyword)), "{got:?}");
    assert!(got.contains(&("1".to_owned(), Tag::Number)), "{got:?}");
    assert!(got.contains(&("// sum".to_owned(), Tag::Comment)), "{got:?}");
}

#[test]
fn a_chunk_sees_a_comment_opened_above_it() {
    let mut text = String::from("/* open\n");
    for _ in 0..10 {
        text.push_str("still comment\n");
    }
    text.push_str("*/ fn x() {}\n");
    let rope = Rope::from_str(&text);
    let mut h = Highlights::for_path("a.rs");
    let spans = h.chunk(&rope, 5..8).to_vec();
    assert_eq!(spans.len(), 3);
    assert_eq!(tags(&spans[0], "still comment"), [("still comment".to_owned(), Tag::Comment)]);
}

#[test]
fn plain_files_have_no_spans() {
    let rope = Rope::from_str("package main\n");
    let mut h = Highlights::for_path("main.go");
    assert!(h.chunk(&rope, 0..1).is_empty());
    assert_eq!(h.language(), None);
}

#[test]
fn files_react_names_a_language_for_but_loads_no_grammar_for_draw_plain() {
    // `detectLanguage` maps these, `loadLanguage` returns null for them: xml and svg, shell, go, toml.
    for path in ["a.xml", "logo.svg", "run.sh", "run.bash", "main.go", "Cargo.toml"] {
        assert_eq!(language_for_path(path), None, "{path}");
        assert!(whole(path, "x = 1\n")[0].is_empty(), "{path}");
    }
}

#[test]
fn astro_colours_its_script_and_its_markup() {
    let text = "---\nconst title = \"Hi\" // note\n---\n<h1 class=\"big\">{title}</h1>\n";
    let lines = whole("Page.astro", text);
    let script = tags(&lines[1], "const title = \"Hi\" // note");
    assert!(script.contains(&("const".to_owned(), Tag::Keyword)), "{script:?}");
    assert!(script.contains(&("\"Hi\"".to_owned(), Tag::String)), "{script:?}");
    assert!(script.contains(&("// note".to_owned(), Tag::Comment)), "{script:?}");
    let markup = tags(&lines[3], "<h1 class=\"big\">{title}</h1>");
    assert!(markup.iter().any(|(t, tag)| t == "h1" && *tag == Tag::TagName), "{markup:?}");
    assert!(markup.iter().any(|(t, tag)| t == "class" && *tag == Tag::AttributeName), "{markup:?}");
}
