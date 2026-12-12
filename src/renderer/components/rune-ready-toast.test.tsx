import { act, render, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke, loading, success, error, dismiss, runtime } = vi.hoisted(() => ({
  invoke: vi.fn(),
  loading: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
  dismiss: vi.fn(),
  runtime: { tauri: true }
}))

vi.mock('@/lib/tauri-core', () => ({ invoke }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: () => runtime.tauri }))
vi.mock('sonner', () => ({ toast: { loading, success, error, dismiss } }))

import {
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

describe('useRuneReadyToast', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    runtime.tauri = true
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

  it('restarts into Rune when Restart into Rune is clicked', async () => {
    let statusCalls = 0
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') {
        statusCalls += 1
        return statusCalls === 1 ? status() : status({ effective: RUNE, fetch: 'done' })
      }
      if (command === 'rune_handoff_progress') return { received: 0, total: 0 }
      return undefined
    })

    render(<Probe />)

    await waitFor(() => expect(success).toHaveBeenCalledWith('Rune is ready', expect.anything()), {
      timeout: RUNE_READY_POLL_MS * 4
    })
    const options = success.mock.calls[0][1] as { action: { onClick: () => void } }
    act(() => options.action.onClick())

    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_restart'))
  }, 5000)

  it('keeps working when Later is clicked and never calls restart', async () => {
    let statusCalls = 0
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') {
        statusCalls += 1
        return statusCalls === 1 ? status() : status({ effective: RUNE, fetch: 'done' })
      }
      if (command === 'rune_handoff_progress') return { received: 0, total: 0 }
      return undefined
    })

    render(<Probe />)

    await waitFor(() => expect(success).toHaveBeenCalledWith('Rune is ready', expect.anything()), {
      timeout: RUNE_READY_POLL_MS * 4
    })
    const options = success.mock.calls[0][1] as { cancel: { onClick: () => void } }
    act(() => options.cancel.onClick())

    expect(dismiss).toHaveBeenCalledWith(RUNE_READY_TOAST_ID)
    expect(invoke).not.toHaveBeenCalledWith('rune_handoff_restart')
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
