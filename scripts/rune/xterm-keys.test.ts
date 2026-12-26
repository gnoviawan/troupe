import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { XTERM_KEYS_FILE, xtermKeys } from './xterm-keys'

it('the recorded xterm.js keys are what the installed xterm.js sends', () => {
  // Out of date: run `bun scripts/rune/xterm-keys.ts`, then the Rune terminal tests.
  expect(readFileSync(XTERM_KEYS_FILE, 'utf8')).toBe(xtermKeys())
})
