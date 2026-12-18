import type { DisplayHost } from '@/components/HostSwitcherRow'
import { Plus } from '@/components/icons'
import { Lamp } from '@/components/settings/remote-access/parts'
import { REMOTE_ACCESS_COPY } from '@/components/settings/remote-access/remote-access-copy'
import { openRowNote } from './remote-popover-model'

export interface RemoteOpenSectionProps {
  /** Every computer, this window's first; empty while there is nothing to open. */
  hosts: readonly DisplayHost[]
  activeId: string
  openingHostId: string | null
  actionError: string | null
  now?: number
  onOpen: (host: DisplayHost) => void
  onAddComputer: () => void
}

/**
 * The popover's Open another computer section: your computers with this
 * window marked and why an offline one is offline, then Add a computer.
 * Before sign-in, with nothing else to open, one line says how they appear.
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
            {props.hosts.map((host) => {
              const thisWindow = host.id === props.activeId
              const { lamp, note } = openRowNote(
                host.status,
                thisWindow,
                host.lastSeenAt,
                props.now
              )
              const content = (
                <>
                  <Lamp lamp={lamp} />
                  <span className="min-w-0 truncate text-sm text-foreground">
                    {host.displayName}
                  </span>
                  {note && (
                    <span className="ml-auto shrink-0 pl-3 text-xs text-muted-foreground">
                      {note}
                    </span>
                  )}
                </>
              )
              return (
                <li key={host.id} data-host-id={host.id}>
                  {thisWindow ? (
                    <div className="flex h-10 items-center gap-2 px-2">{content}</div>
                  ) : (
                    <button
                      type="button"
                      disabled={props.openingHostId === host.id}
                      onClick={() => props.onOpen(host)}
                      className="flex h-10 w-full items-center gap-2 rounded-lg px-2 text-left transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none disabled:opacity-50 pointer-coarse:h-11"
                    >
                      {content}
                    </button>
                  )}
                </li>
              )
            })}
          </ul>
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
