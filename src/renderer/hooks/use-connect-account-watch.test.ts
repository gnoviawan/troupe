import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(async () => {}) }))

import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useConnectionStatusStore } from '@/stores/connection-status-store'
import {
  ACCOUNT_WATCH_MIN_GAP_MS,
  ACCOUNT_WATCH_MS,
  useConnectAccountWatch
} from './use-connect-account-watch'

const session = {
  connectUrl: 'https://connect.example.test',
  sessionToken: 'tcs_1',
  issuerPublicSpki: '',
  user: null
}
const realRefresh = useTroupeConnectStore.getState().refresh
const refresh = vi.fn(async () => {})
const visibility = (state: DocumentVisibilityState) =>
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(state)
const pass = (ms: number) => act(() => vi.advanceTimersByTime(ms))
const channel = (state: 'connected' | 'reconnecting') =>
  act(() => useConnectionStatusStore.getState().setControlChannel(state))

describe('useConnectAccountWatch (#3461)', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    refresh.mockClear()
    visibility('visible')
    act(() => useTroupeConnectStore.setState({ session, refresh }))
    channel('connected')
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    act(() =>
      useTroupeConnectStore.setState({ session: null, refresh: realRefresh, loading: false })
    )
  })

  it('reads the account every 30 s, quietly, until sign-out', () => {
    renderHook(() => useConnectAccountWatch())
    expect(refresh).not.toHaveBeenCalled()
    pass(ACCOUNT_WATCH_MS * 2)
    expect(refresh.mock.calls).toEqual([[{ background: true }], [{ background: true }]])
    act(() => useTroupeConnectStore.setState({ session: null }))
    pass(ACCOUNT_WATCH_MS * 2)
    expect(refresh).toHaveBeenCalledTimes(2)
  })

  it('does not read while the window is hidden, and reads when it is shown again', () => {
    renderHook(() => useConnectAccountWatch())
    visibility('hidden')
    pass(ACCOUNT_WATCH_MS * 3)
    expect(refresh).not.toHaveBeenCalled()
    visibility('visible')
    act(() => void document.dispatchEvent(new Event('visibilitychange')))
    expect(refresh).toHaveBeenCalledTimes(1)
  })

  it('reads at once when a link drops, and at most every 5 s when it flaps', () => {
    renderHook(() => useConnectAccountWatch())
    pass(ACCOUNT_WATCH_MIN_GAP_MS)
    channel('reconnecting')
    expect(refresh).toHaveBeenCalledTimes(1)
    for (let i = 0; i < 4; i += 1) {
      channel('connected')
      channel('reconnecting')
    }
    expect(refresh).toHaveBeenCalledTimes(1)
    pass(ACCOUNT_WATCH_MIN_GAP_MS)
    expect(refresh).toHaveBeenCalledTimes(2)
  })

  it('waits for a read that is already on its way, then reads once more', () => {
    renderHook(() => useConnectAccountWatch())
    pass(ACCOUNT_WATCH_MIN_GAP_MS)
    act(() => useTroupeConnectStore.setState({ loading: true }))
    pass(ACCOUNT_WATCH_MIN_GAP_MS)
    channel('reconnecting')
    expect(refresh).not.toHaveBeenCalled()
    act(() => useTroupeConnectStore.setState({ loading: false }))
    pass(ACCOUNT_WATCH_MIN_GAP_MS)
    expect(refresh).toHaveBeenCalledTimes(1)
  })
})
