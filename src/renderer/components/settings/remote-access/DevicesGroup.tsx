import type { DeviceAccess, DevicePublic } from '@shared/types/generated/protocol'
import { useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Monitor,
  QrCode,
  Smartphone,
  Tablet
} from '@/components/icons'
import { RowMenu } from '@/components/settings/RowMenu'
import { SettingsEmptyState } from '@/components/settings/SettingsEmptyState'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { SettingsSegmented } from '@/components/settings/SettingsSegmented'
import { Button } from '@/components/ui/button'
import { DropdownMenuItem } from '@/components/ui/dropdown-menu'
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
import { effectiveHostWrites, shownDeviceAccess } from './effective-writes'
import { ConflictReason, CopyWithCode, Tag } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

const WRITES_SWITCH_ID = 'remote-access-device-writes-switch'
const APPROVAL_SWITCH_ID = 'remote-access-device-approval-switch'

/** "Require approval for new devices": the host setting and how this client may change it. */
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
  /** "Let my devices make changes"; `null` while unknown. */
  hostWrites: boolean | null
  writesSaving: boolean
  writesError: string | null
  /** Why this client can't change the host switch (a browser without host proof). */
  writesUnavailable?: string | null
  onWritesChange: (allow: boolean) => void
  /** `null` hides the row: this client cannot reach the setting (the desktop app). */
  approval: DeviceApprovalRow | null
  /** The Connect login, for "Signed in as @{login}". */
  login: string | null
  onAddDevice: () => void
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

const ACCESS_OPTIONS = [
  { value: 'view-only' as const, label: REMOTE_ACCESS_COPY['devices.access.viewOnly'] },
  { value: 'full-control' as const, label: REMOTE_ACCESS_COPY['devices.access.makeChanges'] }
]

/** Section 4 of Remote access: who can open this computer and what each can do. */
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
    setAccess
  } = useDeviceList({
    enabled: props.enabled,
    remotePolicy: props.remotePolicy,
    transport: props.transport
  })
  const [manualCodes, setManualCodes] = useState<Record<string, string>>({})
  const [removeTarget, setRemoveTarget] = useState<DevicePublic | null>(null)
  const [lowerTarget, setLowerTarget] = useState<DevicePublic | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<DevicePublic | null>(null)
  const [removedOpen, setRemovedOpen] = useState(false)

  const adminOff = props.remotePolicy === 'off' || errorKind === 'policy-off'
  const adminViewOnly = props.remotePolicy === 'view-only'
  const writes = effectiveHostWrites(props.remotePolicy, props.hostWrites)
  const writesOn = writes === true
  const visible = devices.filter((d) => !d.revoked && deviceDisplayState(d) !== 'rejected')
  // Removed and denied devices stay listed (collapsed) so the owner can see
  // why one is refused and restore or delete it.
  const removed = devices.filter((d) => d.revoked || deviceDisplayState(d) === 'rejected')
  const approved = visible.filter((d) => deviceDisplayState(d) === 'approved')
  // Row B: devices waiting for approval, and (H2) approved view-only devices
  // that signed in through Troupe Connect and ask to make changes. An asking
  // device also keeps its normal row below.
  const requests = visible.filter(
    (d) =>
      deviceDisplayState(d) === 'pending' ||
      (deviceDisplayState(d) === 'approved' && d.changesRequested === true)
  )

  const addAction = (
    <Button
      type="button"
      variant="secondary"
      size="xs"
      disabled={adminOff || props.remotePolicy === 'unresolved'}
      onClick={props.onAddDevice}
    >
      <QrCode size={12} aria-hidden="true" />
      {REMOTE_ACCESS_COPY['devices.add']}
    </Button>
  )

  const onAccess = (device: DevicePublic, next: DeviceAccess): void => {
    if (next === device.access) return
    if (device.id === currentDeviceId && next === 'view-only') {
      clearActionError(device.id)
      setLowerTarget(device)
      return
    }
    void setAccess(device.id, next)
  }

  const onApprove = async (device: DevicePublic): Promise<void> => {
    const code = (pendingApprovalCodes[device.id] ?? manualCodes[device.id] ?? '').trim()
    if (code.length !== 6) return
    // A change request (H2) asks for full control; a new device keeps the
    // access it was paired with.
    const access: DeviceAccess =
      deviceDisplayState(device) === 'approved' ? 'full-control' : device.access
    const ok = await approve(device.id, code, access)
    if (!ok) return
    setManualCodes((prev) => {
      if (!(device.id in prev)) return prev
      const next = { ...prev }
      delete next[device.id]
      return next
    })
  }

  const lower = splitQuestion(REMOTE_ACCESS_COPY['devices.lower.confirm'])
  const remove = splitQuestion(
    fillCopy(
      removeTarget !== null && removeTarget.id === currentDeviceId
        ? 'devices.remove.confirmSelf'
        : removeTarget !== null && isCompatDevice(removeTarget)
          ? 'devices.remove.confirmLegacy'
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

  return (
    <>
      <SettingsGroup
        layout="stacked"
        title={REMOTE_ACCESS_COPY['devices.title']}
        meta={loading ? undefined : String(visible.length)}
        actions={addAction}
      >
        <SettingsCard id={REMOTE_ACCESS_ANCHORS.devices}>
          <div id={REMOTE_ACCESS_ANCHORS.deviceWrites} className="scroll-mt-4">
            <SettingsRow
              htmlFor={WRITES_SWITCH_ID}
              label={REMOTE_ACCESS_COPY['devices.writes']}
              description={REMOTE_ACCESS_COPY['devices.writes.description']}
              layout="inline"
              disabled={adminViewOnly}
            >
              <Switch
                id={WRITES_SWITCH_ID}
                aria-describedby={settingsDescriptionId(WRITES_SWITCH_ID)}
                checked={writesOn}
                disabled={
                  adminViewOnly ||
                  Boolean(props.writesUnavailable) ||
                  props.remotePolicy === 'unresolved' ||
                  props.hostWrites === null ||
                  props.writesSaving
                }
                onCheckedChange={props.onWritesChange}
              />
            </SettingsRow>
            {(adminViewOnly || props.hostWrites === false || props.writesUnavailable) && (
              <div className="-mt-2 flex flex-col px-4 pb-3">
                {(adminViewOnly || props.hostWrites === false) && (
                  <ConflictReason
                    reason={
                      adminViewOnly
                        ? REMOTE_ACCESS_COPY['devices.writes.adminViewOnly']
                        : REMOTE_ACCESS_COPY['devices.writes.offCaption']
                    }
                  />
                )}
                {props.writesUnavailable && !adminViewOnly && (
                  <ConflictReason reason={props.writesUnavailable} />
                )}
              </div>
            )}
          </div>

          {props.approval && (
            <div id={REMOTE_ACCESS_ANCHORS.deviceApproval} className="scroll-mt-4">
              <SettingsRow
                htmlFor={APPROVAL_SWITCH_ID}
                label={REMOTE_ACCESS_COPY['devices.approval']}
                description={
                  <CopyWithCode text={REMOTE_ACCESS_COPY['devices.approval.description']} />
                }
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

          {requests.map((device) => {
            const liveCode = pendingApprovalCodes[device.id] ?? null
            const manual = manualCodes[device.id] ?? ''
            const code = (liveCode ?? manual).trim()
            const busy = busyDeviceIds.has(device.id)
            const changeRequest = deviceDisplayState(device) === 'approved'
            return (
              <div
                key={device.id}
                data-testid={`device-request-${device.id}`}
                className="flex flex-wrap items-center gap-3 bg-warning/10 px-4 py-3"
              >
                <DeviceIcon platform={device.platform} />
                <div className="min-w-0 flex-1">
                  <p className="flex items-center gap-1.5 text-xs font-medium leading-4 text-foreground">
                    <AlertTriangle size={12} aria-hidden="true" className="text-warning" />
                    {fillCopy('devices.request.title', { device: device.name })}
                  </p>
                  {liveCode ? (
                    <p className="mt-0.5 text-xs leading-4 text-muted-foreground">
                      {REMOTE_ACCESS_COPY['devices.request.code']
                        .split(/(\{device\}|\{code\})/)
                        .map((part, i) =>
                          part === '{device}' ? (
                            <span key={`d${i}`}>{device.name}</span>
                          ) : part === '{code}' ? (
                            <strong
                              key={`c${i}`}
                              data-testid={`approval-code-${device.id}`}
                              className="font-mono font-semibold tracking-wider tabular-nums text-foreground"
                            >
                              {liveCode.replace(/^(\d{3})(\d{3})$/, '$1 $2')}
                            </strong>
                          ) : (
                            part
                          )
                        )}
                    </p>
                  ) : (
                    <Input
                      type="text"
                      inputMode="numeric"
                      maxLength={6}
                      value={manual}
                      disabled={busy}
                      onChange={(event) => {
                        const digits = event.target.value.replace(/\D/g, '').slice(0, 6)
                        setManualCodes((prev) => ({ ...prev, [device.id]: digits }))
                      }}
                      aria-label={
                        changeRequest
                          ? formatChangesCodeLabel(device.name)
                          : `Approval code for ${device.name}`
                      }
                      placeholder="6-digit code"
                      className="mt-1 h-7 w-32 font-mono text-xs tabular-nums"
                    />
                  )}
                  {actionError?.deviceId === device.id && (
                    <p role="alert" className="mt-1 text-xs text-destructive">
                      {actionError.message}
                    </p>
                  )}
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <Button
                    type="button"
                    variant="secondary"
                    size="xs"
                    className="pointer-coarse:min-h-11"
                    disabled={busy || code.length !== 6}
                    onClick={() => void onApprove(device)}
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
          })}

          {loading ? (
            <div className="flex items-center justify-center py-6">
              <Spinner label="Loading devices" />
            </div>
          ) : errorMessage ? (
            <div className="px-4 py-3">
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
            </div>
          ) : (
            approved.map((device) => {
              const legacy = isCompatDevice(device)
              const busy = busyDeviceIds.has(device.id)
              const raiseBlocked = adminViewOnly && device.access !== 'full-control'
              return (
                <div
                  key={device.id}
                  data-testid={`device-row-${device.id}`}
                  className="flex flex-wrap items-center gap-3 px-4 py-3"
                >
                  <DeviceIcon platform={device.platform} />
                  <div className="min-w-0 flex-1">
                    <p className="flex flex-wrap items-center gap-2 text-xs font-medium leading-4 text-foreground">
                      <span className="truncate">{device.name}</span>
                      {device.id === currentDeviceId && (
                        <Tag>{REMOTE_ACCESS_COPY['devices.thisDevice']}</Tag>
                      )}
                    </p>
                    <p className="mt-0.5 text-xs leading-4 text-muted-foreground">
                      {deviceMetaLine(device, props.login)}
                    </p>
                    {(legacy || device.requiresTokenRotation) && (
                      <p className="mt-0.5 text-xs leading-4 text-warning">
                        {REMOTE_ACCESS_COPY['devices.legacy.rotate']}
                      </p>
                    )}
                    {actionError?.deviceId === device.id &&
                      !lowerTarget &&
                      !removeTarget &&
                      device.changesRequested !== true && (
                        <p role="alert" className="mt-1 text-xs text-destructive">
                          {actionError.message}
                        </p>
                      )}
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    {legacy ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="xs"
                        onClick={props.onAddDevice}
                      >
                        {REMOTE_ACCESS_COPY['devices.legacy.pairAgain']}
                      </Button>
                    ) : (
                      <SettingsSegmented<DeviceAccess>
                        label={`Access for ${device.name}`}
                        options={ACCESS_OPTIONS.map((o) => ({
                          ...o,
                          disabled: o.value === 'full-control' && raiseBlocked
                        }))}
                        value={shownDeviceAccess(device.access, writes)}
                        disabled={!writesOn || busy}
                        onValueChange={(next) => onAccess(device, next)}
                      />
                    )}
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
            })
          )}
        </SettingsCard>
        {!loading && !errorMessage && removed.length > 0 && (
          <SettingsCard data-testid="removed-devices">
            <button
              type="button"
              aria-expanded={removedOpen}
              className="flex w-full items-center gap-2 px-4 py-3 text-left text-xs font-medium text-foreground"
              onClick={() => setRemovedOpen((open) => !open)}
            >
              {removedOpen ? (
                <ChevronDown size={12} aria-hidden="true" />
              ) : (
                <ChevronRight size={12} aria-hidden="true" />
              )}
              {fillCopy('devices.removed.title', { n: removed.length })}
            </button>
            {removedOpen && (
              <>
                <p className="-mt-1 px-4 pb-2 text-xs leading-4 text-muted-foreground">
                  {REMOTE_ACCESS_COPY['devices.removed.body']}
                </p>
                {removed.map((device) => {
                  const busy = busyDeviceIds.has(device.id)
                  const canRestore = canRestoreDevice(device)
                  return (
                    <div
                      key={device.id}
                      data-testid={`removed-device-row-${device.id}`}
                      className="flex flex-wrap items-center gap-3 px-4 py-3"
                    >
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
                        {actionError?.deviceId === device.id && !deleteTarget && (
                          <p role="alert" className="mt-1 text-xs text-destructive">
                            {actionError.message}
                          </p>
                        )}
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {canRestore && (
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
                })}
              </>
            )}
          </SettingsCard>
        )}
        {!loading && !errorMessage && visible.length === 0 && removed.length === 0 && (
          <SettingsEmptyState
            icon={<Smartphone size={20} />}
            title={REMOTE_ACCESS_COPY['devices.empty.title']}
            description={REMOTE_ACCESS_COPY['devices.empty.body']}
          />
        )}
        {props.writesError && (
          <SettingsNotice tone="danger" role="alert">
            {props.writesError}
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

export { APPROVAL_SWITCH_ID, WRITES_SWITCH_ID }
