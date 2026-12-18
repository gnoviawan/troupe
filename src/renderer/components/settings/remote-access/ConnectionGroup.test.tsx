import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import {
  ConnectionGroup,
  type ConnectionGroupProps,
  webAddressDirty,
  webAddressFromDraft
} from './ConnectionGroup'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

function renderGroup(over: Partial<ConnectionGroupProps> = {}) {
  const props: ConnectionGroupProps = {
    name: 'HOME',
    signedIn: true,
    adminOff: false,
    addressLocked: false,
    lockReason: null,
    e2eeOnly: false,
    e2eeSaving: false,
    onE2eeChange: vi.fn(),
    onSignIn: vi.fn(),
    currentMode: 'quick',
    savedTunnel: { mode: 'quick' },
    canTurnOff: false,
    connectTunnel: null,
    currentUrl: 'https://abc.trycloudflare.com',
    loading: false,
    loadError: null,
    onRetry: vi.fn(),
    onSaveWebAddress: vi.fn(async () => {}),
    lan: null,
    onFocus: vi.fn(),
    ...over
  }
  render(<ConnectionGroup {...props} />)
  return props
}

describe('Remote access > How devices connect', () => {
  it('shows the current address in mono with Copy, and no Save until something changes', () => {
    renderGroup()
    expect(screen.getByTestId('web-address-url')).toHaveTextContent('https://abc.trycloudflare.com')
    expect(screen.getByRole('button', { name: 'Copy' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
  })

  it('lists Web address, then Same Wi-Fi, then End-to-end encrypted only', () => {
    renderGroup({ lan: { url: null, on: false, saving: false, onChange: vi.fn() } })
    const web = document.getElementById('remote-access-web-address')!
    expect(web.nextElementSibling?.id).toBe('remote-access-lan')
    expect(web.nextElementSibling?.nextElementSibling?.id).toBe('remote-access-e2ee-only')
  })

  it.each([
    ['view-only', 'Set to view only by your administrator.'],
    ['unresolved', null]
  ] as const)('locks the web address while the policy is %s', (_policy, reason) => {
    renderGroup({ addressLocked: true, lockReason: reason })
    expect(screen.getByRole('combobox', { name: 'Web address' })).toBeDisabled()
    if (reason) expect(screen.getByText(reason)).toBeInTheDocument()
  })

  it('end-to-end encrypted only: Web address shows Off, disabled, with Change', () => {
    const props = renderGroup({ e2eeOnly: true })
    expect(screen.getByRole('combobox', { name: 'Web address' })).toBeDisabled()
    expect(screen.getByRole('combobox', { name: 'Web address' })).toHaveTextContent('Off')
    fireEvent.click(screen.getByRole('button', { name: 'Change' }))
    expect(props.onFocus).toHaveBeenCalledWith('remote-access-e2ee-only')
  })

  it('signed out: End-to-end encrypted only is disabled with Sign in', () => {
    const props = renderGroup({ signedIn: false })
    expect(screen.getByRole('switch', { name: 'End-to-end encrypted only' })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }))
    expect(props.onSignIn).toHaveBeenCalled()
  })

  it('shows Same Wi-Fi only when the host reports a LAN listener', () => {
    renderGroup({
      lan: { url: 'http://192.168.1.4:7777', on: true, saving: false, onChange: vi.fn() }
    })
    expect(
      screen.getByText('Devices on this network can connect at http://192.168.1.4:7777.')
    ).toBeInTheDocument()
  })

  it('keeps Same Wi-Fi visible while it is off, so it can be turned back on', () => {
    const onChange = vi.fn()
    renderGroup({ lan: { url: null, on: false, saving: false, onChange } })
    const lan = screen.getByRole('switch', { name: 'Same Wi-Fi' })
    expect(lan).toHaveAttribute('aria-checked', 'false')
    expect(screen.getByText('Let devices on this network connect directly.')).toBeInTheDocument()
    fireEvent.click(lan)
    expect(onChange).toHaveBeenCalledWith(true)
  })

  it('shows a Same Wi-Fi failure even after the row went away', () => {
    renderGroup({ lan: null, lanError: 'port in use' })
    expect(screen.getByRole('alert')).toHaveTextContent('port in use')
  })

  it('saves a changed address with the restart caption', async () => {
    const props = renderGroup({
      currentMode: 'external',
      savedTunnel: { mode: 'external', url: 'https://old.example.com' }
    })
    fireEvent.change(screen.getByLabelText('HTTPS URL'), {
      target: { value: 'https://new.example.com' }
    })
    expect(
      screen.getByText('Saving restarts the address. Open devices reconnect.')
    ).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() =>
      expect(props.onSaveWebAddress).toHaveBeenCalledWith({
        mode: 'external',
        url: 'https://new.example.com'
      })
    )
  })
})

describe('webAddressDirty', () => {
  const base = {
    mode: 'quick' as const,
    tunnelId: '',
    credentialsFile: '',
    hostname: '',
    url: ''
  }
  it('ignores fields the selected mode does not use', () => {
    expect(webAddressDirty({ ...base, url: 'https://left.example.com' }, base)).toBe(false)
    expect(webAddressDirty({ ...base, mode: 'external', url: 'https://a.example' }, base)).toBe(
      true
    )
    const ext = { ...base, mode: 'external' as const, url: 'https://a.example' }
    expect(webAddressDirty({ ...ext, tunnelId: 'abc' }, ext)).toBe(false)
    expect(webAddressDirty({ ...ext, url: 'https://b.example' }, ext)).toBe(true)
  })
})

describe('webAddressFromDraft', () => {
  const draft = { tunnelId: '', credentialsFile: '', hostname: '', url: '' }
  it('Off saves nothing; Quick and Connect need no fields', () => {
    expect(webAddressFromDraft({ ...draft, mode: 'off' })).toEqual({ ok: true, value: null })
    expect(webAddressFromDraft({ ...draft, mode: 'quick' })).toEqual({
      ok: true,
      value: { mode: 'quick' }
    })
    expect(webAddressFromDraft({ ...draft, mode: 'managed' })).toEqual({
      ok: true,
      value: { mode: 'managed' }
    })
  })
  it('refuses a non-HTTPS or decorated own address, and a bad named tunnel', () => {
    for (const url of [
      'http://x.example.com',
      'https://u:p@x.example.com',
      'https://x.example.com/?a'
    ]) {
      expect(webAddressFromDraft({ ...draft, mode: 'external', url }).ok).toBe(false)
    }
    expect(
      webAddressFromDraft({
        ...draft,
        mode: 'named',
        tunnelId: 'a',
        credentialsFile: 'c',
        hostname: 'bad host'
      }).ok
    ).toBe(false)
  })
})
