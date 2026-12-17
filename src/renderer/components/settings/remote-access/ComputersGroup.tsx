import {
  remoteAccessStatus,
  remoteAccessStatusLamp,
  remoteAccessStatusWord
} from '@shared/remote-access/status'
import { useState } from 'react'
import { Lock, Monitor, Server } from '@/components/icons'
import { RowMenu } from '@/components/settings/RowMenu'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { Button } from '@/components/ui/button'
import { DropdownMenuItem } from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { formatDeviceLastSeen } from '@/hooks/use-device-trust'
import type { FleetHostRecord, PendingHeadlessHostRequest } from '@/lib/troupe-connect/client'
import { CopyWithCode, Lamp, Tag } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

/** This computer first and once, then online A–Z, then offline A–Z (spec section 2.3, Section 5). */
export function orderComputers(
  hosts: readonly FleetHostRecord[],
  thisHostId: string | null
): FleetHostRecord[] {
  const byName = (a: FleetHostRecord, b: FleetHostRecord): number =>
    a.displayName.localeCompare(b.displayName, undefined, { sensitivity: 'base' })
  const self = hosts.find((h) => h.hostId === thisHostId)
  const others = hosts.filter((h) => h.hostId !== thisHostId)
  return [
    ...(self ? [self] : []),
    ...others.filter((h) => h.online).sort(byName),
    ...others.filter((h) => !h.online).sort(byName)
  ]
}

export interface ComputersGroupProps {
  hosts: readonly FleetHostRecord[]
  pendingRequests: readonly PendingHeadlessHostRequest[]
  thisHostId: string | null
  /** This computer's one name, which wins over a stale fleet record. */
  thisName: string
  login: string
  max: number
  onOpen: (hostId: string) => void
  onDisconnect: (hostId: string) => void
  onApproveRequest: (requestId: string, code: string) => void
}

/** Section 5 of Remote access: every computer on the account. */
export function ComputersGroup(props: ComputersGroupProps): React.JSX.Element {
  const [codes, setCodes] = useState<Record<string, string>>({})
  const ordered = orderComputers(props.hosts, props.thisHostId)
  const onlyThis = ordered.every((h) => h.hostId === props.thisHostId)

  return (
    <SettingsGroup
      layout="stacked"
      title={REMOTE_ACCESS_COPY['computers.title']}
      meta={fillCopy('computers.meta', { n: props.hosts.length, max: props.max })}
    >
      <SettingsCard id={REMOTE_ACCESS_ANCHORS.computers}>
        {props.pendingRequests.map((req) => {
          const code = codes[req.requestId] ?? ''
          return (
            <div
              key={req.requestId}
              className="flex flex-wrap items-center gap-3 bg-warning/10 px-4 py-3"
            >
              <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-foreground/[0.05] text-muted-foreground">
                <Server size={14} aria-hidden="true" />
              </span>
              <div className="min-w-0 flex-1">
                <p className="text-xs font-medium leading-4 text-foreground">
                  {fillCopy('computers.join.title', { server: req.displayName })}
                </p>
                <p className="mt-0.5 text-xs leading-4 text-muted-foreground">
                  {REMOTE_ACCESS_COPY['computers.join.body']}
                </p>
              </div>
              <Input
                value={code}
                inputMode="numeric"
                maxLength={6}
                placeholder="6-digit code"
                aria-label={`Verification code for ${req.displayName}`}
                onChange={(e) =>
                  setCodes((prev) => ({
                    ...prev,
                    [req.requestId]: e.target.value.replace(/\D/g, '').slice(0, 6)
                  }))
                }
                className="h-7 w-28 font-mono text-xs"
              />
              <Button
                type="button"
                variant="secondary"
                size="xs"
                disabled={code.length !== 6}
                onClick={() => props.onApproveRequest(req.requestId, code)}
              >
                {REMOTE_ACCESS_COPY['computers.join.approve']}
              </Button>
            </div>
          )
        })}
        {ordered.map((host) => {
          const isThis = host.hostId === props.thisHostId
          const status = remoteAccessStatus({
            isThisComputer: false,
            adminOff: false,
            linked: true,
            online: host.online,
            directRoute: false,
            needsYou: false,
            linkLost: false
          })
          const details = [
            remoteAccessStatusWord(status),
            !host.online && host.lastSeenAtMs > 0
              ? fillCopy('devices.lastSeen', { rel: formatDeviceLastSeen(host.lastSeenAtMs) })
              : null,
            host.online && host.repos.length > 0
              ? `${host.repos.length} ${host.repos.length === 1 ? 'project' : 'projects'}`
              : null
          ].filter(Boolean)
          return (
            <div
              key={host.hostId}
              data-testid={`computer-row-${host.hostId}`}
              className="flex flex-wrap items-center gap-3 px-4 py-3"
            >
              <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-foreground/[0.05] text-muted-foreground">
                <Monitor size={14} aria-hidden="true" />
              </span>
              <div className="min-w-0 flex-1">
                <p className="flex flex-wrap items-center gap-2 text-xs font-medium leading-4 text-foreground">
                  <span className="truncate">{isThis ? props.thisName : host.displayName}</span>
                  {isThis && <Tag>{REMOTE_ACCESS_COPY['thisComputer.tag']}</Tag>}
                  {host.e2eeOnly && (
                    <span title={REMOTE_ACCESS_COPY['computers.lock']} className="inline-flex">
                      <Lock
                        size={11}
                        aria-label={REMOTE_ACCESS_COPY['computers.lock']}
                        className="text-muted-foreground"
                      />
                    </span>
                  )}
                </p>
                <p className="mt-0.5 flex items-center gap-1.5 text-xs leading-4 text-muted-foreground">
                  <Lamp lamp={remoteAccessStatusLamp(status)} />
                  {details.join(' · ')}
                </p>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                {!isThis && host.online && (
                  <Button
                    type="button"
                    variant="secondary"
                    size="xs"
                    onClick={() => props.onOpen(host.hostId)}
                  >
                    {REMOTE_ACCESS_COPY['computers.open']}
                  </Button>
                )}
                <RowMenu label={`More for ${isThis ? props.thisName : host.displayName}`}>
                  <DropdownMenuItem
                    className="text-destructive focus:text-destructive"
                    onSelect={() => props.onDisconnect(host.hostId)}
                  >
                    {REMOTE_ACCESS_COPY['computers.disconnect']}
                  </DropdownMenuItem>
                </RowMenu>
              </div>
            </div>
          )
        })}
        {onlyThis && (
          <p className="px-4 py-3 text-xs leading-relaxed text-muted-foreground">
            <CopyWithCode text={fillCopy('computers.empty', { login: props.login })} />
          </p>
        )}
      </SettingsCard>
    </SettingsGroup>
  )
}
