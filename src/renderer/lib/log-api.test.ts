import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn()
}))

vi.mock('./tauri-runtime', () => ({
  isTauriContext: vi.fn()
}))

vi.mock('./web-server-api', () => ({
  webServerLog: { frontendError: vi.fn() }
}))

import { invoke } from '@tauri-apps/api/core'
import { installGlobalErrorForwarding, logFrontendError, parseStackFrames } from './log-api'
import { isTauriContext } from './tauri-runtime'
import { webServerLog } from './web-server-api'

const mockInvoke = invoke as ReturnType<typeof vi.fn>
const mockIsTauriContext = isTauriContext as ReturnType<typeof vi.fn>
const mockFrontendError = webServerLog.frontendError as ReturnType<typeof vi.fn>

describe('logFrontendError', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockInvoke.mockResolvedValue(undefined)
    mockFrontendError.mockResolvedValue(undefined)
  })

  it('desktop: invokes log_frontend_error with defaults applied', async () => {
    mockIsTauriContext.mockReturnValue(true)
    await logFrontendError({ message: 'boom' })

    expect(mockInvoke).toHaveBeenCalledWith('log_frontend_error', {
      level: 'error',
      message: 'boom',
      source: 'renderer',
      stack: null,
      componentStack: null,
      errorType: null,
      frames: null
    })
    expect(mockFrontendError).not.toHaveBeenCalled()
  })

  it('desktop: passes through level, source, stack, and component stack', async () => {
    mockIsTauriContext.mockReturnValue(true)
    await logFrontendError({
      level: 'warn',
      message: 'render failed',
      source: 'ErrorBoundary:Terminal',
      stack: 'Error: render failed\n  at X',
      componentStack: '\n  in Pane'
    })

    expect(mockInvoke).toHaveBeenCalledWith('log_frontend_error', {
      level: 'warn',
      message: 'render failed',
      source: 'ErrorBoundary:Terminal',
      stack: 'Error: render failed\n  at X',
      componentStack: '\n  in Pane',
      errorType: null,
      frames: null
    })
  })

  it('desktop: never throws when the backend command rejects', async () => {
    mockIsTauriContext.mockReturnValue(true)
    mockInvoke.mockRejectedValue(new Error('ipc down'))
    await expect(logFrontendError({ message: 'x' })).resolves.toBeUndefined()
  })

  it('web: posts to /log/frontend-error via webServerLog with defaults applied', async () => {
    mockIsTauriContext.mockReturnValue(false)
    await logFrontendError({ message: 'boom' })

    expect(mockFrontendError).toHaveBeenCalledWith({
      level: 'error',
      message: 'boom',
      source: 'renderer',
      stack: undefined,
      componentStack: undefined
    })
    expect(mockInvoke).not.toHaveBeenCalled()
  })

  it('web: passes through level, source, stack, and component stack', async () => {
    mockIsTauriContext.mockReturnValue(false)
    await logFrontendError({
      level: 'warn',
      message: 'render failed',
      source: 'ErrorBoundary:Terminal',
      stack: 'Error: render failed\n  at X',
      componentStack: '\n  in Pane'
    })

    expect(mockFrontendError).toHaveBeenCalledWith({
      level: 'warn',
      message: 'render failed',
      source: 'ErrorBoundary:Terminal',
      stack: 'Error: render failed\n  at X',
      componentStack: '\n  in Pane'
    })
  })

  it('web: never throws when the server route rejects', async () => {
    mockIsTauriContext.mockReturnValue(false)
    mockFrontendError.mockRejectedValue(new Error('network down'))
    await expect(logFrontendError({ message: 'x' })).resolves.toBeUndefined()
  })
})

describe('parseStackFrames', () => {
  it('reads Chromium frames with and without a function name', () => {
    const stack = [
      'TypeError: x is undefined',
      '    at onClick (http://127.0.0.1:5173/assets/index-abc.js:12:34)',
      '    at http://127.0.0.1:5173/assets/vendor-def.js:5:6',
      '    at async Promise.all (index 0)'
    ].join('\n')

    expect(parseStackFrames(stack)).toEqual([
      {
        function: 'onClick',
        filename: 'http://127.0.0.1:5173/assets/index-abc.js',
        lineno: 12,
        colno: 34
      },
      { filename: 'http://127.0.0.1:5173/assets/vendor-def.js', lineno: 5, colno: 6 }
    ])
  })

  it('reads WebKit and Firefox frames', () => {
    const stack =
      'onClick@tauri://localhost/assets/index-abc.js:7:8\n@tauri://localhost/assets/index-abc.js:9:10'

    expect(parseStackFrames(stack)).toEqual([
      {
        function: 'onClick',
        filename: 'tauri://localhost/assets/index-abc.js',
        lineno: 7,
        colno: 8
      },
      { filename: 'tauri://localhost/assets/index-abc.js', lineno: 9, colno: 10 }
    ])
  })

  it('never reads a line of the message as a frame', () => {
    const message =
      'chat "secret plan" for al@devbox:22:5\nplan@http://h/v.js:1:2\n  at x (http://h/y.js:3:4)'
    const frame = '    at onClick (http://h/assets/a.js:12:34)'

    expect(parseStackFrames(`Error: ${message}\n${frame}`, message)).toEqual([
      { function: 'onClick', filename: 'http://h/assets/a.js', lineno: 12, colno: 34 }
    ])
    expect(parseStackFrames('Error: chat "secret plan" for al@devbox:22:5')).toBeUndefined()
  })

  it('keeps a first frame whose function has the same name as the message', () => {
    expect(parseStackFrames('boom@tauri://localhost/a.js:7:8', 'boom')).toEqual([
      { function: 'boom', filename: 'tauri://localhost/a.js', lineno: 7, colno: 8 }
    ])
  })

  it('drops the async marker from an anonymous Chromium frame', () => {
    expect(parseStackFrames('Error: x\n    at async http://h/v.js:5:6')).toEqual([
      { filename: 'http://h/v.js', lineno: 5, colno: 6 }
    ])
  })

  it('skips a line too long to be a frame', () => {
    const frame = '    at f (http://h/a.js:1:2)'
    expect(parseStackFrames(`${'@http://h/'.repeat(1000)}:1:2\n${frame}`)).toEqual([
      { function: 'f', filename: 'http://h/a.js', lineno: 1, colno: 2 }
    ])
  })

  it('returns nothing for a stack with no frames', () => {
    expect(parseStackFrames('Error: boom')).toBeUndefined()
    expect(parseStackFrames(undefined)).toBeUndefined()
  })
})

describe('installGlobalErrorForwarding', () => {
  // The facade guards against double registration with a module-level flag, so
  // install exactly once here and capture the registered handlers up front.
  const addEventListener = vi.spyOn(window, 'addEventListener')
  installGlobalErrorForwarding()

  const errorHandler = addEventListener.mock.calls.find((c) => c[0] === 'error')?.[1] as (
    e: Partial<ErrorEvent>
  ) => void
  const rejectionHandler = addEventListener.mock.calls.find(
    (c) => c[0] === 'unhandledrejection'
  )?.[1] as (e: Partial<PromiseRejectionEvent>) => void

  beforeEach(() => {
    vi.clearAllMocks()
    mockInvoke.mockResolvedValue(undefined)
    mockFrontendError.mockResolvedValue(undefined)
  })

  it('registers error and unhandledrejection listeners', () => {
    expect(errorHandler).toBeTypeOf('function')
    expect(rejectionHandler).toBeTypeOf('function')
  })

  it('is idempotent — a second call registers nothing new', () => {
    const countBefore = addEventListener.mock.calls.length
    installGlobalErrorForwarding()
    expect(addEventListener.mock.calls.length).toBe(countBefore)
  })

  it('desktop: forwards window error events to the backend log', () => {
    mockIsTauriContext.mockReturnValue(true)
    errorHandler({ error: new Error('uncaught'), message: 'uncaught' })

    expect(mockInvoke).toHaveBeenCalledWith(
      'log_frontend_error',
      expect.objectContaining({ source: 'window.onerror', message: 'uncaught' })
    )
  })

  it('desktop: forwards unhandled promise rejections to the backend log', () => {
    mockIsTauriContext.mockReturnValue(true)
    rejectionHandler({ reason: new Error('rejected') })

    expect(mockInvoke).toHaveBeenCalledWith(
      'log_frontend_error',
      expect.objectContaining({ source: 'unhandledrejection', message: 'rejected' })
    )
  })

  it('web: forwards a thrown error with its type and stack frames', () => {
    mockIsTauriContext.mockReturnValue(false)
    const error = new TypeError('x is undefined')
    error.stack =
      'TypeError: x is undefined\n    at onClick (http://127.0.0.1:5173/assets/index-abc.js:12:34)'
    errorHandler({ error, message: error.message })

    expect(mockFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({
        source: 'window.onerror',
        errorType: 'TypeError',
        frames: [
          {
            function: 'onClick',
            filename: 'http://127.0.0.1:5173/assets/index-abc.js',
            lineno: 12,
            colno: 34
          }
        ]
      })
    )
  })

  it('web: forwards window error events to the server log', () => {
    mockIsTauriContext.mockReturnValue(false)
    errorHandler({ error: new Error('uncaught'), message: 'uncaught' })

    expect(mockFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ source: 'window.onerror', message: 'uncaught' })
    )
    expect(mockInvoke).not.toHaveBeenCalled()
  })

  it('web: forwards unhandled promise rejections to the server log', () => {
    mockIsTauriContext.mockReturnValue(false)
    rejectionHandler({ reason: new Error('rejected') })

    expect(mockFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ source: 'unhandledrejection', message: 'rejected' })
    )
    expect(mockInvoke).not.toHaveBeenCalled()
  })

  it.each([
    ['undefined', undefined, 'undefined'],
    ['a symbol', Symbol('gone'), 'Symbol(gone)']
  ])('desktop: logs a rejection whose reason is %s as its string form', (_label, reason, message) => {
    mockIsTauriContext.mockReturnValue(true)
    rejectionHandler({ reason })

    expect(mockInvoke).toHaveBeenCalledWith(
      'log_frontend_error',
      expect.objectContaining({ source: 'unhandledrejection', message })
    )
  })

  it.each([
    ['undefined', undefined, 'undefined'],
    ['a symbol', Symbol('gone'), 'Symbol(gone)']
  ])('web: logs a rejection whose reason is %s as its string form', (_label, reason, message) => {
    mockIsTauriContext.mockReturnValue(false)
    rejectionHandler({ reason })

    expect(mockFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ source: 'unhandledrejection', message })
    )
  })

  it('skips resource-load failures (no error object, empty message)', () => {
    mockIsTauriContext.mockReturnValue(true)
    errorHandler({ error: null, message: '' })
    expect(mockInvoke).not.toHaveBeenCalled()
  })

  it('skips the ResizeObserver loop notice but forwards errors that mention it', () => {
    mockIsTauriContext.mockReturnValue(true)
    errorHandler({
      error: null,
      message: 'ResizeObserver loop completed with undelivered notifications.'
    })
    errorHandler({ error: null, message: 'ResizeObserver loop limit exceeded' })
    expect(mockInvoke).not.toHaveBeenCalled()

    errorHandler({
      error: new Error('ResizeObserver loop completed with undelivered notifications.'),
      message: 'ResizeObserver loop completed with undelivered notifications.'
    })
    expect(mockInvoke).toHaveBeenCalledTimes(1)
  })
})
