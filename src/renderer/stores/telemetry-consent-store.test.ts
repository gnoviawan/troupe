import type { IpcResult } from '@shared/types/ipc.types'
import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { STALLED_REQUEST_MS, useTelemetryConsentStore } from './telemetry-consent-store'

const mocks = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn() }))

vi.mock('@/lib/telemetry-api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/telemetry-api')>()),
  telemetryApi: { get: mocks.get, set: mocks.set }
}))

const VIEW: TelemetryView = {
  install_id: '3f9c2e71-8a4d-4b0e-9d6a-1c5f7e0ba21b',
  anonymous: true,
  usage: 'undecided',
  errors: 'undecided',
  noticed_at_ms: null,
  disabled_by: null,
  disabled_by_var: null
}

function fakeHost(initial: TelemetryView) {
  let state = initial
  let mostInFlight = 0
  const waiting: Array<() => void> = []
  const enqueue = (serve: () => TelemetryView) =>
    new Promise<IpcResult<TelemetryView>>((resolve) => {
      waiting.push(() => resolve({ success: true, data: serve() }))
      mostInFlight = Math.max(mostInFlight, waiting.length)
    })
  mocks.get.mockImplementation(() => enqueue(() => state))
  mocks.set.mockImplementation((change: TelemetryConsentChange) =>
    enqueue(() => {
      state = {
        ...state,
        usage: change.usage ?? state.usage,
        noticed_at_ms: change.noticed ? 1 : state.noticed_at_ms
      }
      return state
    })
  )
  return {
    get state() {
      return state
    },
    get mostInFlight() {
      return mostInFlight
    },
    async serveNewestFirst() {
      for (let round = 0; round < 5; round++) {
        await new Promise((r) => setTimeout(r, 0))
        while (waiting.length > 0) waiting.pop()?.()
      }
    }
  }
}

beforeEach(() => {
  useTelemetryConsentStore.setState({ view: null })
  vi.clearAllMocks()
})

describe('useTelemetryConsentStore', () => {
  it('a read issued after a write answers with the written state', async () => {
    const host = fakeHost(VIEW)
    const { load, change } = useTelemetryConsentStore.getState()

    const writing = change({ noticed: true })
    const reading = load()
    await host.serveNewestFirst()
    await Promise.all([writing, reading])

    expect(useTelemetryConsentStore.getState().view).toEqual({ ...VIEW, noticed_at_ms: 1 })
    expect(host.mostInFlight).toBe(1)
  })

  it('a write issued after a read keeps the written state', async () => {
    const host = fakeHost(VIEW)
    const { load, change } = useTelemetryConsentStore.getState()

    const reading = load()
    const writing = change({ usage: 'granted', noticed: true })
    await host.serveNewestFirst()
    await Promise.all([reading, writing])

    expect(host.mostInFlight).toBe(1)
    expect(useTelemetryConsentStore.getState().view).toEqual({
      ...VIEW,
      usage: 'granted',
      noticed_at_ms: 1
    })
  })

  it('a request that throws does not hold back the next one', async () => {
    mocks.get.mockRejectedValueOnce(new Error('socket closed'))
    mocks.set.mockResolvedValue({ success: true, data: { ...VIEW, usage: 'denied' } })
    const { load, change } = useTelemetryConsentStore.getState()

    const failedRead = load().catch((error: Error) => error.message)
    const result = await change({ usage: 'denied' })

    expect(await failedRead).toBe('socket closed')
    expect(result.success).toBe(true)
    expect(useTelemetryConsentStore.getState().view).toEqual({ ...VIEW, usage: 'denied' })
  })

  it('a request that never answers holds the next one back only until it counts as stalled', async () => {
    vi.useFakeTimers()
    try {
      mocks.set.mockReturnValue(new Promise(() => {}))
      mocks.get.mockResolvedValue({ success: true, data: { ...VIEW, usage: 'granted' } })
      const { load, change } = useTelemetryConsentStore.getState()

      void change({ usage: 'granted' })
      const reading = load()
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS - 1)
      expect(mocks.get).not.toHaveBeenCalled()
      await vi.advanceTimersByTimeAsync(1)
      await reading

      expect(useTelemetryConsentStore.getState().view).toEqual({ ...VIEW, usage: 'granted' })
    } finally {
      vi.useRealTimers()
    }
  })

  it('keeps the last view when a write fails', async () => {
    mocks.get.mockResolvedValue({ success: true, data: VIEW })
    mocks.set.mockResolvedValue({ success: false, error: 'no', code: 'TELEMETRY_SAVE_FAILED' })
    const { load, change } = useTelemetryConsentStore.getState()

    await load()
    const result = await change({ usage: 'denied' })

    expect(result.success).toBe(false)
    expect(useTelemetryConsentStore.getState().view).toEqual(VIEW)
  })
})
