import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ConnectApiError } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { HostedLinkConfirm } from './HostedLinkConfirm'

const lookupHostLinkCode = vi.fn()
const redeemHostLinkCode = vi.fn()

vi.mock('@/lib/troupe-connect/client', async () => {
  const actual = await vi.importActual<typeof import('@/lib/troupe-connect/client')>(
    '@/lib/troupe-connect/client'
  )
  return {
    ...actual,
    lookupHostLinkCode: (...args: unknown[]) => lookupHostLinkCode(...args),
    redeemHostLinkCode: (...args: unknown[]) => redeemHostLinkCode(...args)
  }
})

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

vi.mock('@/components/WebTokenGateScreen', () => ({
  WebTokenGateScreen: () => <div data-testid="sign-in-gate">Sign in with GitHub</div>
}))

const SESSION = {
  connectUrl: 'https://connect.example.test',
  sessionToken: 'tcs_test',
  issuerPublicSpki: 'spki',
  user: { githubUserId: 7, githubLogin: 'octo', avatarUrl: null }
}

const PREVIEW = {
  hostId: 'host-vps',
  displayName: 'build-box',
  expiresAtMs: 1_900_000_000_000,
  targetGithubLogin: null
}

function signedIn(session: typeof SESSION | null): void {
  useTroupeConnectStore.setState({
    initialized: true,
    session: session as never,
    initialize: vi.fn(async () => {}),
    refresh: vi.fn(async () => {})
  })
}

describe('HostedLinkConfirm', () => {
  beforeEach(() => {
    lookupHostLinkCode.mockReset()
    redeemHostLinkCode.mockReset()
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('asks for sign-in first and looks nothing up without a session', () => {
    signedIn(null)
    render(<HostedLinkConfirm code="code-1" onDone={vi.fn()} />)
    expect(screen.getByTestId('sign-in-gate')).toBeTruthy()
    expect(lookupHostLinkCode).not.toHaveBeenCalled()
    expect(redeemHostLinkCode).not.toHaveBeenCalled()
  })

  it('names the host and links only after the explicit Link click', async () => {
    signedIn(SESSION)
    lookupHostLinkCode.mockResolvedValue(PREVIEW)
    redeemHostLinkCode.mockResolvedValue({ hostId: 'host-vps', displayName: 'build-box' })
    render(<HostedLinkConfirm code="code-1" onDone={vi.fn()} />)

    expect(await screen.findByText('Link build-box to your account?')).toBeTruthy()
    expect(lookupHostLinkCode).toHaveBeenCalledWith(SESSION, 'code-1')
    expect(redeemHostLinkCode).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Link' }))
    await waitFor(() => expect(redeemHostLinkCode).toHaveBeenCalledWith(SESSION, 'code-1'))
    expect(await screen.findByText('Linked build-box')).toBeTruthy()
  })

  it('stays on Linked when the post-link refresh replaces the session object', async () => {
    signedIn(SESSION)
    useTroupeConnectStore.setState({
      refresh: vi.fn(async () => {
        useTroupeConnectStore.setState({ session: { ...SESSION } as never })
      })
    })
    lookupHostLinkCode.mockResolvedValueOnce(PREVIEW)
    lookupHostLinkCode.mockRejectedValue(
      new ConnectApiError('gone', 'REQUEST_EXPIRED', undefined, 410)
    )
    redeemHostLinkCode.mockResolvedValue({ hostId: 'host-vps', displayName: 'build-box' })
    render(<HostedLinkConfirm code="code-1" onDone={vi.fn()} />)

    fireEvent.click(await screen.findByRole('button', { name: 'Link' }))
    expect(await screen.findByText('Linked build-box')).toBeTruthy()
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(screen.getByText('Linked build-box')).toBeTruthy()
    expect(screen.queryByText(/expired or was already used/)).toBeNull()
    expect(lookupHostLinkCode).toHaveBeenCalledTimes(1)
  })

  it('Cancel leaves without linking', async () => {
    signedIn(SESSION)
    lookupHostLinkCode.mockResolvedValue(PREVIEW)
    const onDone = vi.fn()
    render(<HostedLinkConfirm code="code-1" onDone={onDone} />)
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }))
    expect(onDone).toHaveBeenCalled()
    expect(redeemHostLinkCode).not.toHaveBeenCalled()
  })

  it('explains an expired or used link with how to get a new one', async () => {
    signedIn(SESSION)
    lookupHostLinkCode.mockRejectedValue(
      new ConnectApiError('gone', 'REQUEST_EXPIRED', undefined, 410)
    )
    render(<HostedLinkConfirm code="code-1" onDone={vi.fn()} />)
    expect(await screen.findByText(/expired or was already used/)).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Link' })).toBeNull()
  })
})
