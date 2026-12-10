import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { PushStatus } from '@/lib/push'

const {
  tauriRef,
  remotePolicyRef,
  authGateStatusRef,
  statusRef,
  getPushStatusMock,
  subscribeToPushMock,
  unsubscribeFromPushMock,
  updatePushHideContentMock
} = vi.hoisted(() => ({
  tauriRef: { current: false },
  remotePolicyRef: {
    current: 'unrestricted' as 'unrestricted' | 'view-only' | 'off' | 'unresolved'
  },
  authGateStatusRef: {
    current: 'ok' as 'checking' | 'ok' | 'unauthorized' | 'network-error' | 'waiting'
  },
  statusRef: {
    current: {
      state: 'off',
      hideContent: true,
      subscriptionId: null
    } as PushStatus
  },
  getPushStatusMock: vi.fn(),
  subscribeToPushMock: vi.fn(),
  unsubscribeFromPushMock: vi.fn(),
  updatePushHideContentMock: vi.fn()
}))

vi.mock('@/lib/tauri-runtime', () => ({
  isTauriContext: () => tauriRef.current
}))

vi.mock('@/hooks/use-server-remote-policy', async () => {
  const actual = await vi.importActual<typeof import('@/hooks/use-server-remote-policy')>(
    '@/hooks/use-server-remote-policy'
  )
  return {
    ...actual,
    useServerRemotePolicy: () => remotePolicyRef.current
  }
})

vi.mock('@/lib/web-auth-gate', () => ({
  useWebAuthGate: () => ({ status: authGateStatusRef.current, submitting: false })
}))

vi.mock('@/lib/push', async () => {
  const actual = await vi.importActual<typeof import('@/lib/push')>('@/lib/push')
  return {
    ...actual,
    detectPushSupport: () =>
      statusRef.current.state === 'unsupported-insecure' ||
      statusRef.current.state === 'ios-needs-install' ||
      statusRef.current.state === 'unsupported-browser' ||
      statusRef.current.state === 'denied'
        ? statusRef.current.state
        : 'supported',
    readPushHideContent: () => statusRef.current.hideContent,
    getPushStatus: () => getPushStatusMock(),
    subscribeToPush: (opts?: { hideContent?: boolean; replaceOtherHost?: boolean }) =>
      subscribeToPushMock(opts),
    unsubscribeFromPush: () => unsubscribeFromPushMock(),
    updatePushHideContent: (hideContent: boolean) => updatePushHideContentMock(hideContent)
  }
})

import { PushNotificationsCard } from './push-notifications-card'

describe('PushNotificationsCard', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    tauriRef.current = false
    remotePolicyRef.current = 'unrestricted'
    authGateStatusRef.current = 'ok'
    statusRef.current = {
      state: 'off',
      hideContent: true,
      subscriptionId: null
    }
    getPushStatusMock.mockImplementation(async () => statusRef.current)
    subscribeToPushMock.mockImplementation(async (opts?: { hideContent?: boolean }) => ({
      state: 'on',
      hideContent: opts?.hideContent ?? true,
      subscriptionId: 'sub-1'
    }))
    unsubscribeFromPushMock.mockImplementation(async () => ({
      state: 'off',
      hideContent: statusRef.current.hideContent,
      subscriptionId: null
    }))
    updatePushHideContentMock.mockImplementation(async (hideContent: boolean) => ({
      ...statusRef.current,
      hideContent
    }))
  })

  it('does not render on desktop (Tauri)', () => {
    tauriRef.current = true
    const { container } = render(<PushNotificationsCard />)
    expect(container).toBeEmptyDOMElement()
    expect(screen.queryByRole('switch', { name: 'Push notifications on this device' })).toBeNull()
  })

  it('renders toggle and Hide message content checkbox defaulted ON, and subscribes/unsubscribes', async () => {
    render(<PushNotificationsCard />)

    const toggle = await screen.findByRole('switch', {
      name: 'Push notifications on this device'
    })
    const hideContent = screen.getByRole('checkbox', { name: 'Hide message content' })

    await waitFor(() => expect(toggle).toBeEnabled())
    expect(toggle).toHaveAttribute('aria-checked', 'false')
    expect(hideContent).toBeChecked()

    fireEvent.click(toggle)

    await waitFor(() => {
      expect(subscribeToPushMock).toHaveBeenCalledWith({ hideContent: true })
      expect(toggle).toHaveAttribute('aria-checked', 'true')
    })

    fireEvent.click(toggle)

    await waitFor(() => {
      expect(unsubscribeFromPushMock).toHaveBeenCalledTimes(1)
      expect(toggle).toHaveAttribute('aria-checked', 'false')
    })

    fireEvent.click(hideContent)

    await waitFor(() => {
      expect(updatePushHideContentMock).toHaveBeenCalledWith(false)
      expect(hideContent).not.toBeChecked()
    })
  })

  it('shows the literal insecure context message and disables push toggle', async () => {
    statusRef.current = {
      state: 'unsupported-insecure',
      hideContent: true,
      subscriptionId: null,
      message:
        'Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on.'
    }

    render(<PushNotificationsCard />)

    expect(
      await screen.findByText(
        'Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on.'
      )
    ).toBeInTheDocument()
    const toggle = screen.getByRole('switch', { name: 'Push notifications on this device' })
    expect(toggle).toBeDisabled()
    fireEvent.click(toggle)
    expect(subscribeToPushMock).not.toHaveBeenCalled()
  })

  it('shows the literal iOS Home Screen install message and disables push toggle', async () => {
    statusRef.current = {
      state: 'ios-needs-install',
      hideContent: true,
      subscriptionId: null,
      message:
        'On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.'
    }

    render(<PushNotificationsCard />)

    expect(
      await screen.findByText(
        'On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.'
      )
    ).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Push notifications on this device' })).toBeDisabled()
  })

  it('disables push controls with reason when administrator remote policy is off', async () => {
    remotePolicyRef.current = 'off'

    render(<PushNotificationsCard />)

    expect(await screen.findByText('Turned off by your administrator')).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Push notifications on this device' })).toBeDisabled()
    expect(screen.getByRole('checkbox', { name: 'Hide message content' })).toBeDisabled()
  })

  it('disables push controls with reason when device is not yet approved', async () => {
    authGateStatusRef.current = 'waiting'

    render(<PushNotificationsCard />)

    expect(
      await screen.findByText(
        'Approve this device on the host before turning on push notifications.'
      )
    ).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Push notifications on this device' })).toBeDisabled()
    expect(screen.getByRole('checkbox', { name: 'Hide message content' })).toBeDisabled()
  })

  it('keeps the push toggle ON and shows alert when disabling push fails on the host', async () => {
    statusRef.current = {
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-1'
    }
    unsubscribeFromPushMock.mockResolvedValueOnce({
      state: 'error',
      hideContent: true,
      subscriptionId: 'sub-1',
      errorCode: 'PUSH_STORAGE',
      message: 'Could not update push notifications.'
    })

    render(<PushNotificationsCard />)

    const toggle = await screen.findByRole('switch', {
      name: 'Push notifications on this device'
    })
    await waitFor(() => expect(toggle).toHaveAttribute('aria-checked', 'true'))

    fireEvent.click(toggle)

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Could not update push notifications.'
    )
    expect(toggle).toHaveAttribute('aria-checked', 'true')
  })

  it('shows the other host name and asks to confirm moving push here before replacing another host subscription', async () => {
    statusRef.current = {
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Push notifications are on for Work Mac in this browser. Turn on to move push notifications here.'
    }
    subscribeToPushMock.mockImplementation(
      async (opts?: { hideContent?: boolean; replaceOtherHost?: boolean }) => {
        if (!opts?.replaceOtherHost) {
          return {
            state: 'off',
            hideContent: opts?.hideContent ?? true,
            subscriptionId: null,
            activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
            needsMoveConfirmation: true,
            message:
              'Push notifications are on for Work Mac in this browser. Move push notifications here? This turns off push notifications for Work Mac on this browser.'
          }
        }
        return {
          state: 'on',
          hideContent: opts?.hideContent ?? true,
          subscriptionId: 'sub-home-mini'
        }
      }
    )

    render(<PushNotificationsCard />)

    expect(
      await screen.findByText(
        'Push notifications are on for Work Mac in this browser. Turn on to move push notifications here.'
      )
    ).toBeInTheDocument()

    const toggle = screen.getByRole('switch', { name: 'Push notifications on this device' })
    expect(toggle).toHaveAttribute('aria-checked', 'false')

    // First toggle opens the move confirmation dialog.
    fireEvent.click(toggle)
    expect(await screen.findByRole('alertdialog')).toBeInTheDocument()
    expect(screen.getByText('Move push notifications here?')).toBeInTheDocument()
    expect(
      screen.getByText(
        'Push notifications are on for Work Mac in this browser. Move push notifications here? This turns off push notifications for Work Mac on this browser.'
      )
    ).toBeInTheDocument()
    expect(subscribeToPushMock).toHaveBeenCalledWith({ hideContent: true })

    // Canceling closes the dialog without replacing.
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull()
    })
    expect(toggle).toHaveAttribute('aria-checked', 'false')

    // Toggling again and confirming calls subscribeToPush with replaceOtherHost: true.
    fireEvent.click(toggle)
    const confirmButton = await screen.findByRole('button', { name: 'Move push here' })
    fireEvent.click(confirmButton)

    await waitFor(() => {
      expect(subscribeToPushMock).toHaveBeenLastCalledWith({
        hideContent: true,
        replaceOtherHost: true
      })
      expect(toggle).toHaveAttribute('aria-checked', 'true')
      expect(screen.queryByRole('alertdialog')).toBeNull()
    })
  })

  it('shows the old host toggle off with a superseded note after push moved to another host', async () => {
    statusRef.current = {
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      supersededBy: { hostId: 'host-a', hostName: 'Home Mini' },
      activeOtherHost: { hostId: 'host-a', hostName: 'Home Mini' },
      message:
        'Push notifications are off here because push was moved to Home Mini in this browser.'
    }

    render(<PushNotificationsCard />)

    expect(
      await screen.findByText(
        'Push notifications are off here because push was moved to Home Mini in this browser.'
      )
    ).toBeInTheDocument()
    const toggle = screen.getByRole('switch', { name: 'Push notifications on this device' })
    expect(toggle).toHaveAttribute('aria-checked', 'false')
    await waitFor(() => expect(toggle).toBeEnabled())
  })

  it('shows Retry button on a restored move failure and retries move without re-prompting', async () => {
    statusRef.current = {
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      retryMove: true,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
    }
    subscribeToPushMock.mockResolvedValueOnce({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })

    render(<PushNotificationsCard />)

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
    )
    const retryButton = screen.getByRole('button', { name: 'Retry' })
    await waitFor(() =>
      expect(
        screen.getByRole('switch', { name: 'Push notifications on this device' })
      ).toBeEnabled()
    )
    fireEvent.click(retryButton)

    await waitFor(() => {
      expect(subscribeToPushMock).toHaveBeenCalledWith({
        hideContent: true,
        replaceOtherHost: true
      })
      expect(
        screen.getByRole('switch', { name: 'Push notifications on this device' })
      ).toHaveAttribute('aria-checked', 'true')
    })
  })

  it('shows the literal both-off notice with toggle off when both move and rollback failed', async () => {
    statusRef.current = {
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      bothOff: true,
      message: 'Push is off for both hosts. Turn it on again.'
    }

    render(<PushNotificationsCard />)

    expect(
      await screen.findByText('Push is off for both hosts. Turn it on again.')
    ).toBeInTheDocument()
    const toggle = screen.getByRole('switch', { name: 'Push notifications on this device' })
    expect(toggle).toHaveAttribute('aria-checked', 'false')
    await waitFor(() => expect(toggle).toBeEnabled())
  })

  it('keeps the toggle disabled and shows Checking… until the first status check settles', async () => {
    let resolveStatus: ((status: PushStatus) => void) | null = null
    getPushStatusMock.mockImplementationOnce(
      () =>
        new Promise<PushStatus>((resolve) => {
          resolveStatus = resolve
        })
    )

    render(<PushNotificationsCard />)

    const toggle = screen.getByRole('switch', { name: 'Push notifications on this device' })
    expect(toggle).toBeDisabled()
    expect(screen.getByText('Checking…')).toBeInTheDocument()
    expect(getPushStatusMock).toHaveBeenCalledTimes(1)

    // Even if the user somehow activates it, nothing is mutated before recovery settles.
    fireEvent.click(toggle)
    expect(subscribeToPushMock).not.toHaveBeenCalled()
    expect(unsubscribeFromPushMock).not.toHaveBeenCalled()

    resolveStatus!({ state: 'off', hideContent: true, subscriptionId: null })

    await waitFor(() => expect(toggle).toBeEnabled())
    expect(screen.queryByText('Checking…')).toBeNull()
  })
})
