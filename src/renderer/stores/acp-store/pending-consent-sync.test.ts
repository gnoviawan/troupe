/**
 * Issue #3596: the host's list of open browser and Computer Use requests a
 * (re)subscribe carries is installed into their stores.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'

const { answerBrowserMock, answerComuMock } = vi.hoisted(() => ({
  answerBrowserMock: vi.fn(),
  answerComuMock: vi.fn()
}))

vi.mock('sonner', () => ({ toast: { error: vi.fn(), warning: vi.fn(), success: vi.fn() } }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('@/lib/browser-consent-api', async (importActual) => ({
  ...(await importActual<typeof import('@/lib/browser-consent-api')>()),
  answerBrowserConsent: answerBrowserMock
}))
vi.mock('@/lib/comu-policy-api', async (importActual) => ({
  ...(await importActual<typeof import('@/lib/comu-policy-api')>()),
  answerComuConsent: answerComuMock
}))

import { readPendingPrompts } from '@/lib/acp-transport/pending-permissions'
import { useAcpStore } from '@/stores/acp-store'
import { useComuControlStore } from '../comu-control-store'
import { syncPendingConsents } from './pending-consent-sync'
import { resetClosedRequestsForTesting, syncPendingPrompts } from './pending-permission-sync'
import { historySeqWatermarks } from './shared-state'
import { FRESH } from './testkit'

const SID = 'sess-1'

function request(kind: 'browser' | 'comu', id: string, sessionId = SID) {
  const about =
    kind === 'browser'
      ? { browser: { origin: 'https://example.com', targetUrl: 'https://example.com/' } }
      : { comu: { appName: 'Notes', appId: 'com.example.notes' } }
  return {
    sessionId,
    requestId: `host:${id}`,
    toolCall: { toolCallId: null, title: 'Open' },
    options: [{ optionId: 'allow_session' }, { optionId: 'deny' }],
    _meta: { termul: { origin_kind: kind, ...about } }
  }
}

type Request = ReturnType<typeof request>

/** The host's reply, read as the transport reads it. */
const subscribe = (requests: Request[] | undefined, sessionId = SID) => {
  const prompts = readPendingPrompts(sessionId, {
    pendingPermissions: [],
    pendingConsents: requests
  })
  syncPendingPrompts(useAcpStore.getState, useAcpStore.setState, sessionId, prompts)
  if (prompts.consents) {
    syncPendingConsents(useAcpStore.getState, useAcpStore.setState, sessionId, prompts.consents)
  }
}
const arrive = (event: Request) => useAcpStore.getState()._onPermissionRequest(event as never)
const close = (event: Request) =>
  useAcpStore.getState()._onBrowserTicketClosed({ ...event, outcome: 'deny' } as never)
const shown = () =>
  [
    ...Object.keys(useAcpStore.getState().pendingBrowserConsents),
    ...Object.keys(useComuControlStore.getState().pendingConsents)
  ].sort()

beforeEach(() => {
  useAcpStore.setState({ ...FRESH, pendingBrowserConsents: {} })
  useComuControlStore.setState({ pendingConsents: {} })
  historySeqWatermarks.clear()
  resetClosedRequestsForTesting()
  answerBrowserMock.mockReset()
  answerComuMock.mockReset()
})

describe('syncPendingConsents', () => {
  it('shows the requests that were raised while the client was away', () => {
    historySeqWatermarks.set(SID, 40)
    subscribe([request('browser', 'b'), request('comu', 'c')])
    expect(shown()).toEqual(['host:b', 'host:c'])
    expect(useAcpStore.getState().pendingPermissions).toEqual({})
  })

  it('drops the requests that closed while the client was away, in this chat only', () => {
    arrive(request('browser', 'b'))
    arrive(request('comu', 'c'))
    arrive(request('browser', 'b2', 'sess-2'))
    arrive(request('comu', 'c2', 'sess-2'))
    subscribe([])
    expect(shown()).toEqual(['host:b2', 'host:c2'])
  })

  it('keeps what it has when an older host sends no list', () => {
    arrive(request('browser', 'b'))
    arrive(request('comu', 'c'))
    subscribe(undefined)
    expect(shown()).toEqual(['host:b', 'host:c'])
  })

  it('leaves a request gone whose close overtook the list', () => {
    const [browser, comu] = [request('browser', 'b'), request('comu', 'c')]
    close(browser)
    close(comu)
    subscribe([browser, comu])
    expect(shown()).toEqual([])
  })

  it.each([
    ['browser' as const, answerBrowserMock],
    ['comu' as const, answerComuMock]
  ])('leaves an answered %s request gone, and brings it back only while it is open', async (kind, answer) => {
    const event = request(kind, 'x')
    const respond = () =>
      kind === 'browser'
        ? useAcpStore.getState().respondBrowserConsent('host:x', 'deny')
        : useComuControlStore.getState().respondConsent('host:x', 'deny')
    let finish: (result: string) => void = () => {}
    answer.mockImplementation(() => new Promise((resolve) => (finish = resolve)))
    arrive(event)

    respond()
    subscribe([event])
    expect(shown()).toEqual([])
    finish('refused')
    await vi.waitFor(() => expect(shown()).toEqual(['host:x']))

    respond()
    subscribe([])
    finish('refused')
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(shown()).toEqual([])
  })
})
