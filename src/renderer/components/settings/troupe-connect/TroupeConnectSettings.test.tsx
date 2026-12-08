import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { TroupeConnectSettings } from './TroupeConnectSettings'

vi.mock('../SettingsLayout', () => ({
  useSettingsSectionVisible: () => true
}))

describe('TroupeConnectSettings', () => {
  const baseActions = {
    initialize: vi.fn().mockResolvedValue(undefined),
    refresh: vi.fn().mockResolvedValue(undefined),
    setConnectUrl: vi.fn(),
    signInDevOrToken: vi.fn().mockResolvedValue(true),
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
      error: null,
      quotaExceeded: null,
      composerTargetHostId: null,
      composerTargetRepo: null,
      ...baseActions
    })
  })

  it('renders plain-language signed-out state with Sign in with GitHub and collapsed Advanced disclosure', () => {
    render(<TroupeConnectSettings />)

    expect(screen.getByText('Sign in to Troupe Connect')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Sign in with GitHub' })).toBeTruthy()
    expect(screen.getByText(/Free includes up to 3 connected computers/i)).toBeTruthy()

    // Advanced disclosure is collapsed by default
    expect(screen.queryByText('End-to-end encrypted relay only')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /Advanced options/i }))
    expect(screen.getByText('End-to-end encrypted relay only')).toBeTruthy()
    expect(screen.getByText('Downloaded repositories folder')).toBeTruthy()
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
})
