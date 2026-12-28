import { describe, expect, it } from 'vitest'
import { describeKbdKey, describeKbdKeys, splitKbdKeys } from './kbd-keys'

const labels = (keys: string | readonly string[], platform: 'mac' | 'other') =>
  describeKbdKeys(keys, platform).map((key) => key.label)

describe('splitKbdKeys', () => {
  it('splits + combos, glyph labels and arrays', () => {
    expect(splitKbdKeys('mod+shift+p')).toEqual(['mod', 'shift', 'p'])
    expect(splitKbdKeys('Ctrl+Shift+P')).toEqual(['Ctrl', 'Shift', 'P'])
    expect(splitKbdKeys('⇧⌘P')).toEqual(['⇧', '⌘', 'P'])
    expect(splitKbdKeys(['up', ' down '])).toEqual(['up', 'down'])
  })

  it('keeps a lone + and a lone glyph as one key', () => {
    expect(splitKbdKeys('+')).toEqual(['+'])
    expect(splitKbdKeys('⌘')).toEqual(['⌘'])
    expect(splitKbdKeys('  ')).toEqual([])
  })
})

describe('describeKbdKeys', () => {
  it('draws mod, alt, shift and enter for each platform', () => {
    expect(labels(['mod', 'alt', 'shift', 'enter'], 'mac')).toEqual(['⌘', '⌥', '⇧', '↵'])
    expect(labels(['mod', 'alt', 'shift', 'enter'], 'other')).toEqual([
      'Ctrl',
      'Alt',
      'Shift',
      'Enter'
    ])
  })

  it('keeps ctrl as the Control key on a Mac', () => {
    expect(labels('ctrl+c', 'mac')).toEqual(['⌃', 'C'])
  })

  it('redraws a formatter label for the same platform', () => {
    expect(labels('⇧⌘P', 'mac')).toEqual(['⇧', '⌘', 'P'])
    expect(labels('Ctrl+Shift+P', 'other')).toEqual(['Ctrl', 'Shift', 'P'])
  })

  it('marks one-character symbols as glyphs and spells keys out', () => {
    expect(describeKbdKey('mod', 'mac')).toEqual({ label: '⌘', spoken: 'Command', glyph: true })
    expect(describeKbdKey('mod', 'other')).toEqual({
      label: 'Ctrl',
      spoken: 'Control',
      glyph: false
    })
    expect(describeKbdKey('/', 'other')).toEqual({ label: '/', spoken: 'Slash', glyph: false })
    expect(describeKbdKey('k', 'other').label).toBe('K')
    expect(describeKbdKey('F5', 'other').label).toBe('F5')
  })
})
