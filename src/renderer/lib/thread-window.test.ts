import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  logFrontendError: vi.fn(),
  toastError: vi.fn()
}))

vi.mock('./log-api', () => ({ logFrontendError: mocks.logFrontendError }))
vi.mock('sonner', () => ({ toast: { error: mocks.toastError } }))

import {
  _resetThreadWindowsForTesting,
  isThreadWindowSupported,
  openThreadWindow,
  parseThreadWindowSessionId,
  popOutThread,
  readThreadWindowBounds,
  rememberThreadWindowBounds,
  THREAD_WINDOW_BOUNDS_KEY,
  threadWindowFeatures,
  threadWindowHash,
  threadWindowName,
  threadWindowUrl
} from './thread-window'

const tauriWindow = window as unknown as { __TAURI_INTERNALS__?: Record<string, unknown> }
const screenArea = { availWidth: 1920, availHeight: 1080, availLeft: 0, availTop: 0 }

beforeEach(() => {
  vi.clearAllMocks()
  _resetThreadWindowsForTesting()
  window.localStorage.removeItem(THREAD_WINDOW_BOUNDS_KEY)
})

afterEach(() => {
  delete tauriWindow.__TAURI_INTERNALS__
  vi.restoreAllMocks()
})

describe('thread window paths', () => {
  it('round-trips a session id through the hash, encoded', () => {
    expect(threadWindowHash('abc-123')).toBe('#/popout/c/abc-123')
    expect(threadWindowHash('a b/c')).toBe('#/popout/c/a%20b%2Fc')
    expect(parseThreadWindowSessionId(threadWindowHash('abc-123'))).toBe('abc-123')
    expect(parseThreadWindowSessionId('#/popout/c/a%20b')).toBe('a b')
  })

  it('reads only thread window hashes with a usable id', () => {
    expect(parseThreadWindowSessionId('')).toBeNull()
    expect(parseThreadWindowSessionId('#/c/abc')).toBeNull()
    expect(parseThreadWindowSessionId('#/popout/c/')).toBeNull()
    expect(parseThreadWindowSessionId('#/popout/c/%20')).toBeNull()
    expect(parseThreadWindowSessionId('#/popout/c/%E0%A4%A')).toBeNull()
    // A slash in an opaque session id is kept.
    expect(parseThreadWindowSessionId('#/popout/c/a%2Fb')).toBe('a/b')
    expect(parseThreadWindowSessionId(threadWindowHash('a/b'))).toBe('a/b')
    // A query after the id is ignored.
    expect(parseThreadWindowSessionId('#/popout/c/abc?x=1')).toBe('abc')
    // A prototype key is not a session id.
    expect(parseThreadWindowSessionId('#/popout/c/__proto__')).toBeNull()
    expect(parseThreadWindowSessionId('#/popout/c/constructor')).toBeNull()
    expect(parseThreadWindowSessionId('#/popout/c/prototype')).toBeNull()
  })

  it('builds the URL on the page origin and path', () => {
    expect(threadWindowUrl('s1', { origin: 'https://host:7420', pathname: '/app/' })).toBe(
      'https://host:7420/app/#/popout/c/s1'
    )
  })

  it('names one window per thread, and distinct ids never share a name', () => {
    expect(threadWindowName('abc-123_x')).toBe('troupe-chat-abc-123_x')
    expect(threadWindowName('a b/c')).toBe('troupe-chat-a%20b%2Fc')
    expect(threadWindowName('a.b')).not.toBe(threadWindowName('a:b'))
    expect(threadWindowName('a.b')).toBe(threadWindowName('a.b'))
  })
})

describe('isThreadWindowSupported', () => {
  it('is true in a browser and false in the Tauri app', () => {
    expect(isThreadWindowSupported()).toBe(true)
    tauriWindow.__TAURI_INTERNALS__ = {}
    expect(isThreadWindowSupported()).toBe(false)
  })
})

describe('threadWindowFeatures', () => {
  it('opens the default size cascaded from the opener without saved bounds', () => {
    expect(threadWindowFeatures(null, { screenX: 100, screenY: 50 }, screenArea)).toBe(
      'popup=yes,width=720,height=860,left=148,top=98'
    )
  })

  it('keeps saved bounds, pulled back on screen', () => {
    expect(
      threadWindowFeatures(
        { width: 800, height: 900, left: 1500, top: 600 },
        { screenX: 0, screenY: 0 },
        screenArea
      )
    ).toBe('popup=yes,width=800,height=900,left=1120,top=180')
  })

  it('never asks for more than the screen or less than the minimum', () => {
    expect(
      threadWindowFeatures({ width: 5000, height: 100 }, { screenX: 0, screenY: 0 }, screenArea)
    ).toBe('popup=yes,width=1920,height=360,left=0,top=48')
  })
})

describe('thread window bounds', () => {
  it('remembers the content size, not the outer frame, and reads it back', () => {
    const win = {
      innerWidth: 700.4,
      innerHeight: 820,
      outerWidth: 740,
      outerHeight: 880,
      screenX: 30,
      screenY: 40,
      localStorage: window.localStorage
    } as unknown as Window
    rememberThreadWindowBounds(win)
    expect(readThreadWindowBounds()).toEqual({ width: 700, height: 820, left: 30, top: 40 })
  })

  it('remembers a phone-sized window, so it reopens that small', () => {
    rememberThreadWindowBounds({
      innerWidth: 360,
      innerHeight: 640,
      screenX: 10,
      screenY: 20,
      localStorage: window.localStorage
    } as unknown as Window)
    expect(readThreadWindowBounds()).toEqual({ width: 360, height: 640, left: 10, top: 20 })
    expect(
      threadWindowFeatures(readThreadWindowBounds(), { screenX: 0, screenY: 0 }, screenArea)
    ).toBe('popup=yes,width=360,height=640,left=10,top=20')
  })

  it('ignores a window below the minimum and a corrupt record', () => {
    rememberThreadWindowBounds({
      innerWidth: 100,
      innerHeight: 100,
      screenX: 0,
      screenY: 0,
      localStorage: window.localStorage
    } as unknown as Window)
    expect(readThreadWindowBounds()).toBeNull()
    window.localStorage.setItem(THREAD_WINDOW_BOUNDS_KEY, '{nope')
    expect(readThreadWindowBounds()).toBeNull()
    window.localStorage.setItem(THREAD_WINDOW_BOUNDS_KEY, JSON.stringify({ width: 'x' }))
    expect(readThreadWindowBounds()).toBeNull()
  })
})

describe('openThreadWindow', () => {
  it('opens a named popup, then focuses it instead of opening it again', () => {
    const popup = { focus: vi.fn(), closed: false }
    const open = vi.spyOn(window, 'open').mockReturnValue(popup as never)
    expect(openThreadWindow('s1', 'test')).toEqual({ status: 'opened' })
    expect(open).toHaveBeenCalledWith(
      expect.stringMatching(/#\/popout\/c\/s1$/),
      'troupe-chat-s1',
      expect.stringMatching(/^popup=yes,/)
    )
    expect(openThreadWindow('s1', 'test')).toEqual({ status: 'focused' })
    expect(open).toHaveBeenCalledTimes(1)
    expect(popup.focus).toHaveBeenCalledTimes(2)
    expect(mocks.logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({
        level: 'info',
        source: 'thread-window',
        message: expect.stringContaining('opened a window for session s1')
      })
    )
  })

  it('opens again once the user closed the window', () => {
    const popup = { focus: vi.fn(), closed: false }
    const open = vi.spyOn(window, 'open').mockReturnValue(popup as never)
    openThreadWindow('s1', 'test')
    popup.closed = true
    expect(openThreadWindow('s1', 'test')).toEqual({ status: 'opened' })
    expect(open).toHaveBeenCalledTimes(2)
  })

  it('reports a blocked popup and logs it', () => {
    vi.spyOn(window, 'open').mockReturnValue(null)
    expect(openThreadWindow('s1', 'test')).toEqual({ status: 'blocked' })
    expect(mocks.logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ level: 'warn', message: expect.stringContaining('blocked') })
    )
  })

  it('opens nothing in the Tauri app', () => {
    tauriWindow.__TAURI_INTERNALS__ = {}
    const open = vi.spyOn(window, 'open')
    expect(openThreadWindow('s1', 'test')).toEqual({ status: 'unsupported' })
    expect(open).not.toHaveBeenCalled()
  })
})

describe('popOutThread', () => {
  it('offers the chat in a new tab when the popup is blocked', () => {
    const open = vi.spyOn(window, 'open').mockReturnValueOnce(null)
    expect(popOutThread('s1', 'test')).toEqual({ status: 'blocked' })
    expect(mocks.toastError).toHaveBeenCalledWith(
      'Pop-up blocked',
      expect.objectContaining({
        action: expect.objectContaining({ label: 'Open in new tab' })
      })
    )
    const { action } = mocks.toastError.mock.calls[0][1] as { action: { onClick: () => void } }
    open.mockReturnValueOnce({ focus: vi.fn(), closed: false } as never)
    action.onClick()
    // A tab: no popup features.
    expect(open).toHaveBeenLastCalledWith(
      expect.stringMatching(/#\/popout\/c\/s1$/),
      'troupe-chat-s1'
    )
  })

  it('shows no toast when the window opened', () => {
    vi.spyOn(window, 'open').mockReturnValue({ focus: vi.fn(), closed: false } as never)
    popOutThread('s1', 'test')
    expect(mocks.toastError).not.toHaveBeenCalled()
  })
})
