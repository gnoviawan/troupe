import type { DevicePublic } from '@shared/types/generated/protocol'
import { useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { AlertTriangle, ChevronDown, Monitor, Smartphone, Tablet } from '@/components/icons'
import { RowMenu } from '@/components/settings/RowMenu'
import { SettingsEmptyState } from '@/components/settings/SettingsEmptyState'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger
} from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import {
  canRestoreDevice,
  DEVICE_TRUST_COPY,
  deviceDisplayState,
  formatChangesCodeLabel,
  formatDeviceLastSeen,
  isCompatDevice,
  useDeviceList
} from '@/hooks/use-device-trust'
import type { AcpTransport } from '@/lib/acp-transport'
import type { ServerRemotePolicy } from '@/lib/tauri-runtime'
import { groupDevices, isRemovedDevice } from './device-groups'
import { effectiveHostWrites, shownDeviceAccess } from './effective-writes'
import { ConflictReason, InlineLink, Tag } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

const APPROVAL_SWITCH_ID = 'remote-access-device-approval-switch'

/** "Ask before a new device joins": the host setting and how this client may change it. */
export interface DeviceApprovalRow {
  /** `null` while unknown. */
  value: boolean | null
  saving: boolean
  error: string | null
  /** Why this client can't change it (a browser without host proof). */
  unavailableReason: string | null
  onChange: (require: boolean) => void
}

export interface DevicesGroupProps {
  enabled: boolean
  remotePolicy: ServerRemotePolicy
  /** The host's "Let my devices make changes" (in Advanced); `null` while unknown. */
  hostWrites: boolean | null
  /** `null` hides the row: this client cannot reach the setting (the desktop app). */
  approval: DeviceApprovalRow | null
  /** The Connect login, for "Signed in as @{login}". */
  login: string | null
  /** Scroll to and focus a control elsewhere on the page ("Change"). */
  onFocus: (anchorId: string) => void
  /** Injectable transport override for tests. */
  transport?: Partial<AcpTransport>
}

/** "{platform} · {how it joined} · Last seen {rel}" (spec section 2.3, Section 4). */
export function deviceMetaLine(device: DevicePublic, login: string | null): string {
  const seen = fillCopy('devices.lastSeen', { rel: formatDeviceLastSeen(device.lastSeen) })
  if (isCompatDevice(device)) {
    // A legacy token keeps whatever access it was granted, Make changes included.
    const access =
      device.access === 'full-control'
        ? REMOTE_ACCESS_COPY['devices.access.makeChanges']
        : REMOTE_ACCESS_COPY['devices.access.viewOnly']
    return `${device.platform} · ${REMOTE_ACCESS_COPY['devices.legacy.meta']} · ${access} · ${seen}`
  }
  const joined =
    device.origin === 'connect' && login
      ? fillCopy('devices.joined.signedIn', { login })
      : REMOTE_ACCESS_COPY['devices.joined.paired']
  return `${device.platform} · ${joined} · ${seen}`
}

function DeviceIcon({ platform }: { platform: string }): React.JSX.Element {
  const p = platform.toLowerCase()
  const Icon = /ipad|tablet/.test(p)
    ? Tablet
    : /android|iphone|ios|phone|mobile/.test(p)
      ? Smartphone
      : Monitor
  return (
    <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-foreground/[0.05] text-muted-foreground">
      <Icon size={14} aria-hidden="true" />
    </span>
  )
}

/** "Change this device to View only?" + the rest, for the confirm's title and body. */
function splitQuestion(text: string): { title: string; body: string } {
  const at = text.indexOf('? ')
  return at < 0
    ? { title: text, body: '' }
    : { title: text.slice(0, at + 1), body: text.slice(at + 2) }
}

const ROW_CLASS = 'flex flex-wrap items-center gap-3 px-4 py-3'
const REQUEST_ROW_CLASS = 'flex flex-wrap items-center gap-3 bg-warning/10 px-4 py-3'

const ACCESS_CHOICES = [
  ['full-control', 'approve.full', 'approve.full.description'],
  ['view-only', 'approve.view', 'approve.view.description']
] as const

/**
 * Devices (build contract 2026-12-18, mockup `Settings.dc.html`): one card with
 * Ask before a new device joins, why devices can only watch, the devices
 * asking in, the active devices with an access menu each, one row for the
 * devices not seen in 30 days, one for the old access link ones, and the
 * History link to the removed ones. The Rune twin is
 * `settings_remote_access_devices_view.rs`.
 */
export function DevicesGroup(props: DevicesGroupProps): React.JSX.Element {
  const {
    devices,
    loading,
    errorKind,
    errorMessage,
    busyDeviceIds,
    actionError,
    currentDeviceId,
    pendingApprovalCodes,
    refresh,
    clearActionError,
    approve,
    reject,
    revoke,
    restore,
    forget,
    setAccess,
    allowDevice
  } = useDeviceList({
    enabled: props.enabled,
    remotePolicy: props.remotePolicy,
    transport: props.transport
  })
  const [manualCodes, setManualCodes] = useState<Record<string, string>>({})
  const [removeTarget, setRemoveTarget] = useState<DevicePublic | null>(null)
  const [lowerTarget, setLowerTarget] = useState<DevicePublic | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<DevicePublic | null>(null)
  const [staleShown, setStaleShown] = useState(false)
  const [staleConfirm, setStaleConfirm] = useState(false)
  const [historyShown, setHistoryShown] = useState(false)

  const adminOff = props.remotePolicy === 'off' || errorKind === 'policy-off'
  const adminViewOnly = props.remotePolicy === 'view-only'
  const writes = effectiveHostWrites(props.remotePolicy, props.hostWrites)
  const groups = groupDevices(devices, Date.now(), currentDeviceId)
  const isApproved = (d: DevicePublic): boolean => deviceDisplayState(d) === 'approved'
  const isPending = (d: DevicePublic): boolean => deviceDisplayState(d) === 'pending'

  const codeFor = (device: DevicePublic): string =>
    (pendingApprovalCodes[device.id] ?? manualCodes[device.id] ?? '').trim()
  const clearManualCode = (id: string): void =>
    setManualCodes((prev) => {
      if (!(id in prev)) return prev
      const next = { ...prev }
      delete next[id]
      return next
    })

  const onAccess = (device: DevicePublic, next: string): void => {
    if (next === device.access || (next !== 'view-only' && next !== 'full-control')) return
    if (device.id === currentDeviceId && next === 'view-only') {
      clearActionError(device.id)
      setLowerTarget(device)
      return
    }
    void setAccess(device.id, next)
  }

  const errorFor = (device: DevicePublic): React.ReactNode =>
    actionError?.deviceId === device.id ? (
      <p role="alert" className="mt-1 text-xs text-destructive">
        {actionError.message}
      </p>
    ) : null

  /** The device's code: the live one in bold, else an input for the one it shows. */
  const codeSlot = (device: DevicePublic, label: string): React.ReactNode => {
    const live = pendingApprovalCodes[device.id]
    if (live)
      return (
        <strong
          data-testid={`approval-code-${device.id}`}
          className="font-mono font-semibold tracking-wider tabular-nums text-foreground"
        >
          {live.replace(/^(\d{3})(\d{3})$/, '$1 $2')}
        </strong>
      )
    return (
      <Input
        type="text"
        inputMode="numeric"
        maxLength={6}
        value={manualCodes[device.id] ?? ''}
        disabled={busyDeviceIds.has(device.id)}
        onChange={(event) => {
          const digits = event.target.value.replace(/\D/g, '').slice(0, 6)
          setManualCodes((prev) => ({ ...prev, [device.id]: digits }))
        }}
        aria-label={label}
        placeholder="6-digit code"
        className="h-7 w-32 font-mono text-xs tabular-nums"
      />
    )
  }

  /** "{device} wants to join. It should show {code}." with Allow, full control · View only · Deny. */
  const joinRow = (device: DevicePublic): React.JSX.Element => {
    const busy = busyDeviceIds.has(device.id)
    const ready = codeFor(device).length === 6
    const [before, after = ''] = REMOTE_ACCESS_COPY['request.line'].split('{code}')
    const allow = async (access: 'full' | 'view'): Promise<void> => {
      if (await allowDevice(device.id, access, codeFor(device))) clearManualCode(device.id)
    }
    return (
      <div
        key={device.id}
        data-testid={`device-request-${device.id}`}
        className={REQUEST_ROW_CLASS}
      >
        <div className="min-w-0 flex-1">
          <p className="flex flex-wrap items-center gap-1 text-xs font-medium leading-4 text-foreground">
            <AlertTriangle size={12} aria-hidden="true" className="text-warning" />
            <span>{before.replace('{device}', device.name)}</span>
            {codeSlot(device, `Approval code for ${device.name}`)}
            <span>{after}</span>
          </p>
          {errorFor(device)}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            type="button"
            variant="secondary"
            size="xs"
            className="pointer-coarse:min-h-11"
            disabled={busy || !ready || adminViewOnly}
            onClick={() => void allow('full')}
          >
            {REMOTE_ACCESS_COPY['request.allowFull']}
          </Button>
          <Button
            type="button"
            variant="secondary"
            size="xs"
            className="pointer-coarse:min-h-11"
            disabled={busy || !ready}
            onClick={() => void allow('view')}
          >
            {REMOTE_ACCESS_COPY['request.allowView']}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="xs"
            className="pointer-coarse:min-h-11"
            disabled={busy}
            onClick={() => void reject(device.id)}
          >
            {REMOTE_ACCESS_COPY['request.deny']}
          </Button>
        </div>
      </div>
    )
  }

  /** (H2) An approved view-only Connect device asking to make changes. */
  const changeRow = (device: DevicePublic): React.JSX.Element => {
    const busy = busyDeviceIds.has(device.id)
    const [before, after = ''] = REMOTE_ACCESS_COPY['devices.request.code'].split('{code}')
    const onApprove = async (): Promise<void> => {
      if (await approve(device.id, codeFor(device), 'full-control')) clearManualCode(device.id)
    }
    return (
      <div
        key={`change-${device.id}`}
        data-testid={`device-request-${device.id}`}
        className={REQUEST_ROW_CLASS}
      >
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-1.5 text-xs font-medium leading-4 text-foreground">
            <AlertTriangle size={12} aria-hidden="true" className="text-warning" />
            {fillCopy('devices.request.title', { device: device.name })}
          </p>
          <p className="mt-0.5 flex flex-wrap items-center gap-1 text-xs leading-4 text-muted-foreground">
            <span>{before.replace('{device}', device.name)}</span>
            {codeSlot(device, formatChangesCodeLabel(device.name))}
            <span>{after}</span>
          </p>
          {errorFor(device)}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            type="button"
            variant="secondary"
            size="xs"
            className="pointer-coarse:min-h-11"
            disabled={busy || codeFor(device).length !== 6}
            onClick={() => void onApprove()}
          >
            {REMOTE_ACCESS_COPY['devices.request.approve']}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="xs"
            className="pointer-coarse:min-h-11"
            disabled={busy}
            onClick={() => void reject(device.id)}
          >
            {REMOTE_ACCESS_COPY['devices.request.deny']}
          </Button>
        </div>
      </div>
    )
  }

  /** One approved device: name, This device tag, meta line, access menu and `…` menu. */
  const deviceRow = (device: DevicePublic): React.JSX.Element => {
    const busy = busyDeviceIds.has(device.id)
    const shown = shownDeviceAccess(device.access, writes)
    const word = REMOTE_ACCESS_COPY[shown === 'full-control' ? 'approve.full' : 'approve.view']
    const quiet = lowerTarget !== null || removeTarget !== null || device.changesRequested === true
    return (
      <div key={device.id} data-testid={`device-row-${device.id}`} className={ROW_CLASS}>
        <DeviceIcon platform={device.platform} />
        <div className="min-w-0 flex-1">
          <p className="flex flex-wrap items-center gap-2 text-xs font-medium leading-4 text-foreground">
            <span className="truncate">{device.name}</span>
            {device.id === currentDeviceId && <Tag>{REMOTE_ACCESS_COPY['devices.thisDevice']}</Tag>}
          </p>
          <p className="mt-0.5 text-xs leading-4 text-muted-foreground">
            {deviceMetaLine(device, props.login)}
          </p>
          {!quiet && errorFor(device)}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                type="button"
                variant="secondary"
                size="xs"
                className="pointer-coarse:min-h-11"
                aria-label={`Access for ${device.name}: ${word}`}
                disabled={busy || writes !== true}
              >
                {word}
                <ChevronDown size={12} aria-hidden="true" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent
              align="end"
              className="w-72"
              aria-label={`Access for ${device.name}`}
            >
              <DropdownMenuRadioGroup
                value={shown}
                onValueChange={(next) => onAccess(device, next)}
              >
                {ACCESS_CHOICES.map(([value, label, description]) => (
                  <DropdownMenuRadioItem
                    key={value}
                    value={value}
                    disabled={value === 'full-control' && adminViewOnly}
                  >
                    <span className="flex flex-col gap-0.5">
                      <span>{REMOTE_ACCESS_COPY[label]}</span>
                      <span className="text-xs text-muted-foreground">
                        {REMOTE_ACCESS_COPY[description]}
                      </span>
                    </span>
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
          <RowMenu label={`More for ${device.name}`}>
            <DropdownMenuItem
              className="text-destructive focus:text-destructive"
              onSelect={() => {
                clearActionError(device.id)
                setRemoveTarget(device)
              }}
            >
              {REMOTE_ACCESS_COPY['devices.menu.remove']}
            </DropdownMenuItem>
          </RowMenu>
        </div>
      </div>
    )
  }

  const removedRow = (device: DevicePublic): React.JSX.Element => {
    const busy = busyDeviceIds.has(device.id)
    return (
      <div key={device.id} data-testid={`removed-device-row-${device.id}`} className={ROW_CLASS}>
        <DeviceIcon platform={device.platform} />
        <div className="min-w-0 flex-1">
          <p className="flex flex-wrap items-center gap-2 text-xs font-medium leading-4 text-foreground">
            <span className="truncate">{device.name}</span>
            <Tag>
              {device.revoked
                ? REMOTE_ACCESS_COPY['devices.removed.tag']
                : REMOTE_ACCESS_COPY['devices.removed.deniedTag']}
            </Tag>
          </p>
          <p className="mt-0.5 text-xs leading-4 text-muted-foreground">
            {deviceMetaLine(device, props.login)}
          </p>
          {deleteTarget === null && errorFor(device)}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {canRestoreDevice(device) && (
            <Button
              type="button"
              variant="secondary"
              size="xs"
              disabled={busy}
              onClick={() => void restore(device.id)}
            >
              {REMOTE_ACCESS_COPY['devices.removed.restore']}
            </Button>
          )}
          <Button
            type="button"
            variant="ghost"
            size="xs"
            disabled={busy}
            onClick={() => {
              clearActionError(device.id)
              setDeleteTarget(device)
            }}
          >
            {REMOTE_ACCESS_COPY['devices.removed.delete']}
          </Button>
        </div>
      </div>
    )
  }

  // After the confirm, each stale device is revoked in turn; History can restore
  // them. Devices waiting for you are never stale (`groupDevices`).
  const removeStale = async (): Promise<void> => {
    for (const device of groups.stale) await revoke(device.id)
  }
  const removeAll = fillCopy('devices.stale.removeAll', { n: groups.stale.length })
  // A stale device that failed to go keeps its error beside Remove all while the
  // list is folded; shown, its own row says it.
  const staleError =
    !staleShown && actionError && groups.stale.some((d) => d.id === actionError.deviceId)
      ? actionError.message
      : null

  const lower = splitQuestion(REMOTE_ACCESS_COPY['devices.lower.confirm'])
  const remove = splitQuestion(
    fillCopy(
      removeTarget !== null && removeTarget.id === currentDeviceId
        ? 'devices.remove.confirmSelf'
        : 'devices.remove.confirm',
      { device: removeTarget?.name ?? '' }
    )
  )
  const forgetQuestion = splitQuestion(
    fillCopy('devices.removed.deleteConfirm', { device: deleteTarget?.name ?? '' })
  )
  const dialogError = (target: DevicePublic | null): React.ReactNode =>
    target && actionError?.deviceId === target.id ? (
      <p role="alert" className="text-xs text-destructive">
        {actionError.message}
      </p>
    ) : null

  if (adminOff) {
    return (
      <SettingsGroup layout="stacked" title={REMOTE_ACCESS_COPY['devices.title']}>
        <div id={REMOTE_ACCESS_ANCHORS.devices}>
          <SettingsNotice>{REMOTE_ACCESS_COPY['devices.adminOff']}</SettingsNotice>
        </div>
      </SettingsGroup>
    )
  }

  const removed = devices.filter(isRemovedDevice)
  const staleBusy = groups.stale.some((d) => busyDeviceIds.has(d.id))
  const empty =
    groups.active.length === 0 &&
    groups.stale.length === 0 &&
    groups.legacy.length === 0 &&
    groups.removedCount === 0
  const loaded = !loading && !errorMessage

  return (
    <>
      <SettingsGroup
        layout="stacked"
        title={REMOTE_ACCESS_COPY['devices.title']}
        meta={
          loaded
            ? fillCopy('devices.active', { n: groups.active.filter(isApproved).length })
            : undefined
        }
      >
        <SettingsCard id={REMOTE_ACCESS_ANCHORS.devices}>
          {props.approval && (
            <div id={REMOTE_ACCESS_ANCHORS.deviceApproval} className="scroll-mt-4">
              <SettingsRow
                htmlFor={APPROVAL_SWITCH_ID}
                label={REMOTE_ACCESS_COPY['devices.ask']}
                description={REMOTE_ACCESS_COPY['devices.ask.description']}
                layout="inline"
              >
                <Switch
                  id={APPROVAL_SWITCH_ID}
                  aria-describedby={settingsDescriptionId(APPROVAL_SWITCH_ID)}
                  checked={props.approval.value === true}
                  disabled={
                    Boolean(props.approval.unavailableReason) ||
                    props.remotePolicy === 'unresolved' ||
                    props.approval.value === null ||
                    props.approval.saving
                  }
                  onCheckedChange={props.approval.onChange}
                />
              </SettingsRow>
              {props.approval.unavailableReason && (
                <div className="-mt-2 flex flex-col px-4 pb-3">
                  <ConflictReason reason={props.approval.unavailableReason} />
                </div>
              )}
            </div>
          )}

          {writes === false && (
            <div className="px-4 py-2.5" data-testid="devices-writes-conflict">
              <ConflictReason
                reason={
                  adminViewOnly
                    ? REMOTE_ACCESS_COPY['devices.writes.adminViewOnly']
                    : REMOTE_ACCESS_COPY['devices.writes.offCaption']
                }
                onChange={
                  adminViewOnly
                    ? undefined
                    : () => props.onFocus(REMOTE_ACCESS_ANCHORS.deviceWrites)
                }
              />
            </div>
          )}

          {loading && (
            <div className="flex items-center justify-center py-6">
              <Spinner label="Loading devices" />
            </div>
          )}
          {loaded && (
            <>
              {groups.active.filter(isPending).map(joinRow)}
              {groups.active.filter((d) => isApproved(d) && d.changesRequested).map(changeRow)}
              {groups.active.filter(isApproved).map(deviceRow)}

              {groups.stale.length > 0 && (
                <div data-testid="devices-stale" className={ROW_CLASS}>
                  <div className="min-w-0 flex-1">
                    <p className="text-xs font-medium leading-4 text-foreground">
                      {fillCopy('devices.stale', { n: groups.stale.length })}
                    </p>
                    {staleError && (
                      <p role="alert" className="mt-1 text-xs text-destructive">
                        {staleError}
                      </p>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    {!staleShown && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="xs"
                        onClick={() => setStaleShown(true)}
                      >
                        {REMOTE_ACCESS_COPY['devices.stale.show']}
                      </Button>
                    )}
                    <Button
                      type="button"
                      variant="secondary"
                      size="xs"
                      disabled={staleBusy}
                      onClick={() => setStaleConfirm(true)}
                    >
                      {removeAll}
                    </Button>
                  </div>
                </div>
              )}
              {staleShown && groups.stale.map(deviceRow)}

              {groups.legacy.length > 0 && (
                <div data-testid="devices-legacy" className="bg-warning/10 px-4 py-3">
                  <p className="text-xs font-medium leading-4 text-warning">
                    {fillCopy('devices.legacyGroup.title', { n: groups.legacy.length })}
                  </p>
                  <p className="mt-0.5 text-xs leading-4 text-muted-foreground">
                    {REMOTE_ACCESS_COPY['devices.legacyGroup.body']}
                  </p>
                </div>
              )}

              {removed.length > 0 &&
                (historyShown ? (
                  <>
                    <p className="px-4 py-2.5 text-xs leading-4 text-muted-foreground">
                      {REMOTE_ACCESS_COPY['devices.removed.body']}
                    </p>
                    {removed.map(removedRow)}
                  </>
                ) : (
                  <div className="px-4 py-2.5">
                    <InlineLink onClick={() => setHistoryShown(true)}>
                      {fillCopy('devices.history', { n: removed.length })}
                    </InlineLink>
                  </div>
                ))}

              {empty && (
                <SettingsEmptyState
                  icon={<Smartphone size={20} />}
                  title={REMOTE_ACCESS_COPY['devices.empty.title']}
                  description={REMOTE_ACCESS_COPY['devices.empty.body']}
                />
              )}
            </>
          )}
        </SettingsCard>
        {!loading && errorMessage && (
          <SettingsNotice
            tone="danger"
            role="alert"
            action={
              errorKind !== 'not-allowed' ? (
                <Button type="button" size="xs" variant="secondary" onClick={() => void refresh()}>
                  Try again
                </Button>
              ) : undefined
            }
          >
            {errorMessage}
          </SettingsNotice>
        )}
        {props.approval?.error && (
          <SettingsNotice tone="danger" role="alert">
            {props.approval.error}
          </SettingsNotice>
        )}
      </SettingsGroup>

      <ConfirmDialog
        isOpen={removeTarget !== null}
        title={remove.title}
        message={remove.body}
        confirmLabel={REMOTE_ACCESS_COPY['devices.menu.remove']}
        cancelLabel="Cancel"
        variant="danger"
        isLoading={removeTarget !== null && busyDeviceIds.has(removeTarget.id)}
        onConfirm={() => {
          if (!removeTarget) return
          const id = removeTarget.id
          void revoke(id).then((ok) => {
            if (ok) setRemoveTarget((t) => (t?.id === id ? null : t))
          })
        }}
        onCancel={() => {
          if (removeTarget && busyDeviceIds.has(removeTarget.id)) return
          setRemoveTarget(null)
        }}
      >
        {dialogError(removeTarget)}
      </ConfirmDialog>

      <ConfirmDialog
        isOpen={staleConfirm}
        title={`${removeAll}?`}
        message={REMOTE_ACCESS_COPY['devices.removed.body']}
        confirmLabel={removeAll}
        cancelLabel="Cancel"
        variant="danger"
        onConfirm={() => {
          setStaleConfirm(false)
          void removeStale()
        }}
        onCancel={() => setStaleConfirm(false)}
      />

      <ConfirmDialog
        isOpen={deleteTarget !== null}
        title={forgetQuestion.title}
        message={forgetQuestion.body}
        confirmLabel={REMOTE_ACCESS_COPY['devices.removed.delete']}
        cancelLabel="Cancel"
        variant="danger"
        isLoading={deleteTarget !== null && busyDeviceIds.has(deleteTarget.id)}
        onConfirm={() => {
          if (!deleteTarget) return
          const id = deleteTarget.id
          void forget(id).then((ok) => {
            if (ok) setDeleteTarget((t) => (t?.id === id ? null : t))
          })
        }}
        onCancel={() => {
          if (deleteTarget && busyDeviceIds.has(deleteTarget.id)) return
          setDeleteTarget(null)
        }}
      >
        {dialogError(deleteTarget)}
      </ConfirmDialog>

      <ConfirmDialog
        isOpen={lowerTarget !== null}
        title={lower.title}
        message={lower.body}
        confirmLabel={DEVICE_TRUST_COPY.selfViewOnlyConfirmLabel}
        cancelLabel="Cancel"
        variant="danger"
        isLoading={lowerTarget !== null && busyDeviceIds.has(lowerTarget.id)}
        onConfirm={() => {
          if (!lowerTarget) return
          const id = lowerTarget.id
          void setAccess(id, 'view-only').then((ok) => {
            if (ok) setLowerTarget((t) => (t?.id === id ? null : t))
          })
        }}
        onCancel={() => {
          if (lowerTarget && busyDeviceIds.has(lowerTarget.id)) return
          setLowerTarget(null)
        }}
      >
        {dialogError(lowerTarget)}
      </ConfirmDialog>
    </>
  )
}

export { APPROVAL_SWITCH_ID }
