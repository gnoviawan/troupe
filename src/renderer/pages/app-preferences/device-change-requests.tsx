import type { DevicePublic } from '@shared/types/generated/protocol'
import { useState } from 'react'
import { AlertTriangle, Smartphone } from '@/components/icons'
import { SettingsCard } from '@/components/settings/SettingsGroup'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  DEVICE_TRUST_COPY,
  formatChangesCodeLabel,
  formatChangesRequestTitle
} from '@/hooks/use-device-trust'
import { formatApprovalCode } from '@/lib/device-changes-request'

export interface DeviceChangeRequestsProps {
  /** Devices whose `changesRequested` is set; the card renders nothing when empty. */
  devices: readonly DevicePublic[]
  /** Six-digit codes received through `device.paired`. */
  liveCodes: Record<string, string>
  busyDeviceIds: ReadonlySet<string>
  actionError: { deviceId: string; message: string } | null
  /** Approve with the code the owner checked on the device. */
  onApprove: (deviceId: string, code: string) => Promise<boolean>
  /** Decline: the device stays view only. */
  onDeny: (deviceId: string) => void
}

/**
 * Row B of the device list: approved view-only devices that signed in
 * through Troupe Connect and want to make changes. The owner checks the code
 * the device shows, then Approve (full control) or Deny (stays view only).
 */
export function DeviceChangeRequests({
  devices,
  liveCodes,
  busyDeviceIds,
  actionError,
  onApprove,
  onDeny
}: DeviceChangeRequestsProps): React.JSX.Element | null {
  const [manualCodes, setManualCodes] = useState<Record<string, string>>({})
  if (devices.length === 0) return null

  return (
    <SettingsCard>
      <ul className="divide-y divide-border" aria-label="Devices that want to make changes">
        {devices.map((device) => {
          const liveCode = liveCodes[device.id] ?? null
          const manualCode = manualCodes[device.id] ?? ''
          const code = (liveCode ?? manualCode).trim()
          const busy = busyDeviceIds.has(device.id)
          const rowError = actionError?.deviceId === device.id ? actionError.message : null
          return (
            <li
              key={device.id}
              data-testid={`change-request-${device.id}`}
              className="flex flex-col gap-2.5 bg-warning/[0.07] px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-4"
            >
              <div className="flex min-w-0 flex-1 items-start gap-3">
                <span
                  aria-hidden="true"
                  className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-md border border-border text-muted-foreground"
                >
                  <Smartphone size={14} />
                </span>
                <div className="min-w-0 space-y-1">
                  <p className="flex items-center gap-1.5 text-xs font-medium leading-4 text-foreground">
                    <AlertTriangle size={12} aria-hidden="true" className="shrink-0 text-warning" />
                    <span className="truncate">{formatChangesRequestTitle(device.name)}</span>
                  </p>
                  {liveCode ? (
                    <p className="text-xs leading-4 text-muted-foreground">
                      Check that {device.name} shows{' '}
                      <span
                        data-testid={`change-request-code-${device.id}`}
                        className="font-mono text-sm font-semibold tracking-wider tabular-nums text-foreground"
                      >
                        {formatApprovalCode(liveCode)}
                      </span>
                      .
                    </p>
                  ) : (
                    <Input
                      type="text"
                      inputMode="numeric"
                      value={manualCode}
                      onChange={(event) => {
                        const digits = event.target.value.replace(/\D/g, '').slice(0, 6)
                        setManualCodes((prev) => ({ ...prev, [device.id]: digits }))
                      }}
                      aria-label={formatChangesCodeLabel(device.name)}
                      placeholder={DEVICE_TRUST_COPY.changesCodePlaceholder}
                      disabled={busy}
                      className="h-7 w-32 font-mono text-xs tabular-nums"
                    />
                  )}
                  {rowError ? (
                    <p role="alert" className="text-xs text-destructive">
                      {rowError}
                    </p>
                  ) : null}
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                <Button
                  type="button"
                  size="xs"
                  variant="secondary"
                  disabled={busy || code.length !== 6}
                  onClick={() => {
                    void onApprove(device.id, code).then((ok) => {
                      if (!ok) return
                      setManualCodes((prev) => {
                        if (!(device.id in prev)) return prev
                        const next = { ...prev }
                        delete next[device.id]
                        return next
                      })
                    })
                  }}
                >
                  {DEVICE_TRUST_COPY.changesApprove}
                </Button>
                <Button
                  type="button"
                  size="xs"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => onDeny(device.id)}
                >
                  {DEVICE_TRUST_COPY.changesDeny}
                </Button>
              </div>
            </li>
          )
        })}
      </ul>
    </SettingsCard>
  )
}
