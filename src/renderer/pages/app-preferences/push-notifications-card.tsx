import { useEffect, useRef, useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { rowId } from '@/components/settings/row-id'
import { SettingsCard } from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { SettingsSwitchRow } from '@/components/settings/SettingsSwitchRow'
import { Button } from '@/components/ui/button'
import { ADMIN_OFF_MESSAGE, useServerRemotePolicy } from '@/hooks/use-server-remote-policy'
import { getAcpTransport } from '@/lib/acp-transport'
import {
  detectPushSupport,
  getPushStatus,
  isDeviceApprovalPushError,
  movePushConfirmMessage,
  NOT_APPROVED_PUSH_MESSAGE,
  otherHostPushMessage,
  type PushHostRef,
  type PushStatus,
  pushStateMessage,
  readPushHideContent,
  subscribeToPush,
  unsubscribeFromPush,
  updatePushHideContent
} from '@/lib/push'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useWebAuthGate } from '@/lib/web-auth-gate'

export const CHECKING_PUSH_STATUS_MESSAGE = 'Checking…'

function initialPushStatus(): PushStatus {
  const hideContent = readPushHideContent()
  const support = detectPushSupport()
  if (support !== 'supported') {
    return {
      state: support,
      hideContent,
      subscriptionId: null,
      message: pushStateMessage(support)
    }
  }
  return {
    state: 'off',
    hideContent,
    subscriptionId: null
  }
}

/**
 * Web-only push notification controls under Preferences -> Notifications.
 * Desktop (Tauri) keeps native local notifications and does not render this card.
 */
export function PushNotificationsCard(): React.JSX.Element | null {
  if (isTauriContext()) return null
  return <PushNotificationsCardInner />
}

function PushNotificationsCardInner(): React.JSX.Element {
  const remotePolicy = useServerRemotePolicy()
  const authGate = useWebAuthGate()
  const [status, setStatus] = useState<PushStatus>(initialPushStatus)
  const [checking, setChecking] = useState(true)
  const [busy, setBusy] = useState(false)
  const [moveConfirmHost, setMoveConfirmHost] = useState<PushHostRef | null>(null)
  const interactionGenRef = useRef(0)

  useEffect(() => {
    let cancelled = false
    const refresh = (): void => {
      const startGen = interactionGenRef.current
      void getPushStatus()
        .then((next) => {
          if (!cancelled && interactionGenRef.current === startGen) {
            setStatus(next)
            setMoveConfirmHost(null)
          }
        })
        .finally(() => {
          if (!cancelled) setChecking(false)
        })
    }
    refresh()
    const unsubscribeHost = getAcpTransport().onAuthenticatedHostChange?.(() => {
      refresh()
    })
    return () => {
      cancelled = true
      unsubscribeHost?.()
    }
  }, [])

  const adminPolicyOff = remotePolicy === 'off'
  const deviceNotApproved =
    authGate.status === 'waiting' || isDeviceApprovalPushError(status.errorCode)
  const unavailableState =
    status.state === 'unsupported-insecure' ||
    status.state === 'ios-needs-install' ||
    status.state === 'unsupported-browser' ||
    status.state === 'denied'

  const disabledReason = checking
    ? CHECKING_PUSH_STATUS_MESSAGE
    : adminPolicyOff
      ? ADMIN_OFF_MESSAGE
      : deviceNotApproved
        ? (status.message ?? NOT_APPROVED_PUSH_MESSAGE)
        : unavailableState
          ? (status.message ?? pushStateMessage(status.state) ?? null)
          : null

  const toggleDisabled = checking || busy || adminPolicyOff || deviceNotApproved || unavailableState
  const hideContentDisabled =
    checking ||
    busy ||
    adminPolicyOff ||
    deviceNotApproved ||
    status.state === 'unsupported-insecure' ||
    status.state === 'ios-needs-install' ||
    status.state === 'unsupported-browser'

  const handleToggle = async (enabled: boolean): Promise<void> => {
    if (toggleDisabled) return
    interactionGenRef.current += 1
    setBusy(true)
    try {
      const next = enabled
        ? await subscribeToPush({ hideContent: status.hideContent })
        : await unsubscribeFromPush()
      if (enabled && next.needsMoveConfirmation && next.activeOtherHost) {
        setStatus({
          ...next,
          needsMoveConfirmation: false,
          message: otherHostPushMessage(next.activeOtherHost.hostName)
        })
        setMoveConfirmHost(next.activeOtherHost)
      } else {
        setStatus(next)
        setMoveConfirmHost(null)
      }
    } finally {
      setBusy(false)
    }
  }

  const handleConfirmMovePush = async (): Promise<void> => {
    if (busy || !moveConfirmHost) return
    interactionGenRef.current += 1
    setBusy(true)
    try {
      const next = await subscribeToPush({
        hideContent: status.hideContent,
        replaceOtherHost: true
      })
      setStatus(next)
      setMoveConfirmHost(null)
    } finally {
      setBusy(false)
    }
  }

  const handleCancelMovePush = (): void => {
    if (busy) return
    setMoveConfirmHost(null)
  }

  const handleRetryMove = async (): Promise<void> => {
    if (toggleDisabled) return
    interactionGenRef.current += 1
    setBusy(true)
    try {
      const next = await subscribeToPush({
        hideContent: status.hideContent,
        replaceOtherHost: true
      })
      setStatus(next)
      setMoveConfirmHost(null)
    } finally {
      setBusy(false)
    }
  }

  const handleHideContentChange = async (hideContent: boolean): Promise<void> => {
    if (hideContentDisabled) return
    interactionGenRef.current += 1
    setBusy(true)
    try {
      const next = await updatePushHideContent(hideContent)
      setStatus(next)
    } finally {
      setBusy(false)
    }
  }

  const isEnabled =
    status.state === 'on' || (status.state === 'error' && status.subscriptionId !== null)

  return (
    <>
      <SettingsCard>
        <SettingsSwitchRow
          id="push-notifications"
          label="Push notifications on this device"
          description="Receive alerts when an agent finishes or needs you, even when Troupe is in the background or your phone is locked."
          checked={isEnabled}
          disabled={toggleDisabled}
          onToggle={(enabled) => void handleToggle(enabled)}
        />
        <SettingsRow
          id={rowId('push-hide-content')}
          htmlFor="push-hide-content"
          label="Hide message content"
          description='Show generic alerts such as "An agent needs you" without chat titles or prompt text.'
          layout="inline"
          indent
          disabled={hideContentDisabled}
        >
          <input
            id="push-hide-content"
            type="checkbox"
            aria-describedby={settingsDescriptionId('push-hide-content')}
            checked={status.hideContent}
            disabled={hideContentDisabled}
            onChange={(event) => void handleHideContentChange(event.target.checked)}
            className="h-4 w-4 rounded border-border bg-input accent-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring disabled:cursor-not-allowed disabled:opacity-50"
          />
        </SettingsRow>
      </SettingsCard>
      {disabledReason && (
        <SettingsNotice
          tone={
            adminPolicyOff || deviceNotApproved || status.state === 'denied' ? 'warning' : 'info'
          }
        >
          {disabledReason}
        </SettingsNotice>
      )}
      {!disabledReason &&
        status.state === 'off' &&
        status.message &&
        (status.bothOff || status.activeOtherHost || status.supersededBy) && (
          <SettingsNotice tone={status.bothOff ? 'warning' : 'info'}>
            {status.message}
          </SettingsNotice>
        )}
      {status.state === 'error' && !deviceNotApproved && status.message && (
        <SettingsNotice
          tone="danger"
          role="alert"
          action={
            status.retryMove ? (
              <Button
                type="button"
                variant="secondary"
                size="xs"
                disabled={busy}
                onClick={() => void handleRetryMove()}
              >
                Retry
              </Button>
            ) : undefined
          }
        >
          {status.message}
        </SettingsNotice>
      )}
      <ConfirmDialog
        isOpen={moveConfirmHost !== null}
        title="Move push notifications here?"
        message={moveConfirmHost ? movePushConfirmMessage(moveConfirmHost.hostName) : ''}
        confirmLabel="Move push here"
        cancelLabel="Cancel"
        isLoading={busy}
        onConfirm={() => void handleConfirmMovePush()}
        onCancel={handleCancelMovePush}
      />
    </>
  )
}
