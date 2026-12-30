import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => false
}))

import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { startRemoteAccessSignIn } from './use-remote-access-summary'

const signInViaBrowserTab = vi.fn(async (_tab: Window | null) => true)
const signInViaSystemBrowser = vi.fn(async () => true)

function meta(appPublicUrl: string) {
  return {
    appPublicUrl,
    devAuthEnabled: false
  } as unknown as NonNullable<ReturnType<typeof useTroupeConnectStore.getState>['meta']>
}

beforeEach(() => {
  vi.clearAllMocks()
  useTroupeConnectStore.setState({
    signInViaBrowserTab,
    signInViaSystemBrowser,
    connectUrl: 'https://connect.usetroupe.dev',
    meta: null,
    error: null
  })
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('startRemoteAccessSignIn on the web', () => {
  it('on a self-hosted page: opens the tab inside the click, then polls', () => {
    const tab = { opener: window, closed: false, location: { href: 'about:blank' } }
    const open = vi.spyOn(window, 'open').mockReturnValue(tab as unknown as Window)
    const beforeLeave = vi.fn()

    startRemoteAccessSignIn({ beforeLeave, source: 'test' })

    // Synchronous: the tab opened before anything awaited.
    expect(open).toHaveBeenCalledWith('about:blank', '_blank')
    expect(signInViaBrowserTab).toHaveBeenCalledWith(tab)
    // The page stays: the setup flow is not remembered for a redirect.
    expect(beforeLeave).not.toHaveBeenCalled()
    expect(signInViaSystemBrowser).not.toHaveBeenCalled()
  })

  it('a blocked tab still polls, with no tab (Continue to GitHub follows)', () => {
    vi.spyOn(window, 'open').mockReturnValue(null)
    startRemoteAccessSignIn({ source: 'test' })
    expect(signInViaBrowserTab).toHaveBeenCalledWith(null)
  })

  it('on the app address Connect redirects back to: keeps the redirect', () => {
    useTroupeConnectStore.setState({ meta: meta(window.location.origin) })
    const open = vi.spyOn(window, 'open')
    const beforeLeave = vi.fn()
    // jsdom does not navigate; the redirect is seen through `beforeLeave`.
    vi.spyOn(console, 'error').mockImplementation(() => {})

    startRemoteAccessSignIn({ beforeLeave, source: 'test' })

    expect(beforeLeave).toHaveBeenCalled()
    expect(open).not.toHaveBeenCalled()
    expect(signInViaBrowserTab).not.toHaveBeenCalled()
  })
})
