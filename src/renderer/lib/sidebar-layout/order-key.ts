/**
 * Fractional order keys for the Rail's shared layout (issue #2957). A key is a
 * string over the base-62 digits below, read as a fraction `0.<digits>` and
 * compared by code unit (the digits are in ASCII order). No key ends in `0`,
 * so there is always room between two keys and above the smallest one.
 *
 * `keyBetween` is the `midpoint` of the fractional-indexing algorithm
 * (rocicorp/fractional-indexing, CC0) without its integer part. The Rune model
 * implements the same functions (`model::sidebar_layout::order_key`); the
 * `sidebar-layout` store vectors pin both to the same output.
 */

export const DIGITS = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz'
const BASE = DIGITS.length

function digit(char: string): number {
  const value = DIGITS.indexOf(char)
  if (value < 0) throw new Error(`invalid order key digit ${JSON.stringify(char)}`)
  return value
}

/** A valid key: base-62 digits, at least one, not ending in `0`. */
export function isOrderKey(key: unknown): key is string {
  if (typeof key !== 'string' || key.length === 0 || key.endsWith('0')) return false
  for (const char of key) if (!DIGITS.includes(char)) return false
  return true
}

/**
 * `a` and `b` are digit strings with `a < b` (`''` is 0, `null` is 1). A loop,
 * not recursion: a key's length has no bound, so a long run of shared or
 * leading `z` digits must not grow the stack.
 */
function midpoint(lowerKey: string, upperKey: string | null): string {
  let a = 0 // `lowerKey` from here on
  let b = 0 // `upperKey` from here on (unused once it is the open end)
  let upper = upperKey
  let prefix = ''
  for (;;) {
    if (upper !== null) {
      let shared = 0
      while ((lowerKey[a + shared] ?? '0') === upper[b + shared]) shared += 1
      prefix += upper.slice(b, b + shared)
      a += shared
      b += shared
    }
    const low = a < lowerKey.length ? digit(lowerKey[a]!) : 0
    const high = upper !== null ? digit(upper[b]!) : BASE
    if (high - low > 1) return prefix + DIGITS[Math.round((low + high) / 2)]!
    if (upper !== null && upper.length - b > 1) return prefix + upper[b]!
    prefix += DIGITS[low]!
    a += 1
    upper = null
  }
}

/**
 * A key that sorts after `lower` and before `upper`; `null` is the open end.
 * Throws when a bound is not a key or `lower >= upper`.
 */
export function keyBetween(lower: string | null, upper: string | null): string {
  if (lower !== null && !isOrderKey(lower)) throw new Error(`invalid lower key ${lower}`)
  if (upper !== null && !isOrderKey(upper)) throw new Error(`invalid upper key ${upper}`)
  if (lower !== null && upper !== null && lower >= upper) {
    throw new Error(`lower key ${lower} is not below upper key ${upper}`)
  }
  return midpoint(lower ?? '', upper)
}

/** `count` keys in ascending order, spread evenly and as short as possible. */
export function spreadKeys(count: number): string[] {
  let width = 1
  while (BASE ** width <= count) width += 1
  const keys: string[] = []
  for (let index = 1; index <= count; index += 1) {
    let value = Math.floor((index * BASE ** width) / (count + 1))
    let key = ''
    for (let place = 0; place < width; place += 1) {
      key = DIGITS[value % BASE]! + key
      value = Math.floor(value / BASE)
    }
    keys.push(key.replace(/0+$/, ''))
  }
  return keys
}

/** Digits of an implied key: 62^8 ms is past the year 8000. */
const IMPLIED_WIDTH = 8
const IMPLIED_MAX = BASE ** IMPLIED_WIDTH - 1

/**
 * The key of a chat nobody placed: newer activity sorts first. Placed chats
 * take keys between implied ones, so a move writes only the moved chat. The
 * trailing `V` keeps the key valid (no trailing `0`) with room on both sides.
 */
export function impliedKey(activityMs: number): string {
  let value = IMPLIED_MAX - Math.min(Math.max(Math.floor(activityMs), 0), IMPLIED_MAX)
  let key = ''
  for (let place = 0; place < IMPLIED_WIDTH; place += 1) {
    key = DIGITS[value % BASE]! + key
    value = Math.floor(value / BASE)
  }
  return `${key}V`
}
