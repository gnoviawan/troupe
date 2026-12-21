/**
 * Keys for the `Kbd` chip: one key or a combo, drawn for the platform.
 *
 * `mod` is the primary modifier: ⌘ on a Mac, Ctrl elsewhere. `ctrl` is the
 * Control key itself (⌃ on a Mac). A combo can be an array (`['mod', 'k']`), a
 * `+` string (`'mod+shift+p'`), or a label `formatKeyForDisplay` already
 * made for this platform (`'⇧⌘P'`, `'Ctrl+Shift+P'`), so callers that hold a
 * display label pass it as it is.
 *
 * Each key comes back with what is drawn and what a screen reader says
 * ("Command Shift P"). The Rune client mirrors this table in
 * `apps/rune/crates/ui/src/base/kbd.rs`.
 */

import { isMac } from './platform'

export type KbdPlatform = 'mac' | 'other'

export interface KbdKey {
  /** What the chip draws. */
  label: string
  /** What a screen reader says. */
  spoken: string
  /** A one-character symbol (⌘ ⇧ ↵ ↑), drawn a touch larger. */
  glyph: boolean
}

interface Named {
  mac: string
  other: string
  spoken: [mac: string, other: string]
}

const NAMED: Record<string, Named> = {
  mod: { mac: '⌘', other: 'Ctrl', spoken: ['Command', 'Control'] },
  cmd: { mac: '⌘', other: '⌘', spoken: ['Command', 'Command'] },
  ctrl: { mac: '⌃', other: 'Ctrl', spoken: ['Control', 'Control'] },
  alt: { mac: '⌥', other: 'Alt', spoken: ['Option', 'Alt'] },
  shift: { mac: '⇧', other: 'Shift', spoken: ['Shift', 'Shift'] },
  enter: { mac: '↵', other: 'Enter', spoken: ['Return', 'Enter'] },
  esc: { mac: 'Esc', other: 'Esc', spoken: ['Escape', 'Escape'] },
  tab: { mac: 'Tab', other: 'Tab', spoken: ['Tab', 'Tab'] },
  space: { mac: 'Space', other: 'Space', spoken: ['Space', 'Space'] },
  backspace: { mac: '⌫', other: 'Backspace', spoken: ['Delete', 'Backspace'] },
  delete: { mac: '⌦', other: 'Del', spoken: ['Forward delete', 'Delete'] },
  up: { mac: '↑', other: '↑', spoken: ['Up arrow', 'Up arrow'] },
  down: { mac: '↓', other: '↓', spoken: ['Down arrow', 'Down arrow'] },
  left: { mac: '←', other: '←', spoken: ['Left arrow', 'Left arrow'] },
  right: { mac: '→', other: '→', spoken: ['Right arrow', 'Right arrow'] },
  pageup: { mac: 'PgUp', other: 'PgUp', spoken: ['Page up', 'Page up'] },
  pagedown: { mac: 'PgDn', other: 'PgDn', spoken: ['Page down', 'Page down'] },
  home: { mac: 'Home', other: 'Home', spoken: ['Home', 'Home'] },
  end: { mac: 'End', other: 'End', spoken: ['End', 'End'] }
}

/** Other spellings of the same key, including the glyphs a display label uses. */
const ALIAS: Record<string, string> = {
  command: 'cmd',
  meta: 'cmd',
  '⌘': 'cmd',
  control: 'ctrl',
  '⌃': 'ctrl',
  option: 'alt',
  opt: 'alt',
  '⌥': 'alt',
  '⇧': 'shift',
  return: 'enter',
  '↵': 'enter',
  '⏎': 'enter',
  escape: 'esc',
  del: 'delete',
  '⌫': 'backspace',
  '⌦': 'delete',
  arrowup: 'up',
  uparrow: 'up',
  '↑': 'up',
  arrowdown: 'down',
  downarrow: 'down',
  '↓': 'down',
  arrowleft: 'left',
  leftarrow: 'left',
  '←': 'left',
  arrowright: 'right',
  rightarrow: 'right',
  '→': 'right',
  pgup: 'pageup',
  pgdn: 'pagedown'
}

/** Spoken names for punctuation a screen reader might skip. */
const SPOKEN: Record<string, string> = {
  '.': 'Period',
  ',': 'Comma',
  '/': 'Slash',
  '\\': 'Backslash',
  '?': 'Question mark',
  '[': 'Left bracket',
  ']': 'Right bracket',
  '-': 'Minus',
  '+': 'Plus',
  '=': 'Equals',
  ';': 'Semicolon',
  "'": 'Quote',
  '`': 'Backtick'
}

/** Mac modifier glyphs a display label runs together ("⇧⌘P"). */
const MAC_GLYPHS = new Set(['⌃', '⌥', '⇧', '⌘'])

/** The current platform: "mac" on macOS, "other" on Windows and Linux. */
export function currentKbdPlatform(): KbdPlatform {
  return isMac ? 'mac' : 'other'
}

/**
 * Split a combo into its keys. `'mod+k'` and `'Ctrl+K'` split on `+`;
 * `'⇧⌘P'` splits its leading modifier glyphs off the key. A lone `+` stays
 * a key.
 */
export function splitKbdKeys(keys: string | readonly string[]): string[] {
  if (typeof keys !== 'string') return keys.map((key) => key.trim()).filter((key) => key !== '')
  const text = keys.trim()
  if (text === '') return []
  if (text.length > 1 && text.includes('+')) {
    return text
      .split('+')
      .map((key) => key.trim())
      .filter((key) => key !== '')
  }
  const parts: string[] = []
  let rest = text
  while (rest.length > 1 && MAC_GLYPHS.has(rest[0] ?? '')) {
    parts.push(rest[0] ?? '')
    rest = rest.slice(1)
  }
  parts.push(rest)
  return parts
}

/** One key as the chip draws it and a screen reader says it. */
export function describeKbdKey(raw: string, platform: KbdPlatform): KbdKey {
  const key = raw.trim()
  const lower = key.toLowerCase()
  const named = NAMED[ALIAS[lower] ?? ALIAS[key] ?? lower]
  if (named) {
    const mac = platform === 'mac'
    const label = mac ? named.mac : named.other
    return { label, spoken: named.spoken[mac ? 0 : 1], glyph: [...label].length === 1 }
  }
  // A single letter reads as a capital, as it is printed on the key.
  const label = key.length === 1 ? key.toUpperCase() : key
  return { label, spoken: SPOKEN[key] ?? label, glyph: false }
}

/** Every key of a combo, described for `platform`. */
export function describeKbdKeys(keys: string | readonly string[], platform: KbdPlatform): KbdKey[] {
  return splitKbdKeys(keys).map((key) => describeKbdKey(key, platform))
}
