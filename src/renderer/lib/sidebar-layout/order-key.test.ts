import { describe, expect, it } from 'vitest'
import { DIGITS, impliedKey, isOrderKey, keyBetween, spreadKeys } from './order-key'

describe('keyBetween', () => {
  it('starts in the middle of the digit range', () => {
    expect(keyBetween(null, null)).toBe('V')
  })

  it('stays strictly between its bounds', () => {
    const cases: [string | null, string | null][] = [
      [null, 'V'],
      ['V', null],
      ['V', 'W'],
      ['A', 'B'],
      ['z', null],
      [null, '1'],
      ['V', 'V1'],
      ['Vz', 'W'],
      ['0001', '0002'],
      ['a0V', 'a1']
    ]
    for (const [lower, upper] of cases) {
      const key = keyBetween(lower, upper)
      expect(isOrderKey(key), `${lower}..${upper} -> ${key}`).toBe(true)
      if (lower !== null) expect(key > lower, `${key} > ${lower}`).toBe(true)
      if (upper !== null) expect(key < upper, `${key} < ${upper}`).toBe(true)
    }
  })

  it('keeps finding room when one gap is split over and over', () => {
    let lower = 'V'
    const upper = 'W'
    for (let i = 0; i < 200; i += 1) {
      const key = keyBetween(lower, upper)
      expect(key > lower && key < upper).toBe(true)
      lower = key
    }
    let top = 'V'
    for (let i = 0; i < 200; i += 1) {
      const key = keyBetween(null, top)
      expect(key < top && isOrderKey(key)).toBe(true)
      top = key
    }
  })

  it('rejects bounds that are not keys or not in order', () => {
    expect(() => keyBetween('V0', null)).toThrow()
    expect(() => keyBetween('', null)).toThrow()
    expect(() => keyBetween('V!', null)).toThrow()
    expect(() => keyBetween('W', 'V')).toThrow()
    expect(() => keyBetween('V', 'V')).toThrow()
  })
})

describe('spreadKeys', () => {
  it('returns ascending valid keys, short for small lists', () => {
    expect(spreadKeys(0)).toEqual([])
    expect(spreadKeys(1)).toEqual(['V'])
    for (const count of [2, 3, 10, 61, 62, 63, 500]) {
      const keys = spreadKeys(count)
      expect(keys).toHaveLength(count)
      for (const key of keys) expect(isOrderKey(key), key).toBe(true)
      for (let i = 1; i < keys.length; i += 1) expect(keys[i - 1]! < keys[i]!).toBe(true)
    }
    expect(Math.max(...spreadKeys(61).map((key) => key.length))).toBe(1)
  })
})

describe('impliedKey', () => {
  it('sorts newer activity first and stays a valid key', () => {
    const older = impliedKey(1_700_000_000_000)
    const newer = impliedKey(1_700_000_000_001)
    expect(newer < older).toBe(true)
    expect(isOrderKey(older)).toBe(true)
    expect(older).toHaveLength(9)
    expect(impliedKey(-5)).toBe(impliedKey(0))
  })

  it('leaves room for a manual key between two implied keys', () => {
    const top = impliedKey(2_000)
    const below = impliedKey(1_000)
    const placed = keyBetween(top, below)
    expect(placed > top && placed < below).toBe(true)
  })
})

it('takes a key after a very long run of `z` without recursing per digit', () => {
  const long = 'z'.repeat(20_000)
  expect(keyBetween(long, null)).toBe(`${long}V`)
  expect(keyBetween(null, `${'0'.repeat(20_000)}1`)).toBe(`${'0'.repeat(20_000)}0V`)
})

it('uses digits in code-unit order', () => {
  expect([...DIGITS].sort().join('')).toBe(DIGITS)
})
