import type { IpcResult } from '@shared/types/ipc.types'
import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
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

/** The host's rule: a refusal always applies, a grant older than the last refusal does not. */
function consentRule() {
  const refusedAt = { usage: 0, errors: 0 }
  return (state: TelemetryView, change: TelemetryConsentChange): TelemetryView => {
    const noticed = { ...state, noticed_at_ms: change.noticed ? 1 : state.noticed_at_ms }
    const answered = change.usage !== undefined || change.errors !== undefined
    if (state.consent_count === undefined) {
      return {
        ...noticed,
        usage: change.usage ?? state.usage,
        errors: change.errors ?? state.errors
      }
    }
    const count = state.consent_count + (answered ? 1 : 0)
    const next = { ...noticed, consent_count: count }
    for (const field of ['usage', 'errors'] as const) {
      const answer = change[field]
      if (answer === 'denied') refusedAt[field] = count
      const stale = change.consent_count !== undefined && refusedAt[field] > change.consent_count
      if (answer === 'denied' || (answer && !stale)) next[field] = answer
    }
    return next
  }
}

function heldHost(initial: TelemetryView) {
  let state = initial
  const rule = consentRule()
  const held: Array<() => void> = []
  const failed = new Set<number>()
  const lost = new Set<number>()
  mocks.get.mockImplementation(
    () =>
      new Promise<IpcResult<TelemetryView>>((resolve) => {
        held.push(() => resolve({ success: true, data: state }))
      })
  )
  mocks.set.mockImplementation(
    (change: TelemetryConsentChange) =>
      new Promise<IpcResult<TelemetryView>>((resolve) => {
        const index = held.length
        held.push(() => {
          if (failed.has(index)) {
            resolve({ success: false, error: 'no', code: 'TELEMETRY_SAVE_FAILED' })
            return
          }
          state = rule(state, change)
          if (lost.has(index)) {
            resolve({ success: false, error: 'connection lost', code: 'NETWORK' })
            return
          }
          resolve({ success: true, data: state })
        })
      })
  )
  return {
    get state() {
      return state
    },
    changeElsewhere(change: TelemetryConsentChange) {
      state = rule(state, change)
    },
    async serve(index: number) {
      await vi.advanceTimersByTimeAsync(0)
      held[index]?.()
      await vi.advanceTimersByTimeAsync(0)
    },
    async fail(index: number) {
      failed.add(index)
      await this.serve(index)
    },
    async loseReply(index: number) {
      lost.add(index)
      await this.serve(index)
    }
  }
}

beforeEach(() => {
  localStorage.clear()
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

  it('a write that answers after its stall and after a newer read still ends at the host state', async () => {
    vi.useFakeTimers()
    try {
      const host = heldHost(VIEW)
      const { load, change } = useTelemetryConsentStore.getState()

      void change({ usage: 'denied', noticed: true })
      void load()
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      await host.serve(1)
      await host.serve(0)
      await host.serve(2)

      expect(host.state).toEqual({ ...VIEW, usage: 'denied', noticed_at_ms: 1 })
      expect(useTelemetryConsentStore.getState().view).toEqual(host.state)
    } finally {
      vi.useRealTimers()
    }
  })

  it('sends the newer refusal again when an older save lands after its stall and undoes it', async () => {
    vi.useFakeTimers()
    try {
      const host = heldHost(VIEW)
      const { change } = useTelemetryConsentStore.getState()

      void change({ usage: 'granted', noticed: true })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      void change({ usage: 'denied', noticed: true })
      await vi.advanceTimersByTimeAsync(0)
      await host.serve(1)
      await host.serve(0)
      expect(host.state.usage).toBe('granted')
      for (const index of [2, 3]) {
        await host.serve(index)
      }

      expect(host.state.usage).toBe('denied')
      expect(useTelemetryConsentStore.getState().view?.usage).toBe('denied')
      expect(mocks.set).toHaveBeenCalledTimes(3)
    } finally {
      vi.useRealTimers()
    }
  })

  describe('a save that lands after its stall', () => {
    beforeEach(() => {
      vi.useFakeTimers()
    })
    afterEach(async () => {
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS * 3)
      vi.useRealTimers()
    })

    const sent = () => mocks.set.mock.calls.map(([change]) => change)

    it('does not turn usage back on after another device turned it off', async () => {
      const host = heldHost(VIEW)
      const { change, load } = useTelemetryConsentStore.getState()
      void change({ usage: 'granted', errors: 'denied', noticed: true })
      await host.serve(0)
      host.changeElsewhere({ usage: 'denied' })
      void load()
      await host.serve(1)
      expect(useTelemetryConsentStore.getState().view?.usage).toBe('denied')

      void change({ reset_install_id: true })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      await host.serve(2)

      expect(host.state.usage).toBe('denied')
      expect(sent()).toEqual([
        { usage: 'granted', errors: 'denied', noticed: true },
        { reset_install_id: true }
      ])
    })

    it('does not repeat a grant that failed', async () => {
      const host = heldHost({ ...VIEW, usage: 'denied', noticed_at_ms: 1 })
      const { change, load } = useTelemetryConsentStore.getState()
      void load()
      await host.serve(0)
      void change({ usage: 'granted' })
      await vi.advanceTimersByTimeAsync(0)
      await host.fail(1)

      void change({ errors: 'denied' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      await host.serve(2)

      expect(host.state.usage).toBe('denied')
      expect(sent()).toEqual([{ usage: 'granted' }, { errors: 'denied' }])
    })

    it('is refused again when it grants over a newer refusal from another device', async () => {
      const host = heldHost({ ...VIEW, usage: 'granted', noticed_at_ms: 1 })
      const { change, load } = useTelemetryConsentStore.getState()
      void load()
      await host.serve(0)
      void change({ usage: 'granted', errors: 'granted' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      host.changeElsewhere({ usage: 'denied' })
      void load()
      await vi.advanceTimersByTimeAsync(0)
      await host.serve(2)

      await host.serve(1)
      await host.serve(3)
      await host.serve(4)
      expect(host.state).toMatchObject({ usage: 'denied', errors: 'granted' })
      expect(sent()).toEqual([{ usage: 'granted', errors: 'granted' }, { usage: 'denied' }])
    })

    it('is refused again without its acquisition answer or its ID reset', async () => {
      const host = heldHost(VIEW)
      const { change } = useTelemetryConsentStore.getState()
      const once = { usage: 'granted', heard_from: 'friend', reset_install_id: true } as const
      void change(once)
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      void change({ usage: 'denied', noticed: true })
      await host.serve(1)

      await host.serve(0)
      await host.serve(2)
      await host.serve(3)
      expect(sent()).toEqual([once, { usage: 'denied', noticed: true }, { usage: 'denied' }])
    })

    it('is refused again when the newer refusal could not be saved, and only that', async () => {
      const host = heldHost(VIEW)
      const { change } = useTelemetryConsentStore.getState()
      void change({ usage: 'granted', errors: 'granted' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      void change({ usage: 'denied' })
      await host.fail(1)

      await host.serve(0)
      await host.serve(2)
      expect(host.state).toMatchObject({ usage: 'denied', errors: 'granted' })
      expect(sent()).toEqual([
        { usage: 'granted', errors: 'granted' },
        { usage: 'denied' },
        { usage: 'denied' }
      ])
    })

    it('is refused again when it granted over a newer refusal and its reply was lost', async () => {
      const host = heldHost(VIEW)
      const { change } = useTelemetryConsentStore.getState()
      void change({ usage: 'granted' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      void change({ usage: 'denied' })
      await host.serve(1)

      await host.loseReply(0)
      expect(host.state.usage).toBe('granted')
      await host.serve(2)
      expect(host.state.usage).toBe('denied')
      expect(sent()).toEqual([{ usage: 'granted' }, { usage: 'denied' }, { usage: 'denied' }])
    })

    it('is refused when it recorded the notice after a newer refusal that failed', async () => {
      const host = heldHost({ ...VIEW, usage: 'granted' })
      const { change } = useTelemetryConsentStore.getState()
      void change({ noticed: true })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      void change({ usage: 'denied', noticed: true })
      await host.fail(1)

      await host.serve(0)
      await host.serve(2)
      expect(host.state).toMatchObject({ usage: 'denied', noticed_at_ms: 1 })
      expect(sent()).toEqual([
        { noticed: true },
        { usage: 'denied', noticed: true },
        { usage: 'denied' }
      ])
    })

    it('keeps its refusal, because a grant is never sent again', async () => {
      const host = heldHost(VIEW)
      const { change } = useTelemetryConsentStore.getState()
      void change({ usage: 'denied' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      void change({ usage: 'granted' })
      await vi.advanceTimersByTimeAsync(0)
      await host.serve(1)

      await host.serve(0)
      await host.serve(2)
      expect(useTelemetryConsentStore.getState().view?.usage).toBe('denied')
      expect(sent()).toEqual([{ usage: 'denied' }, { usage: 'granted' }])
    })
  })

  it('after a hang, queued requests still go to the host one at a time', async () => {
    vi.useFakeTimers()
    try {
      const host = heldHost(VIEW)
      const { load, change } = useTelemetryConsentStore.getState()

      void change({ usage: 'denied' })
      void load()
      void load()
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      expect(mocks.get).toHaveBeenCalledTimes(1)

      await host.serve(1)
      expect(mocks.get).toHaveBeenCalledTimes(2)
      await host.serve(2)
    } finally {
      vi.useRealTimers()
    }
  })

  it('a read that never answers gives its caller a stalled failure', async () => {
    vi.useFakeTimers()
    try {
      mocks.get.mockReturnValue(new Promise(() => {}))
      let result: IpcResult<TelemetryView> | undefined
      void useTelemetryConsentStore
        .getState()
        .load()
        .then((reply) => {
          result = reply
        })

      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS - 1)
      expect(result).toBeUndefined()
      await vi.advanceTimersByTimeAsync(1)
      expect(result).toEqual({
        success: false,
        code: 'TELEMETRY_STALLED',
        error: 'The host did not answer in time.'
      })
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

  describe('the consent count', () => {
    const COUNTED: TelemetryView = { ...VIEW, usage: 'granted', noticed_at_ms: 1, consent_count: 4 }
    const sent = () => mocks.set.mock.calls.map(([change]) => change)

    beforeEach(() => {
      vi.useFakeTimers()
    })
    afterEach(async () => {
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS * 3)
      vi.useRealTimers()
    })

    async function readView(view: TelemetryView) {
      const host = heldHost(view)
      void useTelemetryConsentStore.getState().load()
      await host.serve(0)
      return host
    }

    it('goes with a grant and never with a refusal', async () => {
      const host = await readView(COUNTED)
      const { change } = useTelemetryConsentStore.getState()
      void change({ usage: 'denied' })
      await host.serve(1)
      void change({ errors: 'granted', noticed: true })
      await host.serve(2)
      void change({ reset_install_id: true })
      await host.serve(3)
      expect(sent()).toEqual([
        { usage: 'denied' },
        { errors: 'granted', noticed: true, consent_count: 5 },
        { reset_install_id: true }
      ])
    })

    it('is not sent to a host whose view has none', async () => {
      const host = await readView({ ...VIEW, usage: 'denied', noticed_at_ms: 1 })
      void useTelemetryConsentStore.getState().change({ usage: 'granted' })
      await host.serve(1)
      expect(sent()).toEqual([{ usage: 'granted' }])
      expect(host.state.usage).toBe('granted')
    })

    it('is the one the user saw, so a refusal read before the grant leaves still wins', async () => {
      const host = await readView(COUNTED)
      const { change, load } = useTelemetryConsentStore.getState()
      void load()
      void change({ usage: 'granted' })
      host.changeElsewhere({ usage: 'denied' })
      await host.serve(1)
      await host.serve(2)
      expect(sent()).toEqual([{ usage: 'granted', consent_count: 4 }])
      expect(host.state.usage).toBe('denied')
      expect(useTelemetryConsentStore.getState().view?.usage).toBe('denied')
    })

    it('lets the host ignore a late grant after a refusal elsewhere that was never read', async () => {
      const host = await readView(COUNTED)
      void useTelemetryConsentStore.getState().change({ usage: 'granted' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      host.changeElsewhere({ usage: 'denied' })
      await host.serve(1)
      expect(host.state.usage).toBe('denied')
    })

    it('turns a grant the host ignored into a failure, and the next press works', async () => {
      const host = await readView({ ...COUNTED, usage: 'denied' })
      host.changeElsewhere({ usage: 'granted' })
      host.changeElsewhere({ usage: 'denied' })
      const { change } = useTelemetryConsentStore.getState()
      const first = change({ usage: 'granted' })
      await host.serve(1)
      expect(await first).toMatchObject({ success: false, code: 'TELEMETRY_STALE_GRANT' })
      expect(useTelemetryConsentStore.getState().view).toEqual(host.state)

      const second = change({ usage: 'granted' })
      await host.serve(2)
      expect(await second).toMatchObject({ success: true, data: { usage: 'granted' } })
    })

    it('moves on with this client, so off and on again in a hurry ends on', async () => {
      const host = await readView(COUNTED)
      const { change } = useTelemetryConsentStore.getState()
      void change({ usage: 'denied' })
      void change({ usage: 'granted' })
      await host.serve(1)
      await host.serve(2)
      expect(host.state.usage).toBe('granted')
      expect(useTelemetryConsentStore.getState().view?.usage).toBe('granted')
    })

    it('does not move on over a refusal elsewhere between off and on again', async () => {
      const host = await readView(COUNTED)
      const { change } = useTelemetryConsentStore.getState()
      host.changeElsewhere({ errors: 'denied' })
      void change({ usage: 'denied' })
      void change({ errors: 'granted' })
      await host.serve(1)
      await host.serve(2)
      expect(host.state.errors).toBe('denied')
    })
  })

  describe('replies to two saves that both stalled', () => {
    beforeEach(() => {
      vi.useFakeTimers()
    })
    afterEach(async () => {
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS * 3)
      vi.useRealTimers()
    })

    it('are read again when they cross, so the page ends at the host state', async () => {
      const replies: Array<(result: IpcResult<TelemetryView>) => void> = []
      mocks.set.mockImplementation(() => new Promise((resolve) => replies.push(resolve)))
      const afterErrors: TelemetryView = { ...VIEW, usage: 'denied', errors: 'denied' }
      const afterBoth: TelemetryView = { ...afterErrors, usage: 'granted' }
      mocks.get.mockResolvedValue({ success: true, data: afterBoth })
      const { change } = useTelemetryConsentStore.getState()
      void change({ usage: 'granted' })
      void change({ errors: 'denied' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS * 2)

      replies[0]?.({ success: true, data: afterBoth })
      replies[1]?.({ success: true, data: afterErrors })
      await vi.advanceTimersByTimeAsync(0)

      expect(useTelemetryConsentStore.getState().view).toEqual(afterBoth)
    })

    it('are not read again after a late failure or a late read', async () => {
      const host = heldHost(VIEW)
      const { change, load } = useTelemetryConsentStore.getState()
      void change({ errors: 'denied' })
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      await host.fail(0)
      expect(mocks.get).not.toHaveBeenCalled()

      void load()
      await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      await host.serve(1)
      expect(mocks.get).toHaveBeenCalledTimes(1)
    })
  })

  it('a change that records the notice takes an unsaved No along', async () => {
    mocks.get.mockResolvedValue({ success: true, data: { ...VIEW, usage: 'granted' } })
    mocks.set.mockResolvedValueOnce({ success: false, error: 'no', code: 'TELEMETRY_SAVE_FAILED' })
    mocks.set.mockResolvedValue({
      success: true,
      data: { ...VIEW, usage: 'denied', errors: 'denied', noticed_at_ms: 1 }
    })
    const { load, change } = useTelemetryConsentStore.getState()
    await load()
    await change({ usage: 'denied', noticed: true })
    await change({ errors: 'denied', noticed: true })
    await change({ errors: 'granted', noticed: true })

    expect(mocks.set.mock.calls.map(([sent]) => sent)).toEqual([
      { usage: 'denied', noticed: true },
      { errors: 'denied', noticed: true, usage: 'denied' },
      { errors: 'granted', noticed: true }
    ])
  })
})
