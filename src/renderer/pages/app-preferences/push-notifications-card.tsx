import { useEffect, useRef, useState } from 'react'
import { rowId } from '@/components/settings/row-id'
import { SettingsCard } from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { SettingsSwitchRow } from '@/components/settings/SettingsSwitchRow'
import { ADMIN_OFF_MESSAGE, useServerRemotePolicy } from '@/hooks/use-server-remote-policy'
import { getAcpTransport } from '@/lib/acp-transport'
import {
  detectPushSupport,
  getPushStatus,
  isDeviceApprovalPushError,
  NOT_APPROVED_PUSH_MESSAGE,
  type PushStatus,
  pushStateMessage,
  readPushHideContent,
  subscribeToPush,
  unsubscribeFromPush,
  updatePushHideContent
} from '@/lib/push'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useWebAuthGate } from '@/lib/web-auth-gate'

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
  const [busy, setBusy] = useState(false)
  const interactionGenRef = useRef(0)

  useEffect(() => {
    let cancelled = false
    const refresh = (): void => {
      const startGen = interactionGenRef.current
      void getPushStatus().then((next) => {
        if (!cancelled && interactionGenRef.current === startGen) setStatus(next)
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

  const disabledReason = adminPolicyOff
    ? ADMIN_OFF_MESSAGE
    : deviceNotApproved
      ? (status.message ?? NOT_APPROVED_PUSH_MESSAGE)
      : unavailableState
        ? (status.message ?? pushStateMessage(status.state) ?? null)
        : null

  const toggleDisabled = busy || adminPolicyOff || deviceNotApproved || unavailableState
  const hideContentDisabled =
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
      setStatus(next)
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
      {status.state === 'error' && !deviceNotApproved && status.message && (
        <SettingsNotice tone="danger" role="alert">
          {status.message}
        </SettingsNotice>
      )}
    </>
  )
}
