import {
  type RemoteAccessStatus,
  remoteAccessStatus,
  remoteAccessStatusLamp,
  remoteAccessStatusWord
} from '@shared/remote-access/status'
import { useEffect, useRef, useState } from 'react'
import { Lock, Monitor, Plus, Server } from '@/components/icons'
import { AddComputerSteps } from '@/components/remote-access/AddComputerSteps'
import { RowMenu } from '@/components/settings/RowMenu'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle
} from '@/components/ui/dialog'
import { DropdownMenuItem } from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { formatDeviceLastSeen } from '@/hooks/use-device-trust'
import { logFrontendError } from '@/lib/log-api'
import type { FleetHostRecord, PendingHeadlessHostRequest } from '@/lib/troupe-connect/client'
import { Lamp, Tag } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

/** Online A–Z, then offline A–Z (spec section 2.3, Section 5). */
export function orderComputers(hosts: readonly FleetHostRecord[]): FleetHostRecord[] {
  const byName = (a: FleetHostRecord, b: FleetHostRecord): number =>
    a.displayName.localeCompare(b.displayName, undefined, { sensitivity: 'base' })
  return [
    ...hosts.filter((h) => h.online).sort(byName),
    ...hosts.filter((h) => !h.online).sort(byName)
  ]
}

/** " · {n} project(s)" for a computer with repositories. */
function projects(count: number): string {
  if (count === 0) return ''
  return count === 1 ? ' · 1 project' : ` · ${count} projects`
}

export interface ComputersGroupProps {
  /** The account's computers; empty while signed out. */
  hosts: readonly FleetHostRecord[]
  pendingRequests: readonly PendingHeadlessHostRequest[]
  signedIn: boolean
  thisHostId: string | null
  /** This computer's one name, which wins over a stale fleet record. */
  thisName: string
  /** This computer's status word. */
  thisStatus: RemoteAccessStatus
  thisE2eeOnly: boolean
  /** This computer is linked to the account (Disconnect is offered). */
  linked: boolean
  linking: boolean
  /** A rename is on its way to the host. */
  savingName: boolean
  max: number
  onRename: (name: string) => Promise<void>
  onOpen: (hostId: string) => void
  /** `null` disconnects this computer. */
  onDisconnect: (hostId: string | null) => void
  onApproveRequest: (requestId: string, code: string) => void
}

function ComputerTile({ server }: { server?: boolean }): React.JSX.Element {
  const Icon = server ? Server : Monitor
  return (
    <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-foreground/[0.05] text-muted-foreground">
      <Icon size={14} aria-hidden="true" />
    </span>
  )
}

function StatusLine(props: { status: RemoteAccessStatus; words: string }): React.JSX.Element {
  return (
    <p className="mt-0.5 flex items-center gap-1.5 text-xs leading-4 text-muted-foreground">
      <Lamp lamp={remoteAccessStatusLamp(props.status)} />
      {props.words}
    </p>
  )
}

function LockMark(): React.JSX.Element {
  return (
    <span title={REMOTE_ACCESS_COPY['computers.lock']} className="inline-flex">
      <Lock
        size={11}
        aria-label={REMOTE_ACCESS_COPY['computers.lock']}
        className="text-muted-foreground"
      />
    </span>
  )
}

/** This computer's name as an input with Save and Cancel; Enter saves, Escape cancels. */
function RenameForm(props: {
  name: string
  saving: boolean
  onSave: (name: string) => void
  onCancel: () => void
}): React.JSX.Element {
  const [draft, setDraft] = useState(props.name)
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    input.current?.focus()
    input.current?.select()
  }, [])
  const typed = draft.trim()
  const ready = typed.length > 0 && typed !== props.name
  return (
    <form
      className="flex min-w-0 flex-1 flex-wrap items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        if (ready) props.onSave(typed)
      }}
    >
      <Input
        ref={input}
        value={draft}
        maxLength={64}
        disabled={props.saving}
        aria-label={REMOTE_ACCESS_COPY['thisComputer.name']}
        onChange={(event) => setDraft(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== 'Escape') return
          event.preventDefault()
          event.stopPropagation()
          props.onCancel()
        }}
        className="h-7 w-56 max-w-full text-xs"
      />
      <Button type="submit" variant="secondary" size="xs" disabled={!ready || props.saving}>
        {REMOTE_ACCESS_COPY['thisComputer.save']}
      </Button>
      <Button type="button" variant="ghost" size="xs" onClick={props.onCancel}>
        {REMOTE_ACCESS_COPY['account.cancel']}
      </Button>
    </form>
  )
}

/**
 * Your computers (build contract 2026-12-18, mockup `Settings.dc.html`):
 * servers asking to join, this computer first and once (Rename and Disconnect
 * in its `…` menu), the account's other computers, and **+ Add a computer**,
 * which opens the shared steps in a dialog. The Rune twin is
 * `settings_remote_access_computers_view.rs`.
 */
export function ComputersGroup(props: ComputersGroupProps): React.JSX.Element {
  const [codes, setCodes] = useState<Record<string, string>>({})
  const [renaming, setRenaming] = useState(false)
  const [addOpen, setAddOpen] = useState(false)
  const addButton = useRef<HTMLButtonElement>(null)
  const thisRecord = props.hosts.find((h) => h.hostId === props.thisHostId)
  const others = orderComputers(props.hosts.filter((h) => h.hostId !== props.thisHostId))
  const left = Math.max(0, props.max - props.hosts.length)

  const rename = async (name: string): Promise<void> => {
    await props.onRename(name)
    setRenaming(false)
  }
  const showAdd = (open: boolean): void => {
    void logFrontendError({
      level: 'info',
      source: 'RemoteAccessSettings',
      message: open ? 'add a computer opened' : 'add a computer closed'
    })
    setAddOpen(open)
  }

  return (
    <SettingsGroup
      layout="stacked"
      title={REMOTE_ACCESS_COPY['computers.title']}
      meta={
        props.signedIn
          ? fillCopy('computers.meta', { n: props.hosts.length, max: props.max })
          : undefined
      }
    >
      <SettingsCard id={REMOTE_ACCESS_ANCHORS.computers}>
        {props.pendingRequests.map((req) => {
          const code = codes[req.requestId] ?? ''
          return (
            <div
              key={req.requestId}
              className="flex flex-wrap items-center gap-3 bg-warning/10 px-4 py-3"
            >
              <ComputerTile server />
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

        <div
          id={REMOTE_ACCESS_ANCHORS.name}
          data-testid="this-computer-row"
          className="flex scroll-mt-4 flex-wrap items-center gap-3 px-4 py-3"
        >
          <ComputerTile />
          {renaming ? (
            <RenameForm
              name={props.thisName}
              saving={props.savingName}
              onSave={(name) => void rename(name)}
              onCancel={() => setRenaming(false)}
            />
          ) : (
            <>
              <div className="min-w-0 flex-1">
                <p className="flex flex-wrap items-center gap-2 text-xs font-medium leading-4 text-foreground">
                  <span className="truncate">{props.thisName}</span>
                  <Tag>{REMOTE_ACCESS_COPY['thisComputer.tag']}</Tag>
                  {props.thisE2eeOnly && <LockMark />}
                </p>
                <StatusLine
                  status={props.thisStatus}
                  words={`${remoteAccessStatusWord(props.thisStatus)}${projects(thisRecord?.repos.length ?? 0)}`}
                />
              </div>
              <RowMenu label={fillCopy('home.menu.more', { name: props.thisName })}>
                <DropdownMenuItem onSelect={() => setRenaming(true)}>
                  {REMOTE_ACCESS_COPY['devices.menu.rename']}
                </DropdownMenuItem>
                {props.linked && (
                  <DropdownMenuItem
                    disabled={props.linking}
                    className="text-destructive focus:text-destructive"
                    onSelect={() => props.onDisconnect(null)}
                  >
                    {REMOTE_ACCESS_COPY['computers.disconnect']}
                  </DropdownMenuItem>
                )}
              </RowMenu>
            </>
          )}
        </div>

        {!props.signedIn && (
          <p className="px-4 py-2.5 text-xs leading-4 text-muted-foreground">
            {REMOTE_ACCESS_COPY['popover.open.signedOut']}
          </p>
        )}

        {others.map((host) => {
          const status = remoteAccessStatus({
            isThisComputer: false,
            adminOff: false,
            linked: true,
            online: host.online,
            directRoute: Boolean(host.managedHostname),
            needsYou: false,
            linkLost: false
          })
          const seen =
            host.lastSeenAtMs > 0
              ? fillCopy('devices.lastSeen', { rel: formatDeviceLastSeen(host.lastSeenAtMs) })
              : null
          const words = host.online
            ? `${remoteAccessStatusWord(status)}${projects(host.repos.length)}`
            : [remoteAccessStatusWord(status), REMOTE_ACCESS_COPY['popover.open.offline'], seen]
                .filter(Boolean)
                .join(' · ')
          return (
            <div
              key={host.hostId}
              data-testid={`computer-row-${host.hostId}`}
              className="flex flex-wrap items-center gap-3 px-4 py-3"
            >
              <ComputerTile
                server={!host.managedHostname && host.repos.length === 0 && !host.online}
              />
              <div className="min-w-0 flex-1">
                <p className="flex flex-wrap items-center gap-2 text-xs font-medium leading-4 text-foreground">
                  <span className="truncate">{host.displayName}</span>
                  {host.e2eeOnly && <LockMark />}
                </p>
                <StatusLine status={status} words={words} />
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                {host.online && (
                  <Button
                    type="button"
                    variant="secondary"
                    size="xs"
                    onClick={() => props.onOpen(host.hostId)}
                  >
                    {REMOTE_ACCESS_COPY['computers.open']}
                  </Button>
                )}
                <RowMenu label={fillCopy('home.menu.more', { name: host.displayName })}>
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

        <div className="px-2.5 py-2">
          <Button
            ref={addButton}
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => showAdd(true)}
          >
            <Plus size={12} aria-hidden="true" />
            {REMOTE_ACCESS_COPY['popover.addComputer']}
          </Button>
        </div>
      </SettingsCard>

      <Dialog open={addOpen} onOpenChange={showAdd}>
        <DialogContent
          className="max-w-lg [&>*]:min-w-0"
          onCloseAutoFocus={(event) => {
            // Closing puts focus back on + Add a computer, which opened it.
            event.preventDefault()
            addButton.current?.focus()
          }}
        >
          <DialogHeader>
            <DialogTitle>{REMOTE_ACCESS_COPY['addComputer.title']}</DialogTitle>
            <DialogDescription>
              {fillCopy('addComputer.body', { name: props.thisName })}
            </DialogDescription>
          </DialogHeader>
          {props.signedIn && (
            <p className="text-xs text-muted-foreground">
              {fillCopy('addComputer.spots', { left, max: props.max })}
            </p>
          )}
          <AddComputerSteps onLinkOpened={() => showAdd(false)} />
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={() => showAdd(false)}>
              {REMOTE_ACCESS_COPY['addComputer.close']}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </SettingsGroup>
  )
}
