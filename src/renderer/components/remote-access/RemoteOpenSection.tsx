import { type DisplayHost, HostRenameForm } from '@/components/HostSwitcherRow'
import { Plus } from '@/components/icons'
import { RowMenu } from '@/components/settings/RowMenu'
import { Lamp } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { DropdownMenuItem } from '@/components/ui/dropdown-menu'
import type { HostRename } from '@/components/use-saved-host-actions'
import { openRowNote } from './remote-popover-model'

/** What a saved computer's `…` menu does. */
export type HostRowAction = 'rename' | 'archive' | 'remove'

export interface RemoteOpenSectionProps {
  /** Every computer, this window's first; empty while there is nothing to open. */
  hosts: readonly DisplayHost[]
  /** Archived saved computers, after the others. */
  archived: readonly DisplayHost[]
  activeId: string
  openingHostId: string | null
  actionError: string | null
  rename: HostRename
  now?: number
  onOpen: (host: DisplayHost) => void
  onRowAction: (host: DisplayHost, action: HostRowAction) => void
  onAddComputer: () => void
}

/** One computer: its lamp, name and note; a saved one opens and has Rename, Archive and Remove. */
function OpenRow({
  host,
  ...props
}: RemoteOpenSectionProps & { host: DisplayHost }): React.JSX.Element {
  if (props.rename.id === host.id) {
    return (
      <li data-host-id={host.id} className="rounded-lg bg-foreground/[0.06] p-2">
        <HostRenameForm
          hostName={host.displayName}
          value={props.rename.value}
          error={props.rename.error}
          onValueChange={props.rename.setValue}
          onSave={(event) => void props.rename.save(event, host.id)}
          onCancel={props.rename.cancel}
        />
      </li>
    )
  }
  const thisWindow = host.id === props.activeId
  const { lamp, note } = openRowNote(host.status, thisWindow, host.lastSeenAt, props.now)
  const content = (
    <>
      <Lamp lamp={lamp} />
      <span className="min-w-0 truncate text-sm text-foreground">{host.displayName}</span>
      {note && <span className="ml-auto shrink-0 pl-3 text-xs text-muted-foreground">{note}</span>}
    </>
  )
  return (
    <li data-host-id={host.id} className="flex items-center gap-1">
      {thisWindow ? (
        <div className="flex h-10 min-w-0 flex-1 items-center gap-2 px-2">{content}</div>
      ) : (
        <button
          type="button"
          disabled={props.openingHostId === host.id}
          onClick={() => props.onOpen(host)}
          className="flex h-10 min-w-0 flex-1 items-center gap-2 rounded-lg px-2 text-left transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none disabled:opacity-50 pointer-coarse:h-11"
        >
          {content}
        </button>
      )}
      {!thisWindow && !host.isLocal && (
        <RowMenu label={fillCopy('home.menu.more', { name: host.displayName })}>
          <DropdownMenuItem onSelect={() => props.onRowAction(host, 'rename')}>
            {REMOTE_ACCESS_COPY['devices.menu.rename']}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => props.onRowAction(host, 'archive')}>
            {host.archived ? 'Unarchive' : 'Archive'}
          </DropdownMenuItem>
          <DropdownMenuItem
            className="text-destructive focus:text-destructive"
            onSelect={() => props.onRowAction(host, 'remove')}
          >
            {REMOTE_ACCESS_COPY['devices.menu.remove']}
          </DropdownMenuItem>
        </RowMenu>
      )}
    </li>
  )
}

/**
 * The popover's Open another computer section: your computers with this
 * window marked and why an offline one is offline, the archived ones under
 * their heading, then Add a computer. A saved computer's `…` menu renames it
 * in place, archives or unarchives it, and removes it after asking. Before
 * sign-in, with nothing else to open, one line says how they appear.
 */
export function RemoteOpenSection(props: RemoteOpenSectionProps): React.JSX.Element {
  return (
    <section
      aria-label={REMOTE_ACCESS_COPY['popover.open.heading']}
      className="flex flex-col gap-1 border-t-[0.5px] border-border px-4 pt-3 pb-2"
    >
      <h3 className="pb-1 text-xs font-medium text-muted-foreground">
        {REMOTE_ACCESS_COPY['popover.open.heading']}
      </h3>
      {props.hosts.length === 0 ? (
        <p className="pb-2 text-sm leading-5 text-muted-foreground">
          {REMOTE_ACCESS_COPY['popover.open.signedOut']}
        </p>
      ) : (
        <>
          {props.actionError && (
            <p
              role="alert"
              className="rounded-md border border-destructive/30 bg-destructive/10 px-2 py-1.5 text-xs text-destructive"
            >
              {props.actionError}
            </p>
          )}
          <ul aria-label={REMOTE_ACCESS_COPY['popover.open.heading']} className="flex flex-col">
            {props.hosts.map((host) => (
              <OpenRow key={host.id} {...props} host={host} />
            ))}
          </ul>
          {props.archived.length > 0 && (
            <>
              <div className="px-2 pt-2 pb-1 text-xs font-medium text-muted-foreground">
                Archived (local only)
              </div>
              <ul aria-label="Archived hosts" className="flex flex-col">
                {props.archived.map((host) => (
                  <OpenRow key={host.id} {...props} host={host} />
                ))}
              </ul>
            </>
          )}
          <button
            type="button"
            onClick={props.onAddComputer}
            className="flex h-10 w-full items-center gap-2 rounded-lg px-2 text-sm text-foreground transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none pointer-coarse:h-11"
          >
            <Plus size={14} aria-hidden className="text-muted-foreground" />
            {REMOTE_ACCESS_COPY['popover.addComputer']}
          </button>
        </>
      )}
    </section>
  )
}
