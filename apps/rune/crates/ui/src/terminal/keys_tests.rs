//! Enter's bytes: `\r`, or `\n` for pure Shift+Enter as `ConnectedTerminal.tsx:812-830` sends it.

use rune::{Key, KeyEvent, Mods};

use super::keys::encode;

fn enter(mods: Mods) -> Option<Vec<u8>> {
    encode(&KeyEvent { key: Key::Enter, mods }, false)
}

fn mods(shift: bool, ctrl: bool, alt: bool, cmd: bool, logo: bool) -> Mods {
    Mods { shift, ctrl, alt, cmd, logo }
}

#[test]
fn enter_sends_cr() {
    assert_eq!(enter(Mods::default()), Some(b"\r".to_vec()));
}

#[test]
fn shift_enter_sends_lf() {
    assert_eq!(enter(mods(true, false, false, false, false)), Some(b"\n".to_vec()));
}

#[test]
fn shift_enter_with_another_modifier_is_not_lf() {
    // Ctrl+Shift+Enter: off macOS `cmd` comes with `ctrl`; Cmd+Shift+Enter on macOS is `cmd` alone.
    assert_eq!(enter(mods(true, true, false, true, false)), Some(b"\r".to_vec()), "ctrl+shift");
    assert_eq!(enter(mods(true, false, false, true, true)), Some(b"\r".to_vec()), "cmd+shift");
    assert_eq!(enter(mods(true, false, false, false, true)), Some(b"\r".to_vec()), "super+shift");
    // Alt+Shift+Enter falls through to xterm's Enter with Alt: an Escape prefix and CR.
    assert_eq!(enter(mods(true, false, true, false, false)), Some(b"\x1b\r".to_vec()), "alt+shift");
    assert_eq!(enter(mods(false, false, true, false, false)), Some(b"\x1b\r".to_vec()), "alt");
}
