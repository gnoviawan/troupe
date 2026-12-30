/**
 * Thread windows (#2476): one chat in a window of its own, with no Rail, tool
 * strip, explorer or workspace tabs around it.
 *
 * Browser / web client only (troupe-server and the desktop shared-live
 * remote). The Tauri shell is frozen while the app moves to Rune, so it never
 * offers the action: {@link isThreadWindowSupported} is false there and the
 * Rail hides the button and the menu item. Rune desktop ships the desktop half.
 *
 * A thread window is the same web bundle at `#/popout/c/<sessionId>`. The
 * entry (`main.tsx`) renders `ThreadWindowApp` for that hash instead of the
 * workspace, so none of the workspace boot (terminal restore, layout and
 * project-prefs writers, notifications) runs in it.
 */
import { toast } from 'sonner'
import { logFrontendError } from './log-api'
import { isTauriContext } from './tauri-runtime'

const LOG_SOURCE = 'thread-window'

/** Hash a thread window loads at: `#/popout/c/<encoded session id>`. */
export const THREAD_WINDOW_HASH_PREFIX = '#/popout/c/'

/** `window.open` target prefix: one named window per thread. */
export const THREAD_WINDOW_NAME_PREFIX = 'troupe-chat-'

/** Last content size and outer position a thread window had (`localStorage`). */
export const THREAD_WINDOW_BOUNDS_KEY = 'termul.threadWindow.bounds'

export const THREAD_WINDOW_DEFAULT_WIDTH = 720
export const THREAD_WINDOW_DEFAULT_HEIGHT = 860
/** Smallest saved size: a small phone (320 wide) or a landscape phone (360 tall). */
const MIN_WIDTH = 320
const MIN_HEIGHT = 360
/** A new window without saved bounds sits this far in from its opener's corner. */
const CASCADE_PX = 48

export interface ThreadWindowBounds {
  width: number
  height: number
  left?: number
  top?: number
}

interface ScreenArea {
  availWidth: number
  availHeight: number
  availLeft?: number
  availTop?: number
}

interface OpenerFrame {
  screenX: number
  screenY: number
}

/** The thread window path for `sessionId`, as a hash. */
export function threadWindowHash(sessionId: string): string {
  return `${THREAD_WINDOW_HASH_PREFIX}${encodeURIComponent(sessionId)}`
}

/** Absolute URL of the thread window for `sessionId`, on this page's origin and path. */
export function threadWindowUrl(
  sessionId: string,
  location: Pick<Location, 'origin' | 'pathname'> = window.location
): string {
  return `${location.origin}${location.pathname}${threadWindowHash(sessionId)}`
}

/**
 * The session id a thread window hash names, or `null` when `hash` is not a
 * thread window. An empty id, or a malformed encoding, is not one. A slash
 * in the id is kept: session ids are opaque and may contain one.
 */
export function parseThreadWindowSessionId(hash: string): string | null {
  if (!hash.startsWith(THREAD_WINDOW_HASH_PREFIX)) return null
  const raw = hash.slice(THREAD_WINDOW_HASH_PREFIX.length).split('?')[0]
  if (!raw) return null
  let id: string
  try {
    id = decodeURIComponent(raw)
  } catch {
    return null
  }
  if (!id.trim()) return null
  // The id keys plain-object stores. A hash cannot name an object's own prototype keys.
  if (UNSAFE_KEYS.has(id)) return null
  return id
}

const UNSAFE_KEYS = new Set(['__proto__', 'constructor', 'prototype'])

/** True when this page is a thread window. */
export function isThreadWindow(): boolean {
  return typeof window !== 'undefined' && parseThreadWindowSessionId(window.location.hash) !== null
}

/**
 * `window.open` target for the thread of `sessionId`.
 * `encodeURIComponent` is injective, so distinct ids never share a window,
 * and the same id always names the same window.
 */
export function threadWindowName(sessionId: string): string {
  return `${THREAD_WINDOW_NAME_PREFIX}${encodeURIComponent(sessionId)}`
}

/**
 * Whether this client can pop a thread out. The Tauri shell cannot (no new
 * Tauri capability while it is frozen); every browser client can.
 */
export function isThreadWindowSupported(): boolean {
  return !isTauriContext()
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

/** The saved bounds, or `null` when none are saved or the record is not valid. */
export function readThreadWindowBounds(): ThreadWindowBounds | null {
  try {
    const raw = window.localStorage.getItem(THREAD_WINDOW_BOUNDS_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<ThreadWindowBounds> | null
    if (!parsed || !isFiniteNumber(parsed.width) || !isFiniteNumber(parsed.height)) return null
    const bounds: ThreadWindowBounds = { width: parsed.width, height: parsed.height }
    if (isFiniteNumber(parsed.left) && isFiniteNumber(parsed.top)) {
      bounds.left = parsed.left
      bounds.top = parsed.top
    }
    return bounds
  } catch {
    return null
  }
}

/**
 * Save the content size and outer position of the current window.
 * `window.open`'s `width` and `height` set the content area, so saving
 * `outerWidth` would add the browser chrome again on every reopen.
 */
export function rememberThreadWindowBounds(win: Window = window): void {
  const bounds: ThreadWindowBounds = {
    width: Math.round(win.innerWidth),
    height: Math.round(win.innerHeight),
    left: Math.round(win.screenX),
    top: Math.round(win.screenY)
  }
  if (bounds.width < MIN_WIDTH || bounds.height < MIN_HEIGHT) return
  try {
    win.localStorage.setItem(THREAD_WINDOW_BOUNDS_KEY, JSON.stringify(bounds))
  } catch {
    // Storage can be off or full: the next window opens at the default size.
  }
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), Math.max(min, max))
}

/**
 * The `window.open` features of a new thread window: the saved bounds kept on
 * screen, else the default size cascaded from the opener's corner. `popup`
 * asks for a window without the browser's tabs and toolbars.
 */
export function threadWindowFeatures(
  saved: ThreadWindowBounds | null,
  opener: OpenerFrame,
  screen: ScreenArea
): string {
  const areaLeft = screen.availLeft ?? 0
  const areaTop = screen.availTop ?? 0
  const width = clamp(saved?.width ?? THREAD_WINDOW_DEFAULT_WIDTH, MIN_WIDTH, screen.availWidth)
  const height = clamp(
    saved?.height ?? THREAD_WINDOW_DEFAULT_HEIGHT,
    MIN_HEIGHT,
    screen.availHeight
  )
  const left = clamp(
    saved?.left ?? opener.screenX + CASCADE_PX,
    areaLeft,
    areaLeft + screen.availWidth - width
  )
  const top = clamp(
    saved?.top ?? opener.screenY + CASCADE_PX,
    areaTop,
    areaTop + screen.availHeight - height
  )
  return `popup=yes,width=${width},height=${height},left=${left},top=${top}`
}

/** Thread windows this page opened, to focus one instead of opening it again. */
const openedWindows = new Map<string, Window>()

export type OpenThreadWindowResult =
  | { status: 'opened' }
  | { status: 'focused' }
  | { status: 'blocked' }
  | { status: 'unsupported' }

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: LOG_SOURCE, message: `[thread-window] ${message}` })
}

/**
 * Open the thread window of `sessionId`, or focus it when this page already
 * opened it. A window this page lost track of (the opener reloaded) is found
 * again by its name: the same URL with only the hash is a fragment
 * navigation, so the open thread window does not reload.
 */
export function openThreadWindow(sessionId: string, source: string): OpenThreadWindowResult {
  if (!isThreadWindowSupported()) {
    log('warn', `open requested for session ${sessionId} from ${source}, unsupported in this shell`)
    return { status: 'unsupported' }
  }
  const known = openedWindows.get(sessionId)
  if (known && !known.closed) {
    known.focus()
    log('info', `focused the open window of session ${sessionId} (from ${source})`)
    return { status: 'focused' }
  }
  openedWindows.delete(sessionId)
  const features = threadWindowFeatures(readThreadWindowBounds(), window, window.screen)
  const opened = window.open(threadWindowUrl(sessionId), threadWindowName(sessionId), features)
  if (!opened) {
    log('warn', `the browser blocked the window of session ${sessionId} (from ${source})`)
    return { status: 'blocked' }
  }
  openedWindows.set(sessionId, opened)
  try {
    opened.focus()
  } catch {
    // A window the browser opened behind this one still shows the thread.
  }
  log('info', `opened a window for session ${sessionId} (from ${source})`)
  return { status: 'opened' }
}

/**
 * Pop a thread out from a user gesture. When the browser blocks the window,
 * a toast offers the same thread in a new tab (a click on the toast is a
 * fresh gesture the blocker lets through).
 */
export function popOutThread(sessionId: string, source: string): OpenThreadWindowResult {
  const result = openThreadWindow(sessionId, source)
  if (result.status === 'blocked') {
    toast.error('Pop-up blocked', {
      description: 'Allow pop-ups for Troupe, or open the chat in a new tab.',
      action: {
        label: 'Open in new tab',
        onClick: () => {
          const tab = window.open(threadWindowUrl(sessionId), threadWindowName(sessionId))
          log(
            tab ? 'info' : 'warn',
            `${tab ? 'opened' : 'could not open'} session ${sessionId} in a new tab after a blocked window`
          )
          if (tab) openedWindows.set(sessionId, tab)
        }
      }
    })
  }
  return result
}

/** Test seam: forget the windows this page opened. */
export function _resetThreadWindowsForTesting(): void {
  openedWindows.clear()
}
