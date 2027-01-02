/**
 * The browser globals the composer's module graph reads while it loads (stores and the terminal
 * client look at `window` at import time). `gen.ts` imports this first; nothing here is rendered.
 */
import { JSDOM } from 'jsdom'

const { window } = new JSDOM('', { url: 'http://localhost/' })
for (const name of [
  'window',
  'document',
  'navigator',
  'location',
  'localStorage',
  'sessionStorage',
  'Element',
  'HTMLElement',
  'Node',
  'MutationObserver',
  'getComputedStyle',
  'DOMParser'
]) {
  Object.defineProperty(globalThis, name, {
    configurable: true,
    writable: true,
    value: name === 'window' ? window : window[name]
  })
}
