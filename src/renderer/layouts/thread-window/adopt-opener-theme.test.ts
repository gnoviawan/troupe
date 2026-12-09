import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

import { adoptOpenerTheme } from './adopt-opener-theme'

function fakeWindow(opener: unknown): Window {
  const root = document.createElement('html')
  root.className = 'dark'
  return {
    opener,
    document: { documentElement: root }
  } as unknown as Window
}

function openerWith(className: string, cssText: string, closed = false): Window {
  const root = document.createElement('html')
  root.className = className
  root.style.cssText = cssText
  return { closed, document: { documentElement: root } } as unknown as Window
}

afterEach(() => {
  vi.restoreAllMocks()
})

describe('adoptOpenerTheme', () => {
  it("copies the opener's root class and inline tokens before the first paint", () => {
    const win = fakeWindow(openerWith('', '--background: 1 0 0; --foreground: 0 0 0;'))
    expect(adoptOpenerTheme(win)).toBe(true)
    const root = win.document.documentElement
    // A light theme drops `dark`; the token custom properties come along.
    expect(root.className).toBe('')
    expect(root.style.getPropertyValue('--background')).toBe('1 0 0')
    expect(root.style.getPropertyValue('--foreground')).toBe('0 0 0')
  })

  it('keeps the normal boot without an opener, or with a closed one', () => {
    const lone = fakeWindow(null)
    expect(adoptOpenerTheme(lone)).toBe(false)
    expect(lone.document.documentElement.className).toBe('dark')
    expect(adoptOpenerTheme(fakeWindow(openerWith('light', '', true)))).toBe(false)
  })

  it('treats an opener it cannot read (another origin) as none', () => {
    const crossOrigin = {
      get closed() {
        return false
      },
      get document(): Document {
        throw new DOMException('Blocked a frame', 'SecurityError')
      }
    }
    const win = fakeWindow(crossOrigin)
    expect(adoptOpenerTheme(win)).toBe(false)
    expect(win.document.documentElement.className).toBe('dark')
  })
})
