import { act, render, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke, loading, success, error, dismiss, runtime, confirmRuneSwitch, hasRunningWork } =
  vi.hoisted(() => ({
    invoke: vi.fn(),
    loading: vi.fn(),
    success: vi.fn(),
    error: vi.fn(),
    dismiss: vi.fn(),
    runtime: { tauri: true },
    confirmRuneSwitch: vi.fn(),
    hasRunningWork: vi.fn()
  }))

vi.mock('@/lib/tauri-core', () => ({ invoke }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: () => runtime.tauri }))
vi.mock('@/lib/confirm-rune-switch', () => ({ confirmRuneSwitch, hasRunningWork }))
vi.mock('sonner', () => ({ toast: { loading, success, error, dismiss } }))

import {
  RUNE_READY_LATER_KEY,
  RUNE_READY_MAX_STATUS_ERRORS,
  RUNE_READY_POLL_MS,
  RUNE_READY_TOAST_ID,
  runeProgressDescription,
  useRuneReadyToast
} from './rune-ready-toast'

const FETCHING = { kind: 'classicFetchingRune', version: '0.8.0' } as const
const RUNE = { kind: 'rune', version: '0.8.0' } as const
const CLASSIC = { kind: 'classic' } as const
const AFTER_FAILURE = { kind: 'classicAfterFailure' } as const

interface StatusOverrides {
  available?: boolean
  client?: 'react' | 'rune'
  explicit?: boolean
  installedVersion?: string | null
  effective?: typeof FETCHING | typeof RUNE | typeof CLASSIC | typeof AFTER_FAILURE
  startedAs?: typeof FETCHING | typeof RUNE | typeof CLASSIC | typeof AFTER_FAILURE | null
  fetch?: 'none' | 'pending' | 'running' | 'done' | 'failed'
}

/** A `rune_handoff_status` answer, as the Rust camelCase serializer sends it. */
function status(overrides: StatusOverrides = {}) {
  return {
    available: true,
    client: 'react' as const,
    explicit: false,
    installedVersion: null,
    effective: FETCHING,
    startedAs: FETCHING,
    fetch: 'running' as const,
    ...overrides
  }
}

/** The hook has no markup; a probe drives it the way AppEffects does. */
function Probe(): null {
  useRuneReadyToast()
  return null
}

async function settle(ms = 50): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms))
  })
}

/** The status sequence the first poll shows, then Rune ready. */
function fetchingThenReady(): void {
  let statusCalls = 0
  invoke.mockImplementation(async (command: string) => {
    if (command === 'rune_handoff_status') {
      statusCalls += 1
      return statusCalls === 1 ? status() : status({ effective: RUNE, fetch: 'done' })
    }
    if (command === 'rune_handoff_progress') return { received: 0, total: 0 }
    return undefined
  })
}

/** Render, wait for the ready toast, and return its action/cancel handlers. */
async function readyToast() {
  render(<Probe />)
  await waitFor(() => expect(success).toHaveBeenCalledWith('Rune is ready', expect.anything()), {
    timeout: RUNE_READY_POLL_MS * 4
  })
  return success.mock.calls[0][1] as {
    action: { onClick: (event?: { preventDefault: () => void }) => void }
    cancel: { onClick: () => void }
  }
}

describe('useRuneReadyToast', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    runtime.tauri = true
    sessionStorage.clear()
    hasRunningWork.mockReturnValue(false)
    confirmRuneSwitch.mockResolvedValue(true)
  })

  it('shows the download, then Rune is ready, and never restarts by itself', async () => {
    let statusCalls = 0
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') {
        statusCalls += 1
        return statusCalls === 1 ? status() : status({ effective: RUNE, fetch: 'done' })
      }
      if (command === 'rune_handoff_progress') {
        return { received: 58_043_013, total: 116_086_026 }
      }
      return undefined
    })

    render(<Probe />)

    await waitFor(() =>
      expect(loading).toHaveBeenCalledWith(
        'Getting Rune ready',
        expect.objectContaining({
          id: RUNE_READY_TOAST_ID,
          description: 'Downloading Rune… 50%'
        })
      )
    )

    await waitFor(
      () =>
        expect(success).toHaveBeenCalledWith(
          'Rune is ready',
          expect.objectContaining({
            id: RUNE_READY_TOAST_ID,
            action: expect.objectContaining({ label: 'Restart into Rune' }),
            cancel: expect.objectContaining({ label: 'Later' })
          })
        ),
      { timeout: RUNE_READY_POLL_MS * 4 }
    )

    // The toast waits for the user: nothing restarts on its own.
    expect(invoke).not.toHaveBeenCalledWith('rune_handoff_restart')
  }, 5000)

  it('stays quiet when a --classic start resolves to classicFetchingRune with no fetch', async () => {
    let statusCalls = 0
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') {
        statusCalls += 1
        return status({ startedAs: CLASSIC, effective: FETCHING, fetch: 'none' })
      }
      return undefined
    })

    render(<Probe />)
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_status'))
    // Well past several poll intervals: the spinner must not reappear.
    await settle(RUNE_READY_POLL_MS * 3)

    expect(statusCalls).toBe(1)
    expect(loading).not.toHaveBeenCalled()
    expect(success).not.toHaveBeenCalled()
    expect(error).not.toHaveBeenCalled()
  }, 5000)

  it('reports a failed first-start fetch once and stops', async () => {
    invoke.mockResolvedValue(status({ startedAs: FETCHING, effective: FETCHING, fetch: 'failed' }))

    render(<Probe />)
    await waitFor(() =>
      expect(error).toHaveBeenCalledWith(
        'Could not get Rune ready. Troupe tries again next start.',
        expect.anything()
      )
    )
    await settle(RUNE_READY_POLL_MS * 2)

    expect(error).toHaveBeenCalledTimes(1)
    expect(loading).not.toHaveBeenCalled()
    expect(success).not.toHaveBeenCalled()
  }, 5000)

  it('stops polling after ten consecutive status errors', async () => {
    vi.useFakeTimers()
    let statusCalls = 0
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') {
        statusCalls += 1
        throw new Error('ipc down')
      }
      return undefined
    })

    try {
      render(<Probe />)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(RUNE_READY_POLL_MS * 12)
      })
    } finally {
      vi.useRealTimers()
    }

    expect(statusCalls).toBe(RUNE_READY_MAX_STATUS_ERRORS)
    expect(dismiss).toHaveBeenCalledWith(RUNE_READY_TOAST_ID)
    expect(loading).not.toHaveBeenCalled()
    expect(success).not.toHaveBeenCalled()
  })

  it('warns before restarting when terminals or chats are running', async () => {
    fetchingThenReady()
    hasRunningWork.mockReturnValue(true)

    const options = await readyToast()
    act(() => {
      options.action.onClick()
    })

    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_restart'))
    expect(confirmRuneSwitch).toHaveBeenCalledWith({
      title: 'Restart into Rune',
      okLabel: 'Restart into Rune'
    })
  }, 5000)

  it('does not restart when the running-work confirm is declined', async () => {
    fetchingThenReady()
    hasRunningWork.mockReturnValue(true)
    confirmRuneSwitch.mockResolvedValue(false)

    const options = await readyToast()
    const preventDefault = vi.fn()
    act(() => {
      options.action.onClick({ preventDefault })
    })
    await waitFor(() => expect(confirmRuneSwitch).toHaveBeenCalled())
    await settle()

    // Sonner would dismiss on the action click; the toast must stay reachable.
    expect(preventDefault).toHaveBeenCalled()
    expect(dismiss).not.toHaveBeenCalled()
    expect(invoke).not.toHaveBeenCalledWith('rune_handoff_restart')
  }, 5000)

  it('restarts without a confirm when no work is running', async () => {
    fetchingThenReady()
    hasRunningWork.mockReturnValue(false)

    const options = await readyToast()
    act(() => {
      options.action.onClick()
    })

    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_restart'))
    expect(confirmRuneSwitch).not.toHaveBeenCalled()
  }, 5000)

  it('restarts into Rune when Restart into Rune is clicked', async () => {
    fetchingThenReady()

    const options = await readyToast()
    act(() => {
      options.action.onClick()
    })

    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_restart'))
  }, 5000)

  it('reports a restart that failed after the click', async () => {
    let statusCalls = 0
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') {
        statusCalls += 1
        return statusCalls === 1 ? status() : status({ effective: RUNE, fetch: 'done' })
      }
      if (command === 'rune_handoff_progress') return { received: 0, total: 0 }
      if (command === 'rune_handoff_restart') throw new Error('relaunch refused')
      return undefined
    })

    const options = await readyToast()
    act(() => {
      options.action.onClick()
    })

    await waitFor(() =>
      expect(error).toHaveBeenCalledWith('Could not restart into Rune', {
        description: 'relaunch refused'
      })
    )
    expect(dismiss).toHaveBeenCalledWith(RUNE_READY_TOAST_ID)
  }, 5000)

  it('keeps working when Later is clicked and never calls restart', async () => {
    fetchingThenReady()

    const options = await readyToast()
    act(() => {
      options.cancel.onClick()
    })

    expect(sessionStorage.getItem(RUNE_READY_LATER_KEY)).toBe('1')
    expect(dismiss).toHaveBeenCalledWith(RUNE_READY_TOAST_ID)
    expect(invoke).not.toHaveBeenCalledWith('rune_handoff_restart')
  }, 5000)

  it('does not show Rune is ready again after a reload once Later was pressed', async () => {
    fetchingThenReady()

    const first = await readyToast()
    act(() => {
      first.cancel.onClick()
    })
    success.mockClear()

    // A webview reload mounts the hook again in the same session.
    invoke.mockImplementation(async () => status({ effective: RUNE, fetch: 'done' }))
    render(<Probe />)
    await settle(RUNE_READY_POLL_MS * 2)

    expect(success).not.toHaveBeenCalled()
    expect(error).not.toHaveBeenCalled()
  }, 5000)

  it('stays quiet on a start that is already Rune', async () => {
    invoke.mockResolvedValue(status({ effective: RUNE, startedAs: RUNE, fetch: 'none' }))

    render(<Probe />)
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_status'))
    await settle()

    expect(loading).not.toHaveBeenCalled()
    expect(success).not.toHaveBeenCalled()
  })

  it('stays quiet when classic is the choice', async () => {
    invoke.mockResolvedValue(
      status({
        client: 'react',
        explicit: true,
        effective: CLASSIC,
        startedAs: CLASSIC,
        fetch: 'none'
      })
    )

    render(<Probe />)
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_status'))
    await settle()

    expect(loading).not.toHaveBeenCalled()
    expect(success).not.toHaveBeenCalled()
  })

  it('stays quiet when a failed Rune opened classic', async () => {
    invoke.mockResolvedValue(
      status({ effective: AFTER_FAILURE, startedAs: AFTER_FAILURE, fetch: 'running' })
    )

    render(<Probe />)
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_status'))
    await settle()

    expect(loading).not.toHaveBeenCalled()
    expect(success).not.toHaveBeenCalled()
  })

  it('never runs on the web client', async () => {
    runtime.tauri = false

    render(<Probe />)
    await settle()

    expect(invoke).not.toHaveBeenCalled()
    expect(loading).not.toHaveBeenCalled()
  })
})

describe('runeProgressDescription', () => {
  it('shows the percent once the size is known', () => {
    expect(runeProgressDescription(null)).toBe('Downloading Rune…')
    expect(runeProgressDescription({ received: 10, total: 0 })).toBe('Downloading Rune…')
    expect(runeProgressDescription({ received: 48_756_131, total: 116_086_026 })).toBe(
      'Downloading Rune… 42%'
    )
    expect(runeProgressDescription({ received: 200, total: 100 })).toBe('Downloading Rune… 100%')
  })
})
