import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const getJsonMock = vi.hoisted(() => vi.fn(() => new Promise(() => {})))
vi.mock('../ipc/http', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../ipc/http')>()),
  getJson: getJsonMock
}))
vi.mock('../log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

import {
  __resetActiveRemoteRouteForTesting,
  getActiveRemoteAuthHeaders,
  RELAY_CONNECT_AUTH_HEADER,
  setActiveRemoteRoute
} from '../active-remote-route'
import {
  _resetWebAuthGateForTesting,
  checkWebAuthGate,
  getWebAuthGateState
} from '../web-auth-gate'
import { loadPersistedConnectSession, savePersistedConnectSession } from './client'
import { CONNECT_SESSION_STORAGE_KEY } from './session-cache'

const ISSUER = 'https://connect.usetroupe.dev'

function session(token: string) {
  return { connectUrl: ISSUER, sessionToken: token, issuerPublicSpki: 'issuer', user: null }
}

describe('Connect session cache when localStorage refuses the write', () => {
  beforeEach(() => {
    localStorage.clear()
    savePersistedConnectSession(null)
    __resetActiveRemoteRouteForTesting()
    _resetWebAuthGateForTesting()
    getJsonMock.mockClear()
  })
  afterEach(() => {
    vi.restoreAllMocks()
    savePersistedConnectSession(null)
  })

  it('serves the in-memory session to the relay bearer instead of an older stored account', () => {
    localStorage.setItem(CONNECT_SESSION_STORAGE_KEY, JSON.stringify(session('tcs_old_account')))
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('quota', 'QuotaExceededError')
    })
    savePersistedConnectSession(session('tcs_new_account'))

    expect(loadPersistedConnectSession()?.sessionToken).toBe('tcs_new_account')
    expect(localStorage.getItem(CONNECT_SESSION_STORAGE_KEY)).toBeNull()
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: ISSUER, kind: 'relay' }
    })
    expect(getActiveRemoteAuthHeaders()[RELAY_CONNECT_AUTH_HEADER]).toBe('Bearer tcs_new_account')
  })

  it('lets the web auth gate pass on an in-memory session without probing', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('quota', 'QuotaExceededError')
    })
    savePersistedConnectSession(session('tcs_memory_only'))

    checkWebAuthGate()
    expect(getWebAuthGateState().status).toBe('ok')
    expect(getJsonMock).not.toHaveBeenCalled()
  })

  it('clears the in-memory session on sign-out', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('quota', 'QuotaExceededError')
    })
    savePersistedConnectSession(session('tcs_memory_only'))
    savePersistedConnectSession(null)
    expect(loadPersistedConnectSession()).toBeNull()
  })

  it('keeps the session in memory when the localStorage getter itself throws', () => {
    const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage')
    Object.defineProperty(globalThis, 'localStorage', {
      configurable: true,
      get() {
        throw new DOMException('denied', 'SecurityError')
      }
    })
    try {
      expect(() => savePersistedConnectSession(session('tcs_getter_throws'))).not.toThrow()
      expect(loadPersistedConnectSession()?.sessionToken).toBe('tcs_getter_throws')
    } finally {
      if (original) Object.defineProperty(globalThis, 'localStorage', original)
    }
  })
})
