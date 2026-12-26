/**
 * Writes what xterm.js sends for each key and modifier, which the Rune terminal's encoder is
 * compared with (`apps/rune/crates/ui/src/terminal/keys_xterm_tests.rs`). Run it again after an
 * xterm.js update: `bun scripts/rune/xterm-keys.ts`.
 */
import { writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { evaluateKeyboardEvent } from '../../node_modules/@xterm/xterm/src/common/input/Keyboard'

const SEND_KEY = 0
/** Key codes of the US layout: `[key code, key, key with Shift, code]`. */
const keys: [number, string, string, string][] = [
  ...Array.from('abcdefghijklmnopqrstuvwxyz').map((c): [number, string, string, string] => {
    const upper = c.toUpperCase()
    return [upper.charCodeAt(0), c, upper, `Key${upper}`]
  }),
  ...Array.from(')!@#$%^&*(').map((shifted, n): [number, string, string, string] => [
    48 + n,
    String(n),
    shifted,
    `Digit${n}`
  ]),
  [186, ';', ':', 'Semicolon'],
  [187, '=', '+', 'Equal'],
  [188, ',', '<', 'Comma'],
  [189, '-', '_', 'Minus'],
  [190, '.', '>', 'Period'],
  [191, '/', '?', 'Slash'],
  [192, '`', '~', 'Backquote'],
  [219, '[', '{', 'BracketLeft'],
  [220, '\\', '|', 'Backslash'],
  [221, ']', '}', 'BracketRight'],
  [222, "'", '"', 'Quote'],
  [32, ' ', ' ', 'Space'],
  ...Object.entries({
    Backspace: 8,
    Tab: 9,
    Enter: 13,
    Escape: 27,
    PageUp: 33,
    PageDown: 34,
    End: 35,
    Home: 36,
    ArrowLeft: 37,
    ArrowUp: 38,
    ArrowRight: 39,
    ArrowDown: 40,
    Insert: 45,
    Delete: 46
  }).map(([name, code]): [number, string, string, string] => [code, name, name, name]),
  ...Array.from({ length: 12 }, (_, n): [number, string, string, string] => {
    const name = `F${n + 1}`
    return [112 + n, name, name, name]
  })
]

function sent(
  [keyCode, plain, shifted, code]: (typeof keys)[number],
  held: number,
  app: boolean,
  mac: boolean
): string | null {
  const [shiftKey, altKey, ctrlKey, metaKey] = [1, 2, 4, 8].map((bit) => (held & bit) !== 0)
  const key = shiftKey ? shifted : plain
  const event = { type: 'keydown', keyCode, key, code, shiftKey, altKey, ctrlKey, metaKey }
  const result = evaluateKeyboardEvent(event as never, app, mac, false)
  if (result.type !== SEND_KEY) return null
  // A character xterm.js leaves to the browser arrives as a key press and is sent as typed.
  if (result.key === undefined && key.length === 1 && !altKey && !ctrlKey && !metaKey) return key
  return result.key ?? null
}

/** One JSON line per key, platform and cursor mode. */
export function xtermKeys(): string {
  const lines = [false, true].flatMap((mac) =>
    [false, true].flatMap((app) =>
      keys.map((key) => {
        const outputs = Array.from({ length: 16 }, (_, held) => sent(key, held, app, mac))
        return JSON.stringify({ mac, app, key: key[1], shifted: key[2], sent: outputs })
      })
    )
  )
  return `${lines.join('\n')}\n`
}

export const XTERM_KEYS_FILE = new URL(
  '../../apps/rune/crates/ui/src/terminal/xterm_keys.jsonl',
  import.meta.url
)

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  writeFileSync(XTERM_KEYS_FILE, xtermKeys())
}
