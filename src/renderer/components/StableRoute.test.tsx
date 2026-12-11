import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { TunnelAddressSettings } from '@/pages/app-preferences/server-section'
import { ServerQrPanel } from './ServerQrPanel'

vi.mock('@/components/ui/select', () => ({
  Select: ({
    value,
    onValueChange,
    children
  }: {
    value: string
    onValueChange: (value: string) => void
    children: React.ReactNode
  }) => (
    <select
      aria-label="Tunnel address"
      value={value}
      onChange={(e) => onValueChange(e.target.value)}
    >
      {children}
    </select>
  ),
  SelectTrigger: () => null,
  SelectValue: () => null,
  SelectContent: ({ children }: { children: React.ReactNode }) => <>{children}</>,
  SelectItem: ({ value, children }: { value: string; children: React.ReactNode }) => (
    <option value={value}>{children}</option>
  )
}))
vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="qr" data-value={value} />
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

afterEach(cleanup)

function choose(value: string) {
  fireEvent.change(screen.getByRole('combobox', { name: 'Tunnel address' }), { target: { value } })
}
function save() {
  fireEvent.click(screen.getByRole('button', { name: 'Save and start tunnel' }))
}

describe('Stable tunnel address', () => {
  it('defaults to Quick and explains restarts', () => {
    render(<TunnelAddressSettings onSave={vi.fn()} />)
    expect((screen.getByRole('combobox') as HTMLSelectElement).value).toBe('quick')
    expect(screen.getByText('This address changes every time the tunnel restarts')).toBeTruthy()
  })
  it('saves exactly the named shape and previews HTTPS', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined)
    render(<TunnelAddressSettings onSave={onSave} />)
    choose('named')
    fireEvent.change(screen.getByLabelText('Tunnel ID'), { target: { value: 'tunnel-123' } })
    fireEvent.change(screen.getByLabelText('Credentials file path'), {
      target: { value: '/host/tunnel.json' }
    })
    fireEvent.change(screen.getByLabelText('Hostname'), { target: { value: 'troupe.example.com' } })
    expect(screen.getByText('https://troupe.example.com')).toBeTruthy()
    save()
    await waitFor(() =>
      expect(onSave).toHaveBeenCalledWith({
        mode: 'named',
        tunnelId: 'tunnel-123',
        credentialsFile: '/host/tunnel.json',
        hostname: 'troupe.example.com'
      })
    )
  })
  it.each([
    'http://x',
    'https://u:p@x',
    'https://x/?a=1',
    'https://x/#f'
  ])('rejects unsafe own URL %s', async (url) => {
    const onSave = vi.fn()
    render(<TunnelAddressSettings onSave={onSave} />)
    choose('external')
    fireEvent.change(screen.getByLabelText('HTTPS URL'), { target: { value: url } })
    save()
    expect(screen.getByRole('alert').textContent).toBe(
      'public URL requires HTTPS without userinfo, query or fragment'
    )
    expect(onSave).not.toHaveBeenCalled()
  })
  it('accepts a stable URL and preserves host rejection text', async () => {
    const onSave = vi.fn().mockRejectedValue(new Error('host rejected this address'))
    render(<TunnelAddressSettings onSave={onSave} />)
    choose('external')
    fireEvent.change(screen.getByLabelText('HTTPS URL'), { target: { value: 'https://x.example' } })
    save()
    await waitFor(() =>
      expect(onSave).toHaveBeenCalledWith({ mode: 'external', url: 'https://x.example' })
    )
    await waitFor(() =>
      expect(screen.getByRole('alert').textContent).toBe('host rejected this address')
    )
  })
  it('shows load failure with retry and disables policy controls', () => {
    const retry = vi.fn()
    render(
      <TunnelAddressSettings
        disabled
        error="Could not load the tunnel address."
        onSave={vi.fn()}
        onRetry={retry}
      />
    )
    expect(screen.getByText('Turned off by your administrator')).toBeTruthy()
    expect(
      screen.getByRole('button', { name: 'Save and start tunnel' }).closest('fieldset')?.disabled
    ).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(retry).toHaveBeenCalledOnce()
  })
  it('uses the pairing URL from pairing.create for QR and share copy without printing the secret', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const createPairing = vi.fn().mockResolvedValue({
      url: 'https://troupe.example.com/#pair=private&host=h1&key=k1',
      expiresAt: Date.now() + 120_000
    })
    render(
      <ServerQrPanel
        allowWrites={false}
        remotePolicy="unrestricted"
        createPairing={createPairing}
      />
    )
    await waitFor(() =>
      expect(screen.getByTestId('qr').getAttribute('data-value')).toBe(
        'https://troupe.example.com/#pair=private&host=h1&key=k1'
      )
    )
    expect(screen.getByText('https://troupe.example.com/')).toBeTruthy()
    expect(document.body.textContent).not.toContain('private')
    fireEvent.click(screen.getByRole('button', { name: 'Copy server link' }))
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        'https://troupe.example.com/#pair=private&host=h1&key=k1'
      )
    )
  })
})

it('keeps a failed draft when authoritative saved state refreshes', async () => {
  const onSave = vi.fn().mockRejectedValue(new Error('cloudflared failed'))
  const view = render(<TunnelAddressSettings onSave={onSave} />)
  choose('external')
  fireEvent.change(screen.getByLabelText('HTTPS URL'), {
    target: { value: 'https://draft.example' }
  })
  save()
  await waitFor(() => expect(screen.getByRole('alert').textContent).toBe('cloudflared failed'))
  view.rerender(
    <TunnelAddressSettings
      saved={{ mode: 'external', url: 'https://saved.example' }}
      onSave={onSave}
    />
  )
  expect((screen.getByLabelText('HTTPS URL') as HTMLInputElement).value).toBe(
    'https://draft.example'
  )
  expect(screen.getByRole('alert').textContent).toBe('cloudflared failed')
})

it.each(['', 'https://invalid.example'])('rejects invalid named hostname %s', (hostname) => {
  const onSave = vi.fn()
  render(<TunnelAddressSettings onSave={onSave} />)
  choose('named')
  fireEvent.change(screen.getByLabelText('Tunnel ID'), { target: { value: 'abc' } })
  fireEvent.change(screen.getByLabelText('Credentials file path'), {
    target: { value: '/host/creds.json' }
  })
  fireEvent.change(screen.getByLabelText('Hostname'), { target: { value: hostname } })
  save()
  expect(screen.getByRole('alert').textContent).toBe('invalid named tunnel configuration')
  expect(onSave).not.toHaveBeenCalled()
})

describe('Troupe Connect address choice', () => {
  const linked = {
    available: true,
    hostname: '0123456789abcdef.usetroupe.dev',
    unavailableReason: null
  } as const
  it('lets a linked host on a saved Quick tunnel switch to the Connect address', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined)
    render(
      <TunnelAddressSettings saved={{ mode: 'quick' }} connectTunnel={linked} onSave={onSave} />
    )
    choose('managed')
    expect(screen.getByText('https://0123456789abcdef.usetroupe.dev')).toBeTruthy()
    expect(screen.getByText('This address stays the same across restarts')).toBeTruthy()
    save()
    await waitFor(() => expect(onSave).toHaveBeenCalledWith({ mode: 'managed' }))
  })
  it('shows a saved Connect address as selected', () => {
    render(
      <TunnelAddressSettings
        saved={{ mode: 'managed', hostname: linked.hostname }}
        connectTunnel={linked}
        onSave={vi.fn()}
      />
    )
    expect((screen.getByRole('combobox') as HTMLSelectElement).value).toBe('managed')
  })
  it('hides the Connect choice without a nag line when the host is not linked', () => {
    render(
      <TunnelAddressSettings
        connectTunnel={{ available: false, hostname: null, unavailableReason: 'not-linked' }}
        onSave={vi.fn()}
      />
    )
    expect(screen.queryByRole('option', { name: 'Troupe Connect address (stable)' })).toBeNull()
    expect(screen.queryByText(/Troupe Connect/)).toBeNull()
  })
  it('keeps a saved Connect address selectable when the host reports no hostname', () => {
    render(<TunnelAddressSettings saved={{ mode: 'managed' }} onSave={vi.fn()} />)
    expect((screen.getByRole('combobox') as HTMLSelectElement).value).toBe('managed')
  })
  it.each([
    ['e2ee-only', 'The Troupe Connect address is off while end-to-end encrypted relay only is on.'],
    ['not-provisioned', 'Troupe Connect has not assigned this host an address yet.']
  ] as const)('hides the Connect choice and says why when %s', (reason, copy) => {
    render(
      <TunnelAddressSettings
        connectTunnel={{ available: false, hostname: null, unavailableReason: reason }}
        onSave={vi.fn()}
      />
    )
    expect(screen.queryByRole('option', { name: 'Troupe Connect address (stable)' })).toBeNull()
    expect(screen.getByText(copy)).toBeTruthy()
  })
})
