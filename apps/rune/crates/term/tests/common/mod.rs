//! Compares a [`Term`] with a dump of an xterm.js terminal (`tools/parity/depth/term-dump.ts`).

use serde_json::Value;
use troupe_term::{Cell, Color, Term};

fn color(c: Color) -> Value {
    match c {
        Color::Default => Value::from("d"),
        Color::Indexed(i) => Value::from(i),
        Color::Rgb(r, g, b) => Value::from(format!("#{r:02x}{g:02x}{b:02x}")),
    }
}

fn cell(c: &Cell) -> Value {
    serde_json::json!([c.text(), c.width, color(c.style.fg), color(c.style.bg), c.style.flags.0])
}

fn blank(v: &Value) -> bool {
    *v == serde_json::json!(["", 1, "d", "d", 0])
}

fn modes(term: &Term) -> Value {
    let m = term.modes();
    let mouse = match m.mouse {
        troupe_term::MouseProtocol::None => "none",
        troupe_term::MouseProtocol::X10 => "x10",
        troupe_term::MouseProtocol::Vt200 => "vt200",
        troupe_term::MouseProtocol::Drag => "drag",
        troupe_term::MouseProtocol::Any => "any",
    };
    serde_json::json!({
        "applicationCursorKeysMode": m.application_cursor_keys,
        "applicationKeypadMode": m.application_keypad,
        "bracketedPasteMode": m.bracketed_paste,
        "insertMode": m.insert,
        "mouseTrackingMode": mouse,
        "originMode": m.origin,
        "reverseWraparoundMode": m.reverse_wraparound,
        "sendFocusMode": m.send_focus,
        "synchronizedOutputMode": m.synchronized_output,
        "wraparoundMode": m.wraparound,
    })
}

/// Every difference between the terminal and one checkpoint's dump, one line each.
pub fn diff(term: &Term, want: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let buffer = if term.alt_screen() { "alternate" } else { "normal" };
    if want["buffer"] != buffer {
        out.push(format!("buffer {buffer}, want {}", want["buffer"]));
    }
    let c = term.cursor();
    let cursor = serde_json::json!([c.col, c.row]);
    if want["cursor"] != cursor {
        out.push(format!("cursor {cursor}, want {}", want["cursor"]));
    }
    if want["cursorHidden"] != !c.visible {
        out.push(format!("cursor hidden {}, want {}", !c.visible, want["cursorHidden"]));
    }
    let shape = c.shape.map(|s| format!("{s:?}").to_lowercase());
    if want["cursorStyle"] != serde_json::json!(shape) || want["cursorBlink"] != serde_json::json!(c.blink) {
        out.push(format!("cursor style {shape:?} blink {:?}, want {} {}", c.blink, want["cursorStyle"], want["cursorBlink"]));
    }
    let mut got_modes = modes(term);
    let want_modes = &want["modes"];
    got_modes["mouseTrackingMode"] = Value::from(got_modes["mouseTrackingMode"].as_str().unwrap_or(""));
    for (k, v) in got_modes.as_object().into_iter().flatten() {
        if want_modes[k] != *v {
            out.push(format!("mode {k} {v}, want {}", want_modes[k]));
        }
    }
    let lines = want["lines"].as_array().expect("lines");
    if lines.len() != term.lines().len() {
        out.push(format!("{} lines, want {}", term.lines().len(), lines.len()));
    }
    for (y, (line, want_line)) in term.lines().iter().zip(lines).enumerate() {
        if want_line["wrapped"] != line.wrapped {
            out.push(format!("line {y} wrapped {}, want {}", line.wrapped, want_line["wrapped"]));
        }
        let mut cells: Vec<Value> = line.cells.iter().map(cell).collect();
        while cells.last().is_some_and(blank) {
            cells.pop();
        }
        let want_cells = want_line["cells"].as_array().expect("cells");
        for x in 0..cells.len().max(want_cells.len()) {
            let got = cells.get(x).cloned().unwrap_or(serde_json::json!(["", 1, "d", "d", 0]));
            let exp = want_cells.get(x).cloned().unwrap_or(serde_json::json!(["", 1, "d", "d", 0]));
            if got != exp {
                out.push(format!("line {y} col {x}: {got}, want {exp}"));
            }
        }
    }
    out
}
