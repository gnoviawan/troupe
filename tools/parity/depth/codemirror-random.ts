/** What the recorders of CodeMirror share: a document for it to run in, and repeatable chance. */

import { JSDOM } from 'jsdom'

export const { window } = new JSDOM('<!doctype html><body></body>', { pretendToBeVisual: true })
for (const name of [
  'document',
  'MutationObserver',
  'Node',
  'HTMLElement',
  'Window',
  'getComputedStyle',
  'requestAnimationFrame',
  'cancelAnimationFrame'
]) {
  Object.defineProperty(globalThis, name, { value: window[name], configurable: true })
}
Object.defineProperty(globalThis, 'window', { value: window, configurable: true })

/** mulberry32: the same seed gives the same file. */
export function randomFrom(seed: number): {
  below: (n: number) => number
  pick: <T>(from: readonly T[]) => T
} {
  let state = seed
  const random = (): number => {
    state = (state + 0x6d2b79f5) | 0
    let t = Math.imul(state ^ (state >>> 15), 1 | state)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  const below = (n: number): number => Math.floor(random() * n)
  return { below, pick: (from) => from[below(from.length)] }
}

/** `at` in code points, which the Rune editor counts. */
export const points = (text: string, at: number): number => [...text.slice(0, at)].length
