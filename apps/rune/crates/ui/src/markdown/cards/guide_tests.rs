//! The guide agents read (`read_cards_guide` of the host) against what draws here: every
//! component and function with its arguments in order, and examples without a problem.

use openui_lang::{Library, parse};

use super::{LIBRARY, TOOL};

macro_rules! guide {
    ($topic:literal) => {
        include_str!(concat!("../../../../../../../src-tauri/resources/cards-guide/", $topic, ".md"))
    };
}

/// The arguments in the brackets of `name`'s line, in order.
fn listed(guide: &str, name: &str) -> Option<Vec<String>> {
    let line = guide.lines().find_map(|line| line.strip_prefix(&format!("- `{name}(")))?;
    let (mut depth, mut part, mut parts) = (0, String::new(), Vec::new());
    for c in line.chars() {
        match c {
            ')' if depth == 0 => break,
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    parts.push(part);
    let name = |part: &String| part.split([':', '?']).next().unwrap_or_default().trim().to_owned();
    Some(parts.iter().map(name).filter(|name| !name.is_empty()).collect())
}

fn names(json: &str, of: &str) -> Vec<String> {
    let list: serde_json::Value = serde_json::from_str(json).expect("the bundled list parses");
    list.pointer(of).and_then(|names| names.as_object()).expect(of).keys().cloned().collect()
}

#[test]
fn the_guide_lists_every_component_and_function_with_its_arguments() {
    let check = |guide: &str, library: &Library, names: Vec<String>, at: &str| {
        for name in names {
            let params = library.component(&name).unwrap_or_else(|| panic!("{name} is known"));
            let params: Vec<String> = params.params.iter().map(|param| param.name.clone()).collect();
            assert_eq!(listed(guide, &format!("{at}{name}")), Some(params), "{at}{name}");
        }
    };
    check(guide!("tool"), &TOOL, names(include_str!("tool.json"), "/components"), "");
    check(guide!("report"), &LIBRARY, names(include_str!("library.json"), "/components"), "");
    let tool: serde_json::Value = serde_json::from_str(include_str!("tool.json")).expect("the bundled list parses");
    for name in names(include_str!("tool.json"), "/schema/functions") {
        let params = tool["schema"]["functions"][&name]["params"]["properties"].as_object().expect("its arguments");
        let mut found = listed(guide!("functions"), &format!("@{name}")).unwrap_or_else(|| panic!("@{name} is listed"));
        let mut params: Vec<String> = params.keys().cloned().collect();
        // The list may read back sorted, so this checks the names alone.
        found.sort();
        params.sort();
        assert_eq!(found, params, "@{name}");
    }
}

#[test]
fn the_guides_examples_have_no_problem() {
    for (guide, library) in [(guide!("SKILL"), &TOOL), (guide!("tool"), &TOOL), (guide!("report"), &LIBRARY)] {
        let examples: Vec<&str> = guide.split("```openui\n").skip(1).filter_map(|rest| rest.split("```").next()).collect();
        assert!(!examples.is_empty());
        for example in examples {
            let problems: Vec<String> = parse(example, library).errors.iter().map(|p| format!("{}: {}", p.code, p.message)).collect();
            assert_eq!(problems, Vec::<String>::new(), "{example}");
        }
    }
}
