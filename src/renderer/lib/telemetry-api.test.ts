import type { IpcResult } from '@shared/types/ipc.types'
import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { afterEach, describe, expect, it, vi } from 'vitest'

const { mockFetch, mockIsTauriContext, mockInvoke, mockLog } = vi.hoisted(() => ({
  mockFetch: vi.fn(),
  mockIsTauriContext: vi.fn(),
  mockInvoke: vi.fn(),
  mockLog: vi.fn(() => Promise.resolve())
}))

vi.mock('./tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./tauri-runtime')>()),
  isTauriContext: mockIsTauriContext
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mockInvoke }))
vi.mock('./log-api', () => ({ logFrontendError: mockLog }))

import { setActiveHostId } from './host-context'
import {
  answersChange,
  needsNotice,
  reportChatsOpened,
  telemetryApi,
  unsavedUsageRefusal
} from './telemetry-api'

const FRESH: TelemetryView = {
  install_id: '3f9c2e71-8a4d-4b0e-9d6a-1c5f7e0ba21b',
  anonymous: true,
  usage: 'granted',
  errors: 'undecided',
  noticed_at_ms: null,
  disabled_by: null,
  disabled_by_var: null
}

class FakeHost {
  view: TelemetryView = { ...FRESH }

  apply(change: TelemetryConsentChange): IpcResult<TelemetryView> {
    if ('path' in change) return { success: false, error: 'bad', code: 'INVALID_CONSENT' }
    this.view = {
      ...this.view,
      ...(change.usage ? { usage: change.usage } : {}),
      ...(change.errors ? { errors: change.errors } : {}),
      ...(change.noticed && this.view.noticed_at_ms === null ? { noticed_at_ms: 42 } : {})
    }
    return { success: true, data: { ...this.view } }
  }
}

function wire(host: FakeHost): void {
  mockInvoke.mockImplementation(
    async (command: string, args: { change?: TelemetryConsentChange }) => {
      if (command === 'telemetry_get') return { success: true, data: { ...host.view } }
      if (command === 'telemetry_set' && args.change) return host.apply(args.change)
      throw new Error(`unexpected command ${command}`)
    }
  )
  mockFetch.mockImplementation(async (url: string, init?: RequestInit) => {
    const path = url.replace(/^https?:\/\/[^/]+/, '')
    if (path !== '/api/telemetry') throw new Error(`unexpected path ${path}`)
    const reply =
      init?.method === 'PUT'
        ? host.apply(JSON.parse(String(init.body)))
        : { success: true, data: { ...host.view } }
    return {
      ok: true,
      status: 200,
      statusText: 'OK',
      json: () => Promise.resolve(reply)
    } as Response
  })
  vi.stubGlobal('fetch', mockFetch)
}

async function run(): Promise<unknown[]> {
  return [
    await telemetryApi.get(),
    await telemetryApi.set({ noticed: true, usage: 'denied' }),
    await telemetryApi.set({ errors: 'granted' })
  ]
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.clearAllMocks()
})

describe('telemetry facade', () => {
  it('reports an onboarding step through the Tauri command and the web route with one body', async () => {
    const reply = { success: true, data: null }
    mockIsTauriContext.mockReturnValue(true)
    mockInvoke.mockResolvedValue(reply)
    expect(
      await telemetryApi.reportOnboardingStep({ step: 'privacy', outcome: 'skipped' })
    ).toEqual(reply)
    expect(mockInvoke).toHaveBeenCalledWith('telemetry_onboarding_step', {
      report: { step: 'privacy', outcome: 'skipped' }
    })

    mockIsTauriContext.mockReturnValue(false)
    mockFetch.mockResolvedValue({
      ok: true,
      status: 200,
      statusText: 'OK',
      json: () => Promise.resolve(reply)
    } as Response)
    vi.stubGlobal('fetch', mockFetch)
    expect(
      await telemetryApi.reportOnboardingStep({ step: 'privacy', outcome: 'skipped' })
    ).toEqual(reply)
    const [url, init] = mockFetch.mock.calls[0] as [string, RequestInit]
    expect(url.replace(/^https?:\/\/[^/]+/, '')).toBe('/api/telemetry/onboarding-step')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ step: 'privacy', outcome: 'skipped' })
  })

  it('reports chat open times with the client that measured them', async () => {
    const reply = { success: true, data: null }
    mockIsTauriContext.mockReturnValue(true)
    mockInvoke.mockResolvedValue(reply)
    reportChatsOpened([120, 480])
    expect(mockInvoke).toHaveBeenCalledWith('telemetry_chats_opened', {
      report: { client: 'react-desktop', latencies_ms: [120, 480] }
    })

    mockIsTauriContext.mockReturnValue(false)
    mockFetch.mockResolvedValue({
      ok: true,
      status: 200,
      statusText: 'OK',
      json: () => Promise.resolve(reply)
    } as Response)
    vi.stubGlobal('fetch', mockFetch)
    reportChatsOpened([120])
    await vi.waitFor(() => expect(mockFetch).toHaveBeenCalledTimes(1))
    const [url, init] = mockFetch.mock.calls[0] as [string, RequestInit]
    expect(url.replace(/^https?:\/\/[^/]+/, '')).toBe('/api/telemetry/chats-opened')
    expect(JSON.parse(String(init.body))).toEqual({
      client: 'react-web',
      latencies_ms: [120],
      page_age_ms: expect.any(Number)
    })
  })

  it('returns the same results through the Tauri commands and /api/telemetry', async () => {
    mockIsTauriContext.mockReturnValue(true)
    wire(new FakeHost())
    const desktop = await run()
    expect(mockFetch).not.toHaveBeenCalled()

    mockIsTauriContext.mockReturnValue(false)
    mockInvoke.mockReset()
    wire(new FakeHost())
    const web = await run()
    expect(mockInvoke).not.toHaveBeenCalled()

    expect(web).toEqual(desktop)
    expect(desktop[2]).toEqual({
      success: true,
      data: { ...FRESH, usage: 'denied', errors: 'granted', noticed_at_ms: 42 }
    })
  })

  it('logs a refused change by its field names only', async () => {
    mockIsTauriContext.mockReturnValue(true)
    wire(new FakeHost())
    await telemetryApi.set({ path: '/home/me' } as unknown as TelemetryConsentChange)
    expect(mockLog).toHaveBeenCalledWith({
      level: 'warn',
      source: 'telemetry-api',
      message: 'change consent (path) failed: code=INVALID_CONSENT'
    })
  })
})

describe('answersChange', () => {
  it.each([
    [
      { usage: true, errors: false },
      { noticed: true, usage: 'granted', errors: 'denied' }
    ],
    [
      { usage: false, errors: true },
      { noticed: true, usage: 'denied', errors: 'granted' }
    ]
  ] as const)('%o sends %o', (answers, expected) => {
    expect(answersChange(answers)).toEqual(expected)
  })
})

describe('needsNotice', () => {
  it('is true only for a host with no notice and no off switch', () => {
    expect(needsNotice(FRESH)).toBe(true)
    expect(needsNotice({ ...FRESH, noticed_at_ms: 1 })).toBe(false)
    expect(needsNotice({ ...FRESH, disabled_by: 'ci', disabled_by_var: 'CI' })).toBe(false)
  })
})

describe('unsavedUsageRefusal', () => {
  afterEach(() => {
    setActiveHostId('local')
    localStorage.clear()
  })

  it('belongs to one computer and lasts until it is cleared', () => {
    setActiveHostId('desk')
    unsavedUsageRefusal.keep()
    setActiveHostId('laptop')
    expect(unsavedUsageRefusal.read()).toBe(false)
    setActiveHostId('desk')
    expect(unsavedUsageRefusal.read()).toBe(true)
    unsavedUsageRefusal.clear()
    expect(unsavedUsageRefusal.read()).toBe(false)
  })
})
