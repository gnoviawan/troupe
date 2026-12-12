import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { SETTINGS_REVEAL_EVENT } from '../SettingsLayout'
import { TroupeConnectSettings } from './TroupeConnectSettings'
import { humanFleetStatus } from './troupe-connect-copy'

const { tauriRef, remotePolicyRef, admitsWritesRef, remoteStatusRef, hostWritesRef, postJsonMock } =
  vi.hoisted(() => {
    const hostWritesRef = { current: false as boolean | 'unreadable' }
    return {
      hostWritesRef,
      postJsonMock: vi.fn(async (_path: string, _body: unknown) =>
        hostWritesRef.current === 'unreadable'
          ? { success: false as const, error: 'unavailable', code: 'NETWORK_ERROR' }
          : { success: true as const, data: { remoteWrites: hostWritesRef.current } }
      ),
      tauriRef: { current: false },
      remotePolicyRef: {
        current: 'unrestricted' as 'unrestricted' | 'view-only' | 'off' | 'unresolved'
      },
      admitsWritesRef: { current: false },
      remoteStatusRef: {
        current: null as null | {
          allowWrites: boolean
          remotePolicy: 'unrestricted' | 'view-only' | 'off'
        }
      }
    }
  })

vi.mock('@/lib/ipc/http', async () => {
  const actual = await vi.importActual<typeof import('@/lib/ipc/http')>('@/lib/ipc/http')
  return {
    ...actual,
    postJson: (path: string, body: unknown, signal?: AbortSignal) =>
      path === '/server/tunnel/status' || path === '/server/remote-writes'
        ? postJsonMock(path, body)
        : actual.postJson(path, body, signal)
  }
})

vi.mock('@/lib/tauri-runtime', async () => {
  const actual = await vi.importActual<typeof import('@/lib/tauri-runtime')>('@/lib/tauri-runtime')
  return { ...actual, isTauriContext: () => tauriRef.current }
})

vi.mock('@/hooks/use-server-remote-policy', async () => {
  const actual = await vi.importActual<typeof import('@/hooks/use-server-remote-policy')>(
    '@/hooks/use-server-remote-policy'
  )
  return { ...actual, useServerRemotePolicy: () => remotePolicyRef.current }
})

vi.mock('@/hooks/use-server-admits-remote-writes', () => ({
  useServerAdmitsRemoteWrites: () => admitsWritesRef.current
}))

vi.mock('@/stores/remote-status-store', async () => {
  const actual = await vi.importActual<typeof import('@/stores/remote-status-store')>(
    '@/stores/remote-status-store'
  )
  return { ...actual, useRemoteStatus: () => remoteStatusRef.current }
})

vi.mock('../SettingsLayout', () => ({
  SETTINGS_REVEAL_EVENT: 'settings:reveal',
  useSettingsSectionVisible: () => true
}))

describe('TroupeConnectSettings', () => {
  const baseActions = {
    initialize: vi.fn().mockResolvedValue(undefined),
    refresh: vi.fn().mockResolvedValue(undefined),
    setConnectUrl: vi.fn(),
    saveConnectUrl: vi.fn().mockResolvedValue(undefined),
    signInDevOrToken: vi.fn().mockResolvedValue(true),
    signInViaSystemBrowser: vi.fn().mockResolvedValue(true),
    signOut: vi.fn().mockResolvedValue(undefined),
    linkCurrentHost: vi.fn().mockResolvedValue(true),
    unlinkCurrentHost: vi.fn().mockResolvedValue(undefined),
    updateCurrentHostSettings: vi.fn().mockResolvedValue(undefined),
    approvePendingHost: vi.fn().mockResolvedValue(true),
    removeFleetHost: vi.fn().mockResolvedValue(undefined),
    setComposerTargetHostId: vi.fn(),
    setComposerTargetRepo: vi.fn(),
    clearError: vi.fn()
  }

  beforeEach(() => {
    vi.clearAllMocks()
    tauriRef.current = false
    remotePolicyRef.current = 'unrestricted'
    admitsWritesRef.current = false
    remoteStatusRef.current = null
    hostWritesRef.current = false
    useTroupeConnectStore.setState({
      initialized: true,
      loading: false,
      linkingHost: false,
      connectUrl: 'https://connect.usetroupe.dev',
      meta: {
        connectPublicUrl: 'https://connect.usetroupe.dev',
        appPublicUrl: 'https://app.usetroupe.dev',
        issuerPublicSpki: 'spki-test',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        devAuthEnabled: false
      },
      session: null,
      entitlement: null,
      fleetHosts: [],
      pendingRequests: [],
      githubRepos: [],
      hostStatus: {
        linked: false,
        connectUrl: 'https://connect.usetroupe.dev',
        hostId: 'host-local',
        displayName: 'Studio Mac',
        accountId: null,
        githubLogin: null,
        e2eeOnly: false,
        relayConnected: false,
        tunnelActive: false,
        tunnelHostname: null,
        workspaceRoot: '/Users/dev/Troupe',
        lastError: null
      },
      savingConnectUrl: false,
      error: null,
      quotaExceeded: null,
      composerTargetHostId: null,
      composerTargetRepo: null,
      ...baseActions
    })
  })

  it('saves the Connect URL through the host write, even without host status', () => {
    useTroupeConnectStore.setState({ hostStatus: null })
    render(<TroupeConnectSettings />)
    fireEvent.change(screen.getByLabelText('Troupe Connect server'), {
      target: { value: 'https://connect.self.test:8443' }
    })
    fireEvent.click(
      screen.getByLabelText('Troupe Connect server').parentElement!.querySelector('button')!
    )
    expect(baseActions.saveConnectUrl).toHaveBeenCalledWith('https://connect.self.test:8443')
    expect(baseActions.setConnectUrl).not.toHaveBeenCalled()
  })

  it('keeps sign-in disabled, with a reason, while the host saves the Connect URL', () => {
    useTroupeConnectStore.setState({ savingConnectUrl: true })
    render(<TroupeConnectSettings />)
    expect(screen.getByRole('button', { name: 'Sign in with GitHub' })).toBeDisabled()
    expect(screen.getByRole('status')).toHaveTextContent(
      'Saving the Troupe Connect server on this computer'
    )
  })

  it('renders plain-language signed-out state with Sign in with GitHub and force-mounted collapsed Advanced disclosure', () => {
    render(<TroupeConnectSettings />)

    expect(screen.getByText('Sign in to Troupe Connect')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Sign in with GitHub' })).toBeTruthy()
    expect(screen.getByText(/Free includes up to 3 connected computers/i)).toBeTruthy()

    // Advanced disclosure is collapsed by default, but #setting-troupe-connect-e2ee-only stays mounted inside [hidden]
    const e2eeRow = document.getElementById('setting-troupe-connect-e2ee-only')
    expect(e2eeRow).not.toBeNull()
    expect(e2eeRow?.closest('[hidden]')).not.toBeNull()

    fireEvent.click(screen.getByRole('button', { name: /Advanced/i }))
    expect(e2eeRow?.closest('[hidden]')).toBeNull()
    expect(screen.getByText('End-to-end encrypted relay only')).toBeTruthy()
    expect(screen.getByText('Downloaded repositories folder')).toBeTruthy()
  })

  it('keeps #setting-troupe-connect-e2ee-only mounted when hostStatus is null and reveals on SETTINGS_REVEAL_EVENT', () => {
    useTroupeConnectStore.setState({ hostStatus: null })
    render(<TroupeConnectSettings />)

    const e2eeRow = document.getElementById('setting-troupe-connect-e2ee-only')
    expect(e2eeRow).not.toBeNull()
    expect(e2eeRow?.closest('[hidden]')).not.toBeNull()

    const switchControl = document.getElementById('troupe-connect-e2ee-only')
    expect(switchControl?.hasAttribute('disabled')).toBe(true)

    act(() => {
      e2eeRow!.dispatchEvent(new CustomEvent(SETTINGS_REVEAL_EVENT, { bubbles: true }))
    })
    expect(e2eeRow?.closest('[hidden]')).toBeNull()
  })

  it('renders signed-in fleet computers, Free 3-computer entitlement, and 6-digit headless server approval', () => {
    const approveSpy = vi.fn().mockResolvedValue(true)
    useTroupeConnectStore.setState({
      session: {
        connectUrl: 'https://connect.usetroupe.dev',
        sessionToken: 'tok_test',
        issuerPublicSpki: 'spki-test',
        user: {
          githubUserId: 101,
          githubLogin: 'gnoviawan',
          avatarUrl: null
        }
      },
      entitlement: {
        plan: 'free',
        maxHosts: 3,
        activeHosts: 2
      },
      fleetHosts: [
        {
          hostId: 'host-local',
          displayName: 'Studio Mac',
          publicSpki: 'spki-1',
          managedHostname: 'host-local.connect.usetroupe.dev',
          e2eeOnly: false,
          online: true,
          relayConnected: true,
          lastSeenAtMs: Date.now(),
          routes: [{ kind: 'tunnel', url: 'https://host-local.connect.usetroupe.dev' }],
          repos: ['gnoviawan/troupe']
        },
        {
          hostId: 'host-vps',
          displayName: 'Cloud Ubuntu VPS',
          publicSpki: 'spki-2',
          managedHostname: null,
          e2eeOnly: true,
          online: true,
          relayConnected: true,
          lastSeenAtMs: Date.now(),
          routes: [{ kind: 'relay', url: 'https://connect.usetroupe.dev' }],
          repos: []
        }
      ],
      pendingRequests: [
        {
          requestId: 'req_99',
          code: '482910',
          hostId: 'host-mini',
          displayName: 'Office Mac Mini',
          createdAtMs: Date.now(),
          expiresAtMs: Date.now() + 300_000
        }
      ],
      approvePendingHost: approveSpy
    })

    render(<TroupeConnectSettings />)

    expect(screen.getAllByText('Free · 2 of 3 computers').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText(/@gnoviawan/)).toBeTruthy()
    expect(screen.getByText(/Online · Cloud/)).toBeTruthy()
    expect(screen.getByText(/Online · Encrypted relay/)).toBeTruthy()

    // Approve 6-digit headless request
    expect(screen.getByText('Office Mac Mini')).toBeTruthy()
    const codeInput = screen.getByLabelText('Verification code for Office Mac Mini')
    fireEvent.change(codeInput, { target: { value: '482910' } })
    fireEvent.click(screen.getByRole('button', { name: 'Approve' }))
    expect(approveSpy).toHaveBeenCalledWith('req_99', '482910')
  })

  it('surfaces the 3-computer Free plan limit notice when linking a 4th computer fails', () => {
    useTroupeConnectStore.setState({
      session: {
        connectUrl: 'https://connect.usetroupe.dev',
        sessionToken: 'tok_test',
        issuerPublicSpki: 'spki-test',
        user: {
          githubUserId: 101,
          githubLogin: 'gnoviawan',
          avatarUrl: null
        }
      },
      quotaExceeded: {
        plan: 'free',
        maxHosts: 3,
        activeHosts: 3,
        message: 'Free plan allows up to 3 linked computers'
      }
    })

    render(<TroupeConnectSettings />)
    expect(screen.getByText(/Computer limit reached \(3 of 3\)/i)).toBeTruthy()
    expect(screen.getByText(/Free plan allows up to 3 linked computers/i)).toBeTruthy()
  })

  it('distinguishes Online · Same Wi-Fi (lan) vs Online · Tailnet (tailnet) in humanFleetStatus', () => {
    expect(
      humanFleetStatus({
        online: false,
        e2eeOnly: false,
        routes: [{ kind: 'lan', url: 'http://192.168.1.2:7777' }]
      })
    ).toBe('Offline')

    // In test environment location.protocol is 'http:'
    expect(
      humanFleetStatus({
        online: true,
        e2eeOnly: false,
        routes: [{ kind: 'lan', url: 'http://192.168.1.2:7777' }]
      })
    ).toBe('Online · Same Wi-Fi')

    expect(
      humanFleetStatus({
        online: true,
        e2eeOnly: false,
        routes: [{ kind: 'tailnet', url: 'http://100.64.0.5:7777' }]
      })
    ).toBe('Online · Tailnet')

    expect(
      humanFleetStatus({
        online: true,
        e2eeOnly: true,
        routes: [{ kind: 'tailnet', url: 'https://box.tailnet.ts.net' }]
      })
    ).toBe('Online · Tailnet')
  })

  describe('view-only warning for Connect devices', () => {
    const linkedStatus = () => ({
      ...useTroupeConnectStore.getState().hostStatus!,
      linked: true,
      relayConnected: true
    })
    const notice = () => screen.queryByTestId('troupe-connect-view-only-notice')

    it('warns on a linked host whose remote writes are off', async () => {
      useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
      render(<TroupeConnectSettings />)
      await waitFor(() => expect(notice()).not.toBeNull())
      expect(postJsonMock).toHaveBeenCalledWith('/server/tunnel/status', {})
      expect(screen.getByText('Devices on Troupe Connect can only view')).toBeTruthy()
      expect(
        screen.getByText('Turn on Allow full control above to let them make changes.')
      ).toBeTruthy()
    })

    it("uses the host's remote-write setting, not this browser's write admission", async () => {
      // A localhost owner is admitted to write even while remote writes are off.
      admitsWritesRef.current = true
      hostWritesRef.current = false
      useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
      render(<TroupeConnectSettings />)
      await waitFor(() => expect(notice()).not.toBeNull())
    })

    it('stays hidden while the host setting is unreadable', async () => {
      hostWritesRef.current = 'unreadable'
      useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
      render(<TroupeConnectSettings />)
      await waitFor(() => expect(postJsonMock).toHaveBeenCalledWith('/server/tunnel/status', {}))
      await new Promise((resolve) => setTimeout(resolve, 0))
      expect(notice()).toBeNull()
    })

    it('reads Allow full control from the desktop remote status', () => {
      tauriRef.current = true
      remoteStatusRef.current = { allowWrites: false, remotePolicy: 'unrestricted' }
      useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
      const { unmount } = render(<TroupeConnectSettings />)
      expect(notice()).not.toBeNull()
      unmount()

      remoteStatusRef.current = { allowWrites: true, remotePolicy: 'unrestricted' }
      render(<TroupeConnectSettings />)
      expect(notice()).toBeNull()
    })

    it('hides when the host is not linked', () => {
      render(<TroupeConnectSettings />)
      expect(notice()).toBeNull()
    })

    it('hides when the host allows remote writes', async () => {
      hostWritesRef.current = true
      useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
      render(<TroupeConnectSettings />)
      await waitFor(() => expect(postJsonMock).toHaveBeenCalledWith('/server/tunnel/status', {}))
      await new Promise((resolve) => setTimeout(resolve, 0))
      expect(notice()).toBeNull()
    })

    it('turns on Allow full control on the host with the host-local credential (#2840)', async () => {
      window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
      const sent: Array<{ url: string; headers: Record<string, string>; body: unknown }> = []
      const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
        const url = String(input)
        if (!url.endsWith('/server/remote-writes')) throw new Error(`unexpected fetch ${url}`)
        const body = JSON.parse(String(init?.body)) as { allowWrites: boolean }
        sent.push({ url, headers: init?.headers as Record<string, string>, body })
        hostWritesRef.current = body.allowWrites
        return new Response(
          JSON.stringify({ success: true, data: { remoteWrites: body.allowWrites } }),
          { headers: { 'content-type': 'application/json' } }
        )
      })
      try {
        useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
        render(<TroupeConnectSettings />)
        await waitFor(() => expect(notice()).not.toBeNull())
        const toggle = screen.getByRole('switch', { name: 'Allow full control' })
        expect(toggle.getAttribute('aria-checked')).toBe('false')
        expect(toggle).not.toBeDisabled()
        fireEvent.click(toggle)
        await waitFor(() => expect(sent).toHaveLength(1))
        expect(sent[0].body).toEqual({ allowWrites: true })
        expect(sent[0].headers['x-troupe-host-local']).toBe('host-local-proof')
        expect(postJsonMock).not.toHaveBeenCalledWith('/server/remote-writes', expect.anything())
        await waitFor(() => expect(notice()).toBeNull())
        expect(
          screen.getByRole('switch', { name: 'Allow full control' }).getAttribute('aria-checked')
        ).toBe('true')
      } finally {
        fetchSpy.mockRestore()
        window.sessionStorage.removeItem('troupe.hostLocalToken')
      }
    })

    it('disables Allow full control with a reason in a browser without the host-local credential', async () => {
      window.sessionStorage.removeItem('troupe.hostLocalToken')
      const fetchSpy = vi.spyOn(globalThis, 'fetch')
      try {
        useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
        render(<TroupeConnectSettings />)
        await waitFor(() => expect(notice()).not.toBeNull())
        const toggle = screen.getByRole('switch', { name: 'Allow full control' })
        expect(toggle).toBeDisabled()
        expect(
          screen.getByText(
            'Change this from Troupe on the host computer. This browser cannot change host settings.'
          )
        ).toBeTruthy()
        fireEvent.click(toggle)
        await new Promise((resolve) => setTimeout(resolve, 0))
        expect(fetchSpy).not.toHaveBeenCalled()
      } finally {
        fetchSpy.mockRestore()
      }
    })

    it('locks Allow full control with the administrator text under a view-only policy', async () => {
      remotePolicyRef.current = 'view-only'
      useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
      render(<TroupeConnectSettings />)
      const toggle = await screen.findByRole('switch', { name: 'Allow full control' })
      expect(toggle).toBeDisabled()
      expect(screen.getByText('Limited to view-only by your administrator')).toBeTruthy()
    })

    it('hides when the administrator policy forces view-only, off, or is unresolved', () => {
      useTroupeConnectStore.setState({ hostStatus: linkedStatus() })
      for (const policy of ['view-only', 'off', 'unresolved'] as const) {
        remotePolicyRef.current = policy
        const { unmount } = render(<TroupeConnectSettings />)
        expect(notice()).toBeNull()
        unmount()
      }
    })
  })
})
