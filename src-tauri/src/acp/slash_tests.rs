use super::*;

/// Every character JavaScript's `trim` takes away.
const JS_SPACES: &str = "\t\n\u{b}\u{c}\r \u{a0}\u{1680}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";

#[test]
fn a_command_is_one_after_any_white_space_an_agent_skips() {
    for space in JS_SPACES.chars().chain(['\u{1c}', '\u{1f}', '\u{85}']) {
        let text = format!("{space}/plugin{space}install tea");
        let code = space.escape_unicode();
        assert!(is_command(&text), "{code}");
        assert_eq!(command_name(&text), Some("plugin"), "{code}");
        assert_eq!(words(&text).nth(1), Some("install"), "{code}");
    }
}

#[test]
fn another_ais_command_is_no_command_and_its_other_texts_stay() {
    for text in ["/plugin install tea", "\u{feff}/plugin install tea", " \n/"] {
        let sent = no_command(text.to_string());
        assert!(!is_command(&sent), "{sent:?}");
        assert!(sent.ends_with(text), "{sent:?}");
    }
    for text in ["", "Fix a/b", "See\n/plugin install tea"] {
        assert_eq!(no_command(text.to_string()), text);
    }
}

#[test]
fn a_slash_alone_names_no_command() {
    for text in ["/", "/ plugin", "plugin", ""] {
        assert_eq!(command_name(text), None, "{text:?}");
    }
}

#[test]
fn a_command_is_whole_when_something_ends_its_name() {
    for text in ["/plugin ", " /plugin\ninstall", "/plugin\u{feff}"] {
        assert!(has_whole_command(text), "{text:?}");
    }
    for text in ["", "/", "/ ", "/plugin", "a /plugin "] {
        assert!(!has_whole_command(text), "{text:?}");
    }
}
