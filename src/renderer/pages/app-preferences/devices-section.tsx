import type { DevicePublic } from '@shared/types/generated/protocol'
import { useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { QrCode, RefreshCw, Smartphone } from '@/components/icons'
import { ServerQrPanel } from '@/components/ServerQrPanel'
import { rowId } from '@/components/settings/row-id'
import { SettingsEmptyState } from '@/components/settings/SettingsEmptyState'
import {
  SETTINGS_CARD_CLASS,
  SettingsCard,
  SettingsGroup
} from '@/components/settings/SettingsGroup'
import { useSettingsSectionVisible } from '@/components/settings/SettingsLayout'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { type StatusTone, StatusWord } from '@/components/settings/StatusWord'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import {
  DEVICE_TRUST_COPY,
  type DeviceDisplayState,
  deviceDisplayState,
  formatChangeAccessAction,
  formatDeviceAccess,
  formatDeviceLastSeen,
  formatDeviceState,
  formatSelfViewOnlyConfirmMessage,
  isCompatDevice,
  toggledDeviceAccess,
  useDeviceList
} from '@/hooks/use-device-trust'
import { useIsStandaloneServer } from '@/hooks/use-is-standalone-server'
import { useServerAdmitsRemoteWrites } from '@/hooks/use-server-admits-remote-writes'
import { useServerRemotePolicy } from '@/hooks/use-server-remote-policy'
import type { AcpTransport } from '@/lib/acp-transport'
import { isTauriContext, type ServerRemotePolicy } from '@/lib/tauri-runtime'
import { cn } from '@/lib/utils'
import { useRemoteStatus } from '@/stores/remote-status-store'

function statusToneFor(state: DeviceDisplayState): StatusTone {
  switch (state) {
    case 'pending':
      return 'warning'
    case 'approved':
      return 'success'
    case 'revoked':
      return 'danger'
    case 'rejected':
      return 'muted'
  }
}

export interface DevicesSectionProps {
  /** Injectable transport override for tests. */
  transport?: Partial<AcpTransport>
}

/**
 * Paired devices management section — mounted in Settings → About on BOTH
 * desktop (Tauri) and web clients so either trusted surface can approve,
 * reject, or revoke paired devices.
 */
export function DevicesSection({ transport }: DevicesSectionProps = {}): React.JSX.Element {
  const isDesktop = isTauriContext()
  const isStandalone = useIsStandaloneServer()
  const admitsWrites = useServerAdmitsRemoteWrites()
  const remoteStatus = useRemoteStatus()
  const sectionVisible = useSettingsSectionVisible()
  const serverPolicy = useServerRemotePolicy()
  const effectivePolicy: ServerRemotePolicy = isDesktop
    ? (remoteStatus?.remotePolicy ?? 'unresolved')
    : serverPolicy
  const {
    devices,
    loading,
    refreshing,
    errorKind,
    errorMessage,
    busyDeviceIds,
    actionError,
    currentDeviceId,
    currentDeviceAccess,
    pendingApprovalCodes,
    refresh,
    clearActionError,
    approve,
    reject,
    revoke,
    setAccess
  } = useDeviceList({
    enabled: sectionVisible,
    remotePolicy: effectivePolicy,
    transport
  })

  const [manualCodes, setManualCodes] = useState<Record<string, string>>({})
  const [revokeTarget, setRevokeTarget] = useState<DevicePublic | null>(null)
  // THIS device awaiting confirmation before it lowers itself to view-only.
  const [accessConfirmTarget, setAccessConfirmTarget] = useState<DevicePublic | null>(null)
  const [showPairQr, setShowPairQr] = useState(false)

  const currentDevice = currentDeviceId
    ? (devices.find((d) => d.id === currentDeviceId) ?? null)
    : null
  const isApprovedFullControlDevice = currentDevice
    ? currentDevice.approval === 'approved' &&
      !currentDevice.revoked &&
      currentDevice.access === 'full-control'
    : currentDeviceAccess === 'full-control'
  // Desktop hosts always own pairing when policy allows; shared-live web
  // clients (non-standalone) expose pairing only for approved full-control
  // devices under an unrestricted policy. Standalone web already hosts
  // ServerQrPopover + ServerSection's Connect another device card.
  const canPairFromSection = isDesktop
    ? effectivePolicy !== 'off' && effectivePolicy !== 'unresolved'
    : !isStandalone &&
      effectivePolicy === 'unrestricted' &&
      admitsWrites &&
      isApprovedFullControlDevice
  // Under "End-to-end encrypted relay only" the tunnel stays off, so the host
  // has no pairing route and `pairing.create` always fails (#2840). Connect
  // devices enroll by signing in to Troupe Connect instead.
  const relayOnlyBlocksPairing =
    isDesktop &&
    remoteStatus?.connectTunnel?.unavailableReason === 'e2ee-only' &&
    !remoteStatus?.tunnelUrl
  const pairAllowWrites = isDesktop
    ? effectivePolicy === 'unrestricted' && Boolean(remoteStatus?.allowWrites)
    : effectivePolicy === 'unrestricted' && admitsWrites

  const handleApprove = async (device: DevicePublic): Promise<void> => {
    const code = (pendingApprovalCodes[device.id] ?? manualCodes[device.id] ?? '').trim()
    if (code.length !== 6) return
    const ok = await approve(device.id, code, device.access)
    if (ok) {
      setManualCodes((prev) => {
        if (!(device.id in prev)) return prev
        const next = { ...prev }
        delete next[device.id]
        return next
      })
    }
  }

  const handleConfirmRevoke = async (): Promise<void> => {
    if (!revokeTarget) return
    const targetId = revokeTarget.id
    const ok = await revoke(targetId)
    if (ok) {
      setRevokeTarget((current) => (current?.id === targetId ? null : current))
    }
  }

  const handleAccessChange = (device: DevicePublic): void => {
    const nextAccess = toggledDeviceAccess(device.access)
    if (device.id === currentDeviceId && nextAccess === 'view-only') {
      clearActionError(device.id)
      setAccessConfirmTarget(device)
      return
    }
    void setAccess(device.id, nextAccess)
  }

  const handleConfirmAccessChange = async (): Promise<void> => {
    if (!accessConfirmTarget) return
    const targetId = accessConfirmTarget.id
    const ok = await setAccess(targetId, 'view-only')
    if (ok) {
      setAccessConfirmTarget((current) => (current?.id === targetId ? null : current))
    }
  }

  const accessDialogError =
    accessConfirmTarget !== null && actionError?.deviceId === accessConfirmTarget.id
      ? actionError.message
      : null

  const revokeTargetIsCurrent = revokeTarget !== null && revokeTarget.id === currentDeviceId
  const revokeDialogError =
    revokeTarget !== null && actionError?.deviceId === revokeTarget.id ? actionError.message : null

  const groupAction = (
    <div className="flex items-center gap-1.5">
      {canPairFromSection ? (
        <Button
          type="button"
          size="xs"
          variant="secondary"
          disabled={relayOnlyBlocksPairing}
          aria-describedby={relayOnlyBlocksPairing ? 'device-trust-pair-relay-only' : undefined}
          onClick={() => setShowPairQr((open) => !open)}
        >
          <QrCode size={12} aria-hidden="true" />
          {showPairQr ? 'Hide pairing QR' : 'Pair a device'}
        </Button>
      ) : null}
      {!loading &&
      effectivePolicy !== 'off' &&
      effectivePolicy !== 'unresolved' &&
      errorKind !== 'policy-off' ? (
        <Button
          type="button"
          size="xs"
          variant="ghost"
          disabled={refreshing}
          onClick={() => void refresh()}
          aria-label="Refresh devices"
        >
          <RefreshCw size={12} aria-hidden="true" />
          {refreshing ? 'Refreshing…' : 'Refresh'}
        </Button>
      ) : null}
    </div>
  )

  return (
    <>
      <SettingsGroup
        title="Paired devices"
        description="Manage devices that can connect to this Troupe host."
        actions={groupAction}
      >
        <div id={rowId('paired-devices')} className="scroll-mt-4 space-y-3">
          {canPairFromSection && relayOnlyBlocksPairing ? (
            <SettingsNotice tone="info" id="device-trust-pair-relay-only">
              {DEVICE_TRUST_COPY.pairingRelayOnly}
            </SettingsNotice>
          ) : null}
          {canPairFromSection && showPairQr && !relayOnlyBlocksPairing ? (
            <div className={cn('px-4 py-3', SETTINGS_CARD_CLASS)}>
              <ServerQrPanel
                enabled={sectionVisible && showPairQr}
                allowWrites={pairAllowWrites}
                remotePolicy={effectivePolicy}
                createPairing={transport?.createPairing}
              />
            </div>
          ) : null}

          {loading ? (
            <div className={cn('flex items-center justify-center py-6', SETTINGS_CARD_CLASS)}>
              <Spinner label="Loading paired devices" />
            </div>
          ) : effectivePolicy === 'off' || errorKind === 'policy-off' ? (
            <SettingsNotice tone="info">{DEVICE_TRUST_COPY.adminOff}</SettingsNotice>
          ) : errorMessage ? (
            <SettingsNotice
              tone="danger"
              role="alert"
              action={
                errorKind !== 'not-allowed' ? (
                  <Button
                    type="button"
                    size="xs"
                    variant="secondary"
                    onClick={() => void refresh()}
                  >
                    Try again
                  </Button>
                ) : undefined
              }
            >
              {errorMessage}
            </SettingsNotice>
          ) : devices.length === 0 ? (
            <SettingsEmptyState
              icon={<Smartphone size={20} />}
              title={DEVICE_TRUST_COPY.emptyTitle}
              description={DEVICE_TRUST_COPY.emptyDescription}
            />
          ) : (
            <SettingsCard>
              <ul className="divide-y divide-border" aria-label="Paired devices">
                {devices.map((device) => {
                  const state = deviceDisplayState(device)
                  const isCurrent = currentDeviceId !== null && device.id === currentDeviceId
                  const isBusy = busyDeviceIds.has(device.id)
                  const liveCode = pendingApprovalCodes[device.id] ?? null
                  const manualCode = manualCodes[device.id] ?? ''
                  const effectiveCode = (liveCode ?? manualCode).trim()
                  const rowError = actionError?.deviceId === device.id ? actionError.message : null
                  const nextAccess = toggledDeviceAccess(device.access)
                  // Administrator view-only policy blocks raising a device to full control.
                  const accessChangeBlocked =
                    nextAccess === 'full-control' && effectivePolicy === 'view-only'
                  // Legacy token clients bypass the host's access guard, so the
                  // host refuses access changes for them.
                  const compatAccessLocked = isCompatDevice(device)

                  return (
                    <li
                      key={device.id}
                      data-testid={`device-row-${device.id}`}
                      className="flex flex-col gap-2.5 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-4"
                    >
                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="truncate text-xs font-medium leading-4 text-foreground">
                            {device.name}
                          </span>
                          {isCurrent ? (
                            <span className="inline-flex shrink-0 items-center rounded-md bg-foreground/[0.08] px-1.5 py-0.5 text-xs font-medium text-foreground">
                              {DEVICE_TRUST_COPY.thisDeviceBadge}
                            </span>
                          ) : null}
                          <StatusWord tone={statusToneFor(state)}>
                            {formatDeviceState(state)}
                          </StatusWord>
                        </div>

                        <p className="text-xs leading-4 text-muted-foreground">
                          {device.platform} · {formatDeviceAccess(device.access)} · Last seen{' '}
                          {formatDeviceLastSeen(device.lastSeen)}
                        </p>

                        {device.compat || device.requiresTokenRotation ? (
                          <p className="text-xs leading-4 text-warning">
                            Legacy token client — rotate the server token to prevent re-enrollment.
                          </p>
                        ) : null}

                        {state === 'pending' ? (
                          <div className="flex flex-wrap items-center gap-2 pt-1">
                            {liveCode ? (
                              <span className="inline-flex items-center gap-1.5 rounded-md border border-border bg-background px-2 py-1 text-xs text-muted-foreground">
                                <span>Approval code</span>
                                <span
                                  data-testid={`approval-code-${device.id}`}
                                  className="font-mono text-sm font-semibold tracking-wider tabular-nums text-foreground"
                                >
                                  {liveCode}
                                </span>
                              </span>
                            ) : (
                              <Input
                                type="text"
                                inputMode="numeric"
                                maxLength={6}
                                value={manualCode}
                                onChange={(event) => {
                                  const digits = event.target.value.replace(/\D/g, '').slice(0, 6)
                                  setManualCodes((prev) => ({ ...prev, [device.id]: digits }))
                                }}
                                aria-label={`Approval code for ${device.name}`}
                                placeholder="6-digit code"
                                disabled={isBusy}
                                className="h-7 w-32 font-mono text-xs tabular-nums"
                              />
                            )}
                          </div>
                        ) : null}

                        {state === 'approved' && compatAccessLocked ? (
                          <p className="text-xs leading-4 text-muted-foreground">
                            {DEVICE_TRUST_COPY.compatAccessLocked}
                          </p>
                        ) : null}

                        {state === 'approved' && accessChangeBlocked && !compatAccessLocked ? (
                          <p className="text-xs leading-4 text-muted-foreground">
                            {DEVICE_TRUST_COPY.adminViewOnly}
                          </p>
                        ) : null}

                        {rowError ? (
                          <p role="alert" className="text-xs text-destructive">
                            {rowError}
                          </p>
                        ) : null}
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        {state === 'pending' ? (
                          <>
                            <Button
                              type="button"
                              size="xs"
                              variant="secondary"
                              disabled={isBusy || effectiveCode.length !== 6}
                              onClick={() => void handleApprove(device)}
                            >
                              Approve
                            </Button>
                            <Button
                              type="button"
                              size="xs"
                              variant="ghost"
                              disabled={isBusy}
                              onClick={() => void reject(device.id)}
                            >
                              Reject
                            </Button>
                          </>
                        ) : null}
                        {state === 'approved' ? (
                          <Button
                            type="button"
                            size="xs"
                            variant="secondary"
                            disabled={isBusy || accessChangeBlocked || compatAccessLocked}
                            onClick={() => handleAccessChange(device)}
                          >
                            {formatChangeAccessAction(device.access)}
                          </Button>
                        ) : null}
                        {state === 'approved' ? (
                          <Button
                            type="button"
                            size="xs"
                            variant="ghost"
                            disabled={isBusy}
                            className="text-destructive hover:text-destructive"
                            onClick={() => {
                              clearActionError(device.id)
                              setRevokeTarget(device)
                            }}
                          >
                            Revoke
                          </Button>
                        ) : null}
                      </div>
                    </li>
                  )
                })}
              </ul>
            </SettingsCard>
          )}
        </div>
      </SettingsGroup>

      <ConfirmDialog
        isOpen={revokeTarget !== null}
        title={revokeTargetIsCurrent ? 'Revoke this device?' : 'Revoke device?'}
        message={
          revokeTarget
            ? revokeTargetIsCurrent
              ? `Warning: ${revokeTarget.name} is this device. Revoking it will disconnect your session immediately and require pairing again from another trusted device.`
              : `${revokeTarget.name} will be disconnected and must pair again to reconnect.`
            : ''
        }
        confirmLabel={revokeTargetIsCurrent ? 'Revoke this device' : 'Revoke'}
        cancelLabel="Cancel"
        variant="danger"
        isLoading={revokeTarget !== null && busyDeviceIds.has(revokeTarget.id)}
        onConfirm={() => void handleConfirmRevoke()}
        onCancel={() => {
          if (revokeTarget && busyDeviceIds.has(revokeTarget.id)) return
          setRevokeTarget(null)
        }}
      >
        {revokeDialogError ? (
          <p role="alert" className="text-xs text-destructive">
            {revokeDialogError}
          </p>
        ) : null}
      </ConfirmDialog>

      <ConfirmDialog
        isOpen={accessConfirmTarget !== null}
        title={DEVICE_TRUST_COPY.selfViewOnlyConfirmTitle}
        message={
          accessConfirmTarget ? formatSelfViewOnlyConfirmMessage(accessConfirmTarget.name) : ''
        }
        confirmLabel={DEVICE_TRUST_COPY.selfViewOnlyConfirmLabel}
        cancelLabel="Cancel"
        variant="danger"
        isLoading={accessConfirmTarget !== null && busyDeviceIds.has(accessConfirmTarget.id)}
        onConfirm={() => void handleConfirmAccessChange()}
        onCancel={() => {
          if (accessConfirmTarget && busyDeviceIds.has(accessConfirmTarget.id)) return
          setAccessConfirmTarget(null)
        }}
      >
        {accessDialogError ? (
          <p role="alert" className="text-xs text-destructive">
            {accessDialogError}
          </p>
        ) : null}
      </ConfirmDialog>
    </>
  )
}
