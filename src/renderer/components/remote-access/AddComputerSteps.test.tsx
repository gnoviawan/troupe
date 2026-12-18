import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { PendingHeadlessHostRequest } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { ADD_COMPUTER_WATCH_MS, AddComputerSteps, TROUPE_DOWNLOAD_URL } from './AddComputerSteps'

const opener = vi.hoisted(() => ({
  openUrlWithSystemBrowser: vi.fn(async (_url: string) => ({
    success: true as const,
    data: undefined
  }))
}))
const clipboard = vi.hoisted(() => ({ copyText: vi.fn(async (_text: string) => true) }))
vi.mock('@/lib/tauri-opener-api', () => ({ openerApi: opener }))
vi.mock('@/lib/copy-text', () => clipboard)
vi.mock('@/lib/tauri-runtime', async () => {
  const actual = await vi.importActual<typeof import('@/lib/tauri-runtime')>('@/lib/tauri-runtime')
  return { ...actual, isTauriContext: () => true }
})
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

const SESSION = {
  connectUrl: 'https://connect.example.test',
  sessionToken: 'tcs_test',
  issuerPublicSpki: 'spki',
  user: { githubUserId: 7, githubLogin: 'octo', avatarUrl: null }
}

const REQUEST: PendingHeadlessHostRequest = {
  requestId: 'req-1',
  code: '482913',
  hostId: 'host-vps',
  displayName: 'vps-jakarta',
  createdAtMs: 1_900_000_000_000,
  expiresAtMs: 1_900_000_600_000
}

const approvePendingHost = vi.fn(async (_requestId: string, _code: string) => true)
const refresh = vi.fn(async () => {})

function account(signedIn = true, pendingRequests: PendingHeadlessHostRequest[] = []): void {
  useTroupeConnectStore.setState({
    session: (signedIn ? SESSION : null) as never,
    pendingRequests,
    error: null,
    fleetError: null,
    approvePendingHost,
    refresh
  })
}

function tab(name: string): HTMLElement {
  return screen.getByRole('tab', { name })
}

function openTab(name: string): HTMLElement {
  fireEvent.click(tab(name))
  return screen.getByRole('tabpanel')
}

describe('AddComputerSteps', () => {
  beforeEach(() => {
    approvePendingHost.mockClear()
    refresh.mockClear()
    opener.openUrlWithSystemBrowser.mockClear()
    clipboard.copyText.mockClear()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('opens on It has a screen: install, sign in as the account, and it appears by itself', () => {
    account()
    render(<AddComputerSteps />)
    expect(tab('It has a screen')).toHaveAttribute('aria-selected', 'true')
    expect(tab("It's a server")).toHaveAttribute('aria-selected', 'false')
    const panel = screen.getByRole('tabpanel')
    expect(
      within(panel)
        .getAllByRole('listitem')
        .map((li) => li.textContent)
    ).toEqual([
      'Install Troupe on it. Download',
      'Sign in with GitHub as @octo when it asks.',
      "That's all. It appears in Your computers."
    ])
    expect(within(panel).getByRole('status')).toHaveTextContent(
      'Watching @octo for a new computer…'
    )
    fireEvent.click(within(panel).getByRole('button', { name: 'Download' }))
    expect(opener.openUrlWithSystemBrowser).toHaveBeenCalledWith(TROUPE_DOWNLOAD_URL)
  })

  it('reads the account again while it shows, so a new computer appears by itself', () => {
    vi.useFakeTimers()
    account()
    const { unmount } = render(<AddComputerSteps />)
    expect(refresh).not.toHaveBeenCalled()
    act(() => {
      vi.advanceTimersByTime(ADD_COMPUTER_WATCH_MS)
    })
    expect(refresh).toHaveBeenCalledTimes(1)
    unmount()
    act(() => {
      vi.advanceTimersByTime(ADD_COMPUTER_WATCH_MS * 2)
    })
    expect(refresh).toHaveBeenCalledTimes(1)
  })

  it("It's a server shows the request command with Copy", async () => {
    account()
    render(<AddComputerSteps />)
    const panel = openTab("It's a server")
    expect(panel).toHaveTextContent('On the server, run')
    expect(within(panel).getByText('troupe-server connect request --for octo')).toBeInTheDocument()
    fireEvent.click(within(panel).getByRole('button', { name: 'Copy' }))
    await waitFor(() =>
      expect(clipboard.copyText).toHaveBeenCalledWith('troupe-server connect request --for octo')
    )
  })

  it('Approve takes the 6-digit code it printed and says the server joined', async () => {
    account(true, [REQUEST])
    render(<AddComputerSteps initialTab="server" />)
    const code = screen.getByLabelText('Type the 6-digit code it prints')
    const approve = screen.getByRole('button', { name: 'Approve' })
    expect(approve).toBeDisabled()
    fireEvent.change(code, { target: { value: '482 91' } })
    expect(code).toHaveValue('48291')
    expect(approve).toBeDisabled()
    fireEvent.change(code, { target: { value: '482 9134' } })
    expect(code).toHaveValue('482913')

    fireEvent.click(approve)

    expect(await screen.findByRole('status')).toHaveTextContent(
      'vps-jakarta joined your account and is online.'
    )
    expect(approvePendingHost).toHaveBeenCalledWith('req-1', '482913')
    expect(code).toHaveValue('')
  })

  it('Enter in the code field approves too', async () => {
    account(true, [REQUEST])
    render(<AddComputerSteps initialTab="server" />)
    const code = screen.getByLabelText('Type the 6-digit code it prints')
    fireEvent.change(code, { target: { value: '482913' } })
    fireEvent.submit(code)
    await waitFor(() => expect(approvePendingHost).toHaveBeenCalledWith('req-1', '482913'))
  })

  it('a code no server asked with reads the account again, then says it does not match', async () => {
    account(true, [REQUEST])
    render(<AddComputerSteps initialTab="server" />)
    fireEvent.change(screen.getByLabelText('Type the 6-digit code it prints'), {
      target: { value: '111111' }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Approve' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Approval code does not match.')
    expect(refresh).toHaveBeenCalledTimes(1)
    expect(approvePendingHost).not.toHaveBeenCalled()
  })

  it('a failed account read says so, not "does not match", and the code stays to try again', async () => {
    account(true, [])
    refresh.mockImplementationOnce(async () => {
      useTroupeConnectStore.setState({ fleetError: 'Could not refresh your computers: offline' })
    })
    render(<AddComputerSteps initialTab="server" />)
    const code = screen.getByLabelText('Type the 6-digit code it prints')
    fireEvent.change(code, { target: { value: '482913' } })
    fireEvent.click(screen.getByRole('button', { name: 'Approve' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Could not refresh your computers: offline'
    )
    expect(screen.queryByText('Approval code does not match.')).toBeNull()
    expect(code).toHaveValue('482913')
    expect(screen.getByRole('button', { name: 'Approve' })).toBeEnabled()
    expect(approvePendingHost).not.toHaveBeenCalled()

    // A later read that succeeds takes the error away.
    act(() => useTroupeConnectStore.setState({ fleetError: null }))
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('arrows pick the next tab and focus it; only the chosen tab is a Tab stop', () => {
    account()
    render(<AddComputerSteps />)
    expect(tab('It has a screen')).toHaveAttribute('tabindex', '0')
    expect(tab("It's a server")).toHaveAttribute('tabindex', '-1')
    expect(tab('I have a link')).toHaveAttribute('tabindex', '-1')

    tab('It has a screen').focus()
    fireEvent.keyDown(tab('It has a screen'), { key: 'ArrowRight' })
    expect(tab("It's a server")).toHaveFocus()
    expect(tab("It's a server")).toHaveAttribute('aria-selected', 'true')
    expect(tab("It's a server")).toHaveAttribute('tabindex', '0')
    expect(tab('It has a screen')).toHaveAttribute('tabindex', '-1')
    expect(screen.getByRole('tabpanel')).toHaveTextContent('On the server, run')

    fireEvent.keyDown(tab("It's a server"), { key: 'ArrowRight' })
    expect(tab('I have a link')).toHaveFocus()
    fireEvent.keyDown(tab('I have a link'), { key: 'ArrowRight' })
    expect(tab('It has a screen')).toHaveFocus()
    fireEvent.keyDown(tab('It has a screen'), { key: 'ArrowLeft' })
    expect(tab('I have a link')).toHaveFocus()
    fireEvent.keyDown(tab('I have a link'), { key: 'Home' })
    expect(tab('It has a screen')).toHaveFocus()
    fireEvent.keyDown(tab('It has a screen'), { key: 'End' })
    expect(tab('I have a link')).toHaveFocus()
    expect(tab('I have a link')).toHaveAttribute('aria-selected', 'true')
  })

  it('a link the system browser would not open says why and keeps the link', async () => {
    account()
    opener.openUrlWithSystemBrowser.mockResolvedValueOnce({
      success: false,
      error: 'No browser is set up.',
      code: 'OPEN_URL_ERROR'
    } as never)
    const onLinkOpened = vi.fn()
    render(<AddComputerSteps onLinkOpened={onLinkOpened} />)
    const panel = openTab('I have a link')
    const field = within(panel).getByLabelText(
      'Someone gave you a pairing link, or a computer runs without Troupe Connect? Paste its link.'
    )
    fireEvent.change(field, { target: { value: 'https://box.example.test/#pair=abc' } })
    fireEvent.click(within(panel).getByRole('button', { name: 'Connect' }))
    expect(await within(panel).findByRole('alert')).toHaveTextContent('No browser is set up.')
    expect(field).toHaveValue('https://box.example.test/#pair=abc')
    expect(onLinkOpened).not.toHaveBeenCalled()
  })

  it('a refused approval shows the account error and no joined line', async () => {
    account(true, [REQUEST])
    approvePendingHost.mockImplementationOnce(async () => {
      useTroupeConnectStore.setState({ error: 'That code expired.' })
      return false
    })
    render(<AddComputerSteps initialTab="server" />)
    fireEvent.change(screen.getByLabelText('Type the 6-digit code it prints'), {
      target: { value: '482913' }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Approve' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('That code expired.')
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('I have a link opens a pasted pairing link the Add host way', async () => {
    account()
    const onLinkOpened = vi.fn()
    render(<AddComputerSteps onLinkOpened={onLinkOpened} />)
    const panel = openTab('I have a link')
    expect(panel).toHaveTextContent(
      "The computer's owner approves this browser before it can do anything."
    )
    const field = within(panel).getByLabelText(
      'Someone gave you a pairing link, or a computer runs without Troupe Connect? Paste its link.'
    )
    const connect = within(panel).getByRole('button', { name: 'Connect' })
    expect(connect).toBeDisabled()

    fireEvent.change(field, { target: { value: 'ftp://nope' } })
    fireEvent.click(connect)
    expect(await within(panel).findByRole('alert')).toHaveTextContent(
      'Enter a valid http:// or https:// host or pairing link.'
    )
    expect(opener.openUrlWithSystemBrowser).not.toHaveBeenCalled()

    fireEvent.change(field, { target: { value: 'https://box.example.test/#pair=abc' } })
    fireEvent.click(connect)
    expect(opener.openUrlWithSystemBrowser).toHaveBeenCalledWith(
      'https://box.example.test/#pair=abc'
    )
    await waitFor(() => expect(onLinkOpened).toHaveBeenCalledTimes(1))
    expect(within(panel).queryByRole('alert')).toBeNull()
  })

  it('signed out, the account tabs ask to sign in and the link tab still works', () => {
    account(false)
    render(<AddComputerSteps />)
    expect(screen.getByRole('tabpanel')).toHaveTextContent(
      'Sign in during setup and your other computers appear here.'
    )
    expect(openTab("It's a server")).toHaveTextContent(
      'Sign in during setup and your other computers appear here.'
    )
    expect(within(openTab('I have a link')).getByRole('button', { name: 'Connect' })).toBeTruthy()
  })
})
