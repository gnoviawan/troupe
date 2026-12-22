/**
 * Frontend error logging facade (issue #244).
 *
 * Routes renderer errors to the backend log file so they survive a closed
 * production DevTools console. In the Tauri runtime this calls the
 * `log_frontend_error` command; in web/remote mode (`!isTauriContext()`) it
 * POSTs to the termul-server `/log/frontend-error` route (CAP-2 parity), which
 * writes the same sanitized line via `tracing`. All native access stays behind
 * this facade per the project's adapter-boundary rule; components and the
 * ErrorBoundary import from here, never `invoke` directly.
 */

import { invoke } from '@tauri-apps/api/core'

import { isTauriContext } from './tauri-runtime'
import { webServerLog } from './web-server-api'

export interface StackFrame {
  function?: string
  filename: string
  lineno: number
  colno: number
}

export interface FrontendErrorPayload {
  /**
   * Severity routed to the backend logger. Defaults to 'error'. 'info' is
   * for expected/benign outcomes (idle reconnect churn, idempotent
   * not-found races) so they do not pollute the error channel; real
   * failures stay 'warn'/'error'.
   */
  level?: 'error' | 'warn' | 'info'
  /** Human-readable error message. */
  message: string
  /** Origin label, e.g. 'window.onerror' or 'ErrorBoundary:Terminal Pane'. */
  source?: string
  /** JS error stack, when available. */
  stack?: string
  /** React component stack, for ErrorBoundary-caught errors. */
  componentStack?: string
  errorType?: string
  /** Parsed `stack`. Derived from `stack` when absent and the level is `error`. */
  frames?: StackFrame[]
}

const MAX_STACK_FRAMES = 30
/** Longer lines hold no usable frame and make the lazy patterns below slow. */
const MAX_FRAME_LINE = 2000
/** Chromium: `    at fn (url:1:2)`, `    at url:1:2` or `    at async url:1:2`. */
const V8_FRAME = /^\s*at (?:async )?(?:(.+?) \()?(.+?):(\d+):(\d+)\)?\s*$/
/** WebKit and Firefox: `fn@url:1:2` or `@url:1:2`. A URL has a scheme; `user@host:1:2` in a message has none. */
const AT_SIGN_FRAME = /^\s*(.*?)@([a-z][a-z0-9+.-]*:.+?):(\d+):(\d+)\s*$/i

/** Chromium starts a stack with the message, whose own lines can look like frames. */
function withoutMessage(stack: string, message: string | undefined): string {
  if (!message) {
    return stack
  }
  const start = stack.indexOf(message)
  const end = start + message.length
  const isHeader = start !== -1 && !stack.slice(0, start).includes('\n')
  return isHeader && (end === stack.length || stack[end] === '\n') ? stack.slice(end) : stack
}

/** Parse a JS `Error.stack` into frames, innermost first. */
export function parseStackFrames(
  stack: string | undefined,
  message?: string
): StackFrame[] | undefined {
  if (!stack) {
    return undefined
  }
  const frames: StackFrame[] = []
  for (const line of withoutMessage(stack, message).split('\n')) {
    if (line.length > MAX_FRAME_LINE) {
      continue
    }
    const match = V8_FRAME.exec(line) ?? AT_SIGN_FRAME.exec(line)
    if (!match) {
      continue
    }
    const [, fn, filename, lineno, colno] = match
    frames.push({
      ...(fn ? { function: fn } : {}),
      filename,
      lineno: Number(lineno),
      colno: Number(colno)
    })
    if (frames.length === MAX_STACK_FRAMES) {
      break
    }
  }
  return frames.length > 0 ? frames : undefined
}

/**
 * Forward a single renderer error to the backend log file.
 *
 * Branches on `isTauriContext()`: the desktop path invokes the Tauri command;
 * the web path POSTs to `/log/frontend-error` (the server reuses the same
 * sanitization + tracing the desktop command uses). Never throws: a failure to
 * log must not cascade into another error (which could re-trigger the global
 * handlers and loop).
 */
export async function logFrontendError(payload: FrontendErrorPayload): Promise<void> {
  try {
    const level = payload.level ?? 'error'
    const frames =
      payload.frames ??
      (level === 'error' ? parseStackFrames(payload.stack, payload.message) : undefined)
    if (isTauriContext()) {
      await invoke('log_frontend_error', {
        level,
        message: payload.message,
        source: payload.source ?? 'renderer',
        stack: payload.stack ?? null,
        componentStack: payload.componentStack ?? null,
        errorType: payload.errorType ?? null,
        frames: frames ?? null
      })
    } else {
      await webServerLog.frontendError({
        level,
        message: payload.message,
        source: payload.source ?? 'renderer',
        stack: payload.stack,
        componentStack: payload.componentStack,
        errorType: payload.errorType,
        frames
      })
    }
  } catch {
    // Swallow — logging must be best-effort and side-effect free on failure.
  }
}

/** Normalize an unknown thrown value into a message + optional stack. */
function describeError(value: unknown): { message: string; stack?: string; errorType?: string } {
  if (value instanceof Error) {
    return { message: value.message, stack: value.stack, errorType: value.name }
  }
  if (typeof value === 'string') {
    return { message: value }
  }
  try {
    return { message: JSON.stringify(value) ?? String(value) }
  } catch {
    return { message: String(value) }
  }
}

let installed = false

/**
 * Install global `window.onerror` and `unhandledrejection` handlers that
 * forward to the backend log. Idempotent and a no-op outside a browser/webview
 * (no `window`). Works in both the Tauri runtime and web/remote mode —
 * `logFrontendError` branches on `isTauriContext()` so errors survive a closed
 * DevTools in either surface. Call once during app bootstrap (both `TauriApp`
 * and `App` entries).
 */
/** Chromium's and WebKit's wording of the ResizeObserver loop notice. */
const RESIZE_OBSERVER_LOOP =
  /^ResizeObserver loop (completed with undelivered notifications|limit exceeded)/

export function installGlobalErrorForwarding(): void {
  if (installed || typeof window === 'undefined') {
    return
  }
  installed = true

  window.addEventListener('error', (event: ErrorEvent) => {
    // Resource-load failures (<img>/<script>/CSS) surface here with no `error`
    // object and often an empty `message`. They are not JS exceptions and add
    // only noise, so skip them — forward only real errors.
    if (!event.error && !event.message) {
      return
    }
    // The browser's ResizeObserver loop notice is not an exception: the
    // notifications it names arrive next frame. Under a burst of resizes it
    // fires every frame, and forwarding each one cost a log write per frame.
    if (!event.error && RESIZE_OBSERVER_LOOP.test(event.message)) {
      return
    }
    const described = describeError(event.error ?? event.message)
    void logFrontendError({
      source: 'window.onerror',
      message: described.message,
      stack: described.stack,
      errorType: described.errorType
    })
  })

  window.addEventListener('unhandledrejection', (event: PromiseRejectionEvent) => {
    const described = describeError(event.reason)
    void logFrontendError({
      source: 'unhandledrejection',
      message: described.message,
      stack: described.stack,
      errorType: described.errorType
    })
  })
}

export async function revealLogDir(): Promise<void> {
  try {
    await invoke('reveal_log_dir_command')
  } catch (error) {
    console.error('Failed to reveal log directory:', error)
  }
}

export async function exportLogFile(): Promise<void> {
  try {
    await invoke('export_log_file_command')
  } catch (error) {
    console.error('Failed to export log file:', error)
  }
}

export async function copyLogContents(): Promise<void> {
  try {
    await invoke('copy_log_contents_command')
  } catch (error) {
    console.error('Failed to copy log contents:', error)
  }
}

export async function exportLogToDefault(): Promise<void> {
  try {
    await invoke('export_log_to_default_command')
  } catch (error) {
    console.error('Failed to export log to default:', error)
  }
}
