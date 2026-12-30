/**
 * Tests for the web-only Server preferences page (gh-1105).
 *
 * The page is hidden on the desktop runtime (mirror of UpdatesSection's
 * web filter). On web it loads `webSetupApi.getServerConfig()` and hosts the
 * setup wizard in reconfigure mode. `webSetupApi` is owned by a parallel
 * slice — mocked per the settled contract.
 */

import type { ServerSetupAnswers } from '@shared/types/server-setup.types'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { api, tauriRef, remotePolicyRef, retryServerRemotePolicyMock, createPairingMock } =
  vi.hoisted(() => ({
    api: { getServerConfig: vi.fn(), validate: vi.fn(), applyServerConfig: vi.fn() },
    tauriRef: { current: false },
    remotePolicyRef: {
      current: 'unrestricted' as 'unrestricted' | 'view-only' | 'off' | 'unresolved'
    },
    retryServerRemotePolicyMock: vi.fn(),
    createPairingMock: vi.fn()
  }))

vi.mock('@/lib/acp-transport', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-transport')>()),
  getAcpTransport: () => ({
    createPairing: (access: string) => createPairingMock(access)
  })
}))

vi.mock('@/lib/tauri-runtime', () => ({
  isTauriContext: () => tauriRef.current,
  primeServerCapability: vi.fn(),
  retryServerRemotePolicy: () => retryServerRemotePolicyMock()
}))
vi.mock('@/hooks/use-server-admits-remote-writes', () => ({
  useServerAdmitsRemoteWrites: () => true
}))
vi.mock('@/hooks/use-server-remote-policy', async () => {
  const actual = await import('@/hooks/use-server-remote-policy')
  return {
    ...actual,
    useServerRemotePolicy: () => remotePolicyRef.current
  }
})
vi.mock('@/lib/web-setup-api', () => ({ webSetupApi: api }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="server-qr" data-value={value} />
}))

import { useSettingsModalStore } from '@/stores/settings-modal-store'
import { ServerSection } from './server-section'

const CONFIG: ServerSetupAnswers = {
  host: '0.0.0.0',
  port: 8080,
  sessionsDir: '/state/termul/sessions',
  projectsFile: '/state/termul/projects.json',
  allowRemoteWrites: true,
  updateChannel: 'stable',
  updateIntervalSecs: 21600
}

beforeEach(() => {
  vi.clearAllMocks()
  tauriRef.current = false
  remotePolicyRef.current = 'unrestricted'
  api.getServerConfig.mockResolvedValue({
    success: true,
    data: { config: CONFIG, lanHost: '192.168.1.42' }
  })
  createPairingMock.mockResolvedValue({
    url: 'http://192.168.1.42:8080/#pair=code-1&host=h1&key=k1',
    expiresAt: Date.now() + 120_000
  })
  api.validate.mockResolvedValue({ success: true, data: { ok: true, fieldErrors: {} } })
  api.applyServerConfig.mockResolvedValue({
    success: true,
    data: { ok: true, host: '0.0.0.0', port: 8080 }
  })
})

afterEach(() => {
  window.sessionStorage.clear()
  vi.unstubAllGlobals()
})

describe('ServerSection', () => {
  it('renders nothing on the desktop runtime', () => {
    tauriRef.current = true
    const { container } = render(<ServerSection />)
    expect(container).toBeEmptyDOMElement()
    expect(api.getServerConfig).not.toHaveBeenCalled()
  })

  it('loads the current config and hosts the reconfigure wizard without the writes switch or QR (#2840)', async () => {
    window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
    render(<ServerSection />)

    await waitFor(() =>
      expect(screen.getByRole('form', { name: 'Server settings' })).toBeInTheDocument()
    )
    expect(api.getServerConfig).toHaveBeenCalledTimes(1)
    expect(screen.getByLabelText('Port')).toHaveValue(8080)
    // "Let other devices make changes" lives in Remote access now, and applies live.
    expect(screen.queryByRole('switch', { name: 'Let other devices make changes' })).toBeNull()
    expect(screen.queryByText('Connect another device')).toBeNull()
    expect(screen.queryByText('Tunnel address')).toBeNull()
    expect(screen.queryByTestId('server-qr')).toBeNull()
    expect(createPairingMock).not.toHaveBeenCalled()
  })

  it('keeps the writes switch for a browser that cannot change it live in Remote access', async () => {
    render(<ServerSection />)
    await waitFor(() =>
      expect(screen.getByRole('form', { name: 'Server settings' })).toBeInTheDocument()
    )
    expect(
      screen.getByRole('switch', { name: 'Let other devices make changes' })
    ).toBeInTheDocument()
  })

  it('links to Remote access with the Who can connect row', async () => {
    useSettingsModalStore.setState({ view: 'app', appPage: 'about' })
    render(<ServerSection />)

    expect(await screen.findByText('Who can connect')).toBeInTheDocument()
    expect(screen.getByText('Devices and access are in Remote access.')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Remote access' }))
    expect(useSettingsModalStore.getState().appPage).toBe('remote-access')
  })

  it('warns that saving restarts the server', async () => {
    render(<ServerSection />)

    await waitFor(() => expect(screen.getByText(/restarts the server/)).toBeInTheDocument())
  })

  it('locks the bind address under the off administrator policy', async () => {
    remotePolicyRef.current = 'off'
    render(<ServerSection />)

    await waitFor(() =>
      expect(screen.getByRole('form', { name: 'Server settings' })).toBeInTheDocument()
    )
    const hostSelect = screen.getByLabelText('Where can Troupe be reached?')
    await waitFor(() => expect(hostSelect).toHaveTextContent('Only this computer'))
    expect(hostSelect).toBeDisabled()
  })

  it('shows a retryable error when the config cannot be loaded', async () => {
    api.getServerConfig
      .mockReset()
      .mockResolvedValueOnce({ success: false, error: 'nope', code: 'HTTP 404' })
      .mockResolvedValueOnce({ success: true, data: { config: CONFIG, lanHost: '192.168.1.42' } })
    render(<ServerSection />)

    await waitFor(() =>
      expect(screen.getByText('Could not load the server settings.')).toBeInTheDocument()
    )
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(retryServerRemotePolicyMock).toHaveBeenCalledTimes(1)
    await waitFor(() =>
      expect(screen.getByRole('form', { name: 'Server settings' })).toBeInTheDocument()
    )
    expect(api.getServerConfig).toHaveBeenCalledTimes(2)
  })
})
