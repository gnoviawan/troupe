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

  it('loads the current config, hosts the reconfigure wizard, and renders the connect QR card', async () => {
    render(<ServerSection />)

    await waitFor(() =>
      expect(screen.getByRole('form', { name: 'Server settings' })).toBeInTheDocument()
    )
    expect(api.getServerConfig).toHaveBeenCalledTimes(1)
    expect(screen.getByLabelText('Port')).toHaveValue(8080)
    // The public-bind config surfaces the remote-writes question.
    expect(screen.getByRole('switch', { name: 'Let other devices make changes' })).toBeChecked()
    expect(screen.getByText('Connect another device')).toBeInTheDocument()
    await waitFor(() =>
      expect(screen.getByTestId('server-qr').getAttribute('data-value')).toBe(
        'http://192.168.1.42:8080/#pair=code-1&host=h1&key=k1'
      )
    )
  })

  it('warns that saving restarts the server', async () => {
    render(<ServerSection />)

    await waitFor(() => expect(screen.getByText(/restarts the server/)).toBeInTheDocument())
  })

  it('renders disabled write controls with the exact view-only administrator text', async () => {
    remotePolicyRef.current = 'view-only'
    render(<ServerSection />)

    await waitFor(() =>
      expect(screen.getByRole('form', { name: 'Server settings' })).toBeInTheDocument()
    )
    expect(
      screen.getAllByText('Limited to view-only by your administrator').length
    ).toBeGreaterThan(0)
    expect(screen.getByRole('switch', { name: 'Let other devices make changes' })).toBeDisabled()
    expect(screen.getByRole('switch', { name: 'Let other devices make changes' })).not.toBeChecked()
    expect(await screen.findByRole('button', { name: 'Copy server link' })).toBeEnabled()
  })

  it('renders disabled remote controls with the exact off administrator text', async () => {
    remotePolicyRef.current = 'off'
    render(<ServerSection />)

    await waitFor(() =>
      expect(screen.getByRole('form', { name: 'Server settings' })).toBeInTheDocument()
    )
    const hostSelect = screen.getByLabelText('Where can Troupe be reached?')
    await waitFor(() => expect(hostSelect).toHaveTextContent('Only this computer'))
    expect(screen.getAllByText('Turned off by your administrator').length).toBeGreaterThan(0)
    expect(hostSelect).toBeDisabled()
    expect(screen.queryByRole('switch', { name: 'Let other devices make changes' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Copy server link' })).toBeDisabled()
    expect(screen.queryByTestId('server-qr')).toBeNull()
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

it.each([
  ['off', 'Turned off by your administrator'],
  ['view-only', 'Limited to view-only by your administrator'],
  ['unresolved', null]
] as const)('locks tunnel administration for %s', async (policy, copy) => {
  remotePolicyRef.current = policy
  api.getServerConfig.mockResolvedValue({ success: true, data: { config: CONFIG } })
  render(<ServerSection />)
  expect(await screen.findByRole('button', { name: 'Save and start tunnel' })).toBeDisabled()
  if (copy) expect(screen.getAllByText(copy).length).toBeGreaterThan(0)
})

it('renders the pairing URL from pairing.create when a Named tunnel is active', async () => {
  remotePolicyRef.current = 'unrestricted'
  api.getServerConfig.mockResolvedValue({ success: true, data: { config: CONFIG } })
  createPairingMock.mockResolvedValue({
    url: 'https://troupe.example.com/#pair=named-pair-code&host=h1&key=k1',
    expiresAt: Date.now() + 120_000
  })
  const writeText = vi.fn().mockResolvedValue(undefined)
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
  vi.stubGlobal(
    'fetch',
    vi.fn(async () => ({
      ok: true,
      json: async () => ({
        success: true,
        data: {
          tunnelMode: {
            mode: 'named',
            tunnelId: 'abc',
            credentialsFile: '/host/c.json',
            hostname: 'troupe.example.com'
          },
          tunnel: 'https://troupe.example.com'
        }
      })
    }))
  )
  render(<ServerSection />)
  await waitFor(() =>
    expect(screen.getByTestId('server-qr')).toHaveAttribute(
      'data-value',
      'https://troupe.example.com/#pair=named-pair-code&host=h1&key=k1'
    )
  )
  fireEvent.click(screen.getByRole('button', { name: /Copy.*link/i }))
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith(
      'https://troupe.example.com/#pair=named-pair-code&host=h1&key=k1'
    )
  )
  window.sessionStorage.clear()
  vi.unstubAllGlobals()
})
