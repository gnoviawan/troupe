//! What a key sends to the PTY, as xterm.js's `evaluateKeyboardEvent` encodes it: printable
//! text as typed, Ctrl with a letter as its control byte, Alt as an Escape prefix, and the
//! cursor, editing and function keys as their VT sequences, in application mode where the
//! program asked for it (`DECCKM`). `keys_xterm_tests.rs` compares every key with xterm.js.

use rune::{Key, KeyEvent, KeyPlatform};

/// The xterm modifier parameter (`1 + shift + 2*alt + 4*ctrl + 8*meta`), or None with none held.
fn modifier(e: &KeyEvent) -> Option<u8> {
    let m = e.mods;
    let n = u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl) + 8 * u8::from(m.logo);
    (n > 0).then_some(n + 1)
}

/// `CSI 1;m X` with modifiers, else `CSI X`, or `SS3 X` in application mode.
fn cursor(modifier: Option<u8>, app: bool, x: char) -> Vec<u8> {
    match modifier {
        Some(m) => format!("\x1b[1;{m}{x}").into_bytes(),
        None if app => format!("\x1bO{x}").into_bytes(),
        None => format!("\x1b[{x}").into_bytes(),
    }
}

/// `CSI n ~`, or `CSI n;m ~` with modifiers.
fn tilde(modifier: Option<u8>, n: u8) -> Vec<u8> {
    match modifier {
        Some(m) => format!("\x1b[{n};{m}~").into_bytes(),
        None => format!("\x1b[{n}~").into_bytes(),
    }
}

/// The control byte Ctrl alone turns `c` into. `@`, `^`, `_` and `?` need Shift on a US keyboard;
/// a layout that types them without it sends the byte a terminal keyboard does.
fn control(c: char) -> Option<u8> {
    match c.to_ascii_lowercase() {
        c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
        '@' | ' ' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '/' | '7' => Some(0x1f),
        '8' | '?' => Some(0x7f),
        _ => None,
    }
}

/// The control byte of Ctrl+Shift with the key that types `c`: only `^@`, `^^` and `^_`. A letter
/// has none, so Ctrl+Shift+C or +D never interrupts a program or ends the shell.
fn control_shift(c: char) -> Option<u8> {
    match c {
        '@' | '2' => Some(0),
        '^' | '6' => Some(0x1e),
        '_' | '-' => Some(0x1f),
        _ => None,
    }
}

/// What a key that types `c` sends with Ctrl held.
fn control_chord(c: char, shift: bool, alt: bool, mac: bool) -> Option<Vec<u8>> {
    match (alt, shift) {
        // Option with Ctrl is no chord of the terminal's on a Mac.
        (true, false) if mac => None,
        (true, true) if mac => control_shift(c).map(|b| vec![b]),
        // Only a letter and Space keep their control byte under Alt.
        (true, _) if c.is_ascii_alphabetic() || c == ' ' => Some(vec![0x1b, control(c)?]),
        (true, _) => Some(format!("\x1b{c}").into_bytes()),
        (false, true) => control_shift(c).map(|b| vec![b]),
        (false, false) => control(c).map(|b| vec![b]),
    }
}

/// What a key does with the clipboard or the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Copy,
    Paste,
    SelectAll,
}

/// ⌘ (Ctrl off macOS) with C copies, with V pastes and with A selects everything, as React's
/// clipboard keys do, also with Shift held as in other terminals. On macOS, Ctrl with them is the
/// program's. Off macOS, Shift+Insert pastes and Ctrl+Insert copies, which a browser does for React.
pub fn clip(e: &KeyEvent) -> Option<Clip> {
    clip_on(e, KeyPlatform::current() == KeyPlatform::Mac)
}

pub(super) fn clip_on(e: &KeyEvent, mac: bool) -> Option<Clip> {
    let m = e.mods;
    if m.alt {
        return None;
    }
    match e.key {
        Key::Command(c) if (if mac { m.logo } else { m.ctrl }) => match c.to_ascii_lowercase() {
            'c' => Some(Clip::Copy),
            'v' => Some(Clip::Paste),
            'a' => Some(Clip::SelectAll),
            _ => None,
        },
        Key::Insert if !mac && !m.logo => match (m.shift, m.ctrl) {
            (true, false) => Some(Clip::Paste),
            (false, true) => Some(Clip::Copy),
            _ => None,
        },
        _ => None,
    }
}

/// The bytes `e` sends, or None for a key the terminal leaves to the app.
pub fn encode(e: &KeyEvent, application_cursor: bool) -> Option<Vec<u8>> {
    encode_on(e, application_cursor, KeyPlatform::current() == KeyPlatform::Mac)
}

pub(super) fn encode_on(e: &KeyEvent, application_cursor: bool, mac: bool) -> Option<Vec<u8>> {
    let m = e.mods;
    // ⌘ on macOS, the Windows or Super key elsewhere. Not `cmd`: a browser reports that for Ctrl
    // too, also on a Mac.
    let meta = m.logo;
    let held = modifier(e);
    let esc = |mut bytes: Vec<u8>| {
        if m.alt {
            bytes.insert(0, 0x1b);
        }
        bytes
    };
    Some(match &e.key {
        // ⌘ and Super chords are the app's or the desktop's, but for the three bytes that xterm.js
        // sends for Ctrl+Shift whatever else is held.
        Key::Text(_) | Key::Command(_) if meta && !(m.ctrl && m.shift) => return None,
        // Ctrl+Alt is AltGr on Windows: Rune delivers what it typed as text (`@` on a German
        // layout), and Ctrl+Alt+letter as a command.
        Key::Text(t) if m.ctrl && m.alt && !meta && !mac && t != " " => t.as_bytes().to_vec(),
        Key::Text(t) if m.ctrl => control_chord(t.chars().next()?, m.shift, m.alt && !meta, mac)?,
        Key::Command(c) if m.ctrl => control_chord(*c, m.shift, m.alt && !meta, mac)?,
        Key::Command(_) => return None,
        // Option types a character on a Mac.
        Key::Text(t) if mac => t.as_bytes().to_vec(),
        Key::Text(t) => esc(t.as_bytes().to_vec()),
        // Pure Shift+Enter is LF, the byte Ctrl+J sends, so a multiline TUI tells it from a submit
        // (`ConnectedTerminal.tsx:812-830`). With Ctrl/Cmd/Alt/Super held it is Enter as xterm sends
        // it, so ⌘/Ctrl+⇧+Enter stay the app's. React also skips it while an IME composes; Rune's
        // `KeyEvent` carries no composition state, so that guard has nothing to test.
        Key::Enter if m.shift && !m.ctrl && !m.cmd && !m.alt && !m.logo => vec![b'\n'],
        Key::Enter => esc(vec![b'\r']),
        Key::Backspace if m.ctrl => esc(vec![0x08]),
        Key::Backspace => esc(vec![0x7f]),
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => vec![b'\t'],
        Key::Escape => esc(vec![0x1b]),
        Key::Up | Key::Down | Key::Right | Key::Left if meta => return None,
        Key::Up => cursor(held, application_cursor, 'A'),
        Key::Down => cursor(held, application_cursor, 'B'),
        Key::Right => cursor(held, application_cursor, 'C'),
        Key::Left => cursor(held, application_cursor, 'D'),
        Key::Home => cursor(held, application_cursor, 'H'),
        Key::End => cursor(held, application_cursor, 'F'),
        // Shift+Insert pastes and Ctrl+Insert copies.
        Key::Insert if m.shift || m.ctrl => return None,
        Key::Insert => tilde(None, 2),
        Key::Delete => tilde(held, 3),
        // Shift pages the scrollback.
        Key::PageUp | Key::PageDown if m.shift => return None,
        Key::PageUp => tilde(held.filter(|_| m.ctrl), 5),
        Key::PageDown => tilde(held.filter(|_| m.ctrl), 6),
        Key::Function(n @ 1..=4) => match held {
            Some(m) => format!("\x1b[1;{m}{}", (b'P' + n - 1) as char).into_bytes(),
            None => format!("\x1bO{}", (b'P' + n - 1) as char).into_bytes(),
        },
        Key::Function(n @ 5..=12) => tilde(held, [15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]),
        _ => return None,
    })
}
