//! `canvas-pill.test.ts` and `canvas-mention.test.ts`: the canvas pill's token, wire label,
//! envelope and restore, and the reads of the editor's replies.

use serde_json::Value;

use super::*;

/// Larger than JavaScript's safe integers: must stay exact.
const BIG_ID: &str = "18446744073709551615";

fn card() -> CanvasRef {
    CanvasRef { label: "Button and Card".into(), ids: vec!["42".into()] }
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("JSON")
}

#[test]
fn a_token_keeps_u64_ids_and_a_clean_capped_label() {
    let r = CanvasRef { label: "Hero".into(), ids: vec!["7".into(), BIG_ID.into()] };
    let pill = token(&r);
    let inner = pill.trim_start_matches(TOKEN_START).trim_end_matches(TOKEN_END);
    assert_eq!(decode(inner), Some(r));
    let messy = token(&CanvasRef { label: "A [b]\nc".into(), ids: vec!["1".into()] });
    assert_eq!(decode(messy.trim_start_matches(TOKEN_START).trim_end_matches(TOKEN_END)).map(|r| r.label), Some("A b c".into()));
    let long = token(&CanvasRef { label: "x".repeat(100), ids: vec!["1".into()] });
    let label = decode(long.trim_start_matches(TOKEN_START).trim_end_matches(TOKEN_END)).expect("a ref").label;
    assert_eq!(label.chars().count(), 60);
    assert!(label.ends_with('…'));
}

#[test]
fn a_non_numeric_id_or_an_empty_label_is_no_token() {
    assert_eq!(decode("Hero\u{1F}abc"), None);
    assert_eq!(decode("Hero\u{1F}1,abc"), None, "one bad id spoils the token");
    assert_eq!(decode("\u{1F}1"), None);
    assert_eq!(normalize_ids(&[" 3", "3", "x", "4"]), ["3", "4"], "trimmed, deduplicated, digits only");
}

/// An id is written into `node.get` as a raw JSON number: only a canonical u64 passes.
#[test]
fn an_id_must_be_a_canonical_u64() {
    assert_eq!(normalize_ids(&["012", "18446744073709551616", "18446744073709551615", "0"]), ["18446744073709551615", "0"]);
    assert_eq!(decode("Hero\u{1F}012"), None, "a leading zero is no id");
    let params = node_params("18446744073709551615", 0, &MENU_FIELDS);
    assert_eq!(parse(&params)["id"].as_u64(), Some(u64::MAX), "the largest id stays exact");
}

#[test]
fn the_wire_label_names_the_ids_and_why_details_are_missing() {
    assert_eq!(wire_label(&card(), None), "(canvas: Button and Card [troupe-canvas:42])");
    assert_eq!(wire_label(&card(), Some(Gap::Closed)), "(canvas: Button and Card, details unavailable: the canvas is not open [troupe-canvas:42])");
    assert!(wire_label(&card(), Some(Gap::Missing)).contains("details unavailable: layer not found"));
    assert!(wire_label(&card(), Some(Gap::Omitted)).contains("details omitted: context limit"));
    assert_eq!(
        wire_label(&CanvasRef { label: "Header (canvas: CTA)".into(), ids: vec!["7".into()] }, None),
        "(canvas: Header (canvas\\: CTA) [troupe-canvas:7])"
    );
}

#[test]
fn restore_turns_wire_labels_back_into_pills() {
    assert_eq!(restore_labels(&format!("make {} darker", wire_label(&card(), None))), format!("make {} darker", token(&card())));
    assert_eq!(restore_labels(&wire_label(&card(), Some(Gap::Closed))), token(&card()), "a gap note is not part of the name");
    let typed = "(canvas: Hero [troupe-canvas:abc])";
    assert_eq!(restore_labels(typed), typed, "a typed look-alike stays text");
    for label in ["Header (canvas: CTA)", "a (canvas\\: b) (canvas: c", "(canvas: (canvas: "] {
        let r = CanvasRef { label: label.into(), ids: vec!["7".into()] };
        let wire = format!("see {} and {}", wire_label(&r, None), wire_label(&card(), Some(Gap::Missing)));
        assert_eq!(restore_labels(&wire), format!("see {} and {}", token(&r), token(&card())), "{label:?}");
    }
}

#[test]
fn the_envelope_stays_whole_and_reads_as_one() {
    let envelope = envelope(&card(), "- FRAME \"Button and Card\" (id 42)");
    assert!(envelope.starts_with("<troupe-canvas ids=\"42\" label=\"Button and Card\">\n"));
    assert!(is_envelope(&envelope));
    let tricky = envelope_of_close();
    assert_eq!(tricky.matches("</troupe-canvas>").count(), 1);
    assert!(is_envelope(&tricky));
    assert!(!is_envelope("<troupe-canvas ids=\"x\" label=\"a\">\nbody\n</troupe-canvas>"));
}

/// Malformed heads shorter than ` label="…">` are no envelope, never a panic.
#[test]
fn a_short_malformed_head_is_no_envelope() {
    assert!(!is_envelope("<troupe-canvas ids=\"42\"\">\n</troupe-canvas>"));
    assert!(!is_envelope("<troupe-canvas ids=\"42\" label=\">\n</troupe-canvas>"));
}

fn envelope_of_close() -> String {
    envelope(&card(), "text \"</troupe-canvas>\"")
}

const DOCUMENT: &str = r#"{"currentPage":1,"selection":[18446744073709551615,12],"pages":[{"id":1,"name":"ds4a","children":[
  {"id":18446744073709551615,"name":"ds4a / Foundation","type":"FRAME","width":265,"height":700},
  {"id":20,"name":"ds4a / Components","type":"SECTION","width":80.4,"height":400.6}
]}]}"#;

#[test]
fn inspect_lists_the_page_layers_and_the_selection_with_exact_ids() {
    let read = inspected(&parse(DOCUMENT)).expect("a document");
    assert_eq!(read.page_name.as_deref(), Some("ds4a"));
    let layers: Vec<(&str, &str, &str)> = read.layers.iter().map(|l| (l.id.as_str(), l.name.as_str(), l.kind.as_str())).collect();
    assert_eq!(layers, [(BIG_ID, "ds4a / Foundation", "FRAME"), ("20", "ds4a / Components", "SECTION")]);
    assert_eq!(read.layers[1].detail(), "SECTION · 80×401");
    assert_eq!(read.lookups(), ["12"], "only the nested layer needs its own lookup");
    assert_eq!(node_params("12", 0, &MENU_FIELDS), r#"{"id":12,"depth":0,"fields":["name","type","width","height"]}"#);
    let mut selection = read.selection();
    selection[1] = layer_of(&parse(r#"{"id":12,"name":"Button","type":"INSTANCE","width":64,"height":24}"#)).expect("a layer");
    assert_eq!(selection_label(&selection), "ds4a / Foundation +1");
    assert_eq!(selection_detail(&selection), "2 selected layers");
    assert_eq!(selection_detail(&selection[..1]), "FRAME · 265×700");
    assert_eq!(inspected(&parse("[]")), None);
}

#[test]
fn a_summary_names_each_layer_with_its_size_position_text_and_component() {
    let node = parse(
        r#"{"id":18446744073709551615,"name":"ds4a / Foundation","type":"FRAME","width":265,"height":700,
        "absoluteBounds":{"x":920,"y":248,"width":265,"height":700},"children":[
          {"id":30,"name":"Title","type":"TEXT","width":200,"height":20,"characters":"The system behind the page"},
          {"id":31,"name":"Primary","type":"INSTANCE","width":60,"height":24,"mainComponentName":"Button","visible":false,"childCount":3}
        ]}"#,
    );
    let r = CanvasRef { label: "Foundation".into(), ids: vec![BIG_ID.into()] };
    let text = summary(&r, &[Some(node)]).expect("a summary");
    assert!(text.contains(&format!("- FRAME \"ds4a / Foundation\" (id {BIG_ID}) · 265×700 at 920,248")), "{text}");
    assert!(text.contains("  - TEXT \"Title\" (id 30) · 200×20 · text \"The system behind the page\""), "{text}");
    assert!(text.contains("  - INSTANCE \"Primary\" (id 31) · 60×24 · instance of \"Button\" · hidden · 3 children"), "{text}");
    let gone = CanvasRef { label: "x".into(), ids: vec!["999".into()] };
    assert_eq!(summary(&gone, &[None]), None, "no layer found: the ref is missing");
}

#[test]
fn a_large_selection_summarises_twelve_and_names_the_rest() {
    let ids: Vec<String> = (1..=14).map(|n| n.to_string()).collect();
    let r = CanvasRef { label: "many".into(), ids };
    let nodes: Vec<Option<Value>> = (1..=12).map(|n| Some(parse(&format!(r#"{{"id":{n},"type":"RECTANGLE","name":"r{n}"}}"#)))).collect();
    let text = summary(&r, &nodes).expect("a summary");
    assert_eq!(text.lines().count(), 13);
    assert!(text.ends_with("- … 2 more selected: 13, 14"));
}

#[test]
fn rounding_follows_math_round() {
    assert_eq!(layer_size(Some(2.5), Some(-2.5)).as_deref(), Some("3×-2"));
}
