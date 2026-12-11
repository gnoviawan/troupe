import type { TroupeMcpActivity, TroupeMcpClient } from '@shared/types/troupe-mcp.types'
import { useState } from 'react'
import { ChevronDown, ChevronUp } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { clientInitials, clientWhere, clockTime, toolLabel } from './troupe-mcp-copy'

interface ClientRowProps {
  client: TroupeMcpClient
  activity: TroupeMcpActivity[]
  canChange: boolean
  onForget: (clientId: string) => void
}

function ClientRow({ client, activity, canChange, onForget }: ClientRowProps): React.JSX.Element {
  const [open, setOpen] = useState(false)
  const calls = activity.filter((entry) => entry.clientId === client.id).slice(0, 6)
  const detailsId = `troupe-mcp-client-${client.id}`
  return (
    <div className="flex flex-col gap-3 px-4 py-3">
      <div className="flex items-center gap-3">
        <span
          aria-hidden="true"
          className="flex size-8 shrink-0 items-center justify-center rounded-md bg-muted font-mono text-xs text-secondary-foreground"
        >
          {clientInitials(client.name)}
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-baseline gap-2">
            <span className="truncate text-sm text-foreground">{client.name}</span>
            {client.version && (
              <span className="font-mono text-xs text-muted-foreground">{client.version}</span>
            )}
          </span>
          <span className="truncate text-xs text-muted-foreground">{clientWhere(client)}</span>
        </div>
        <span className="flex shrink-0 items-center gap-1.5 text-xs text-secondary-foreground">
          <span
            aria-hidden="true"
            className={cn(
              'size-1.5 rounded-full',
              client.active ? 'bg-success' : 'bg-muted-foreground'
            )}
          />
          {client.active ? 'Active' : 'Idle'}
        </span>
        <span className="w-16 shrink-0 text-right text-xs tabular-nums text-muted-foreground">
          {client.toolCalls === 1 ? '1 call' : `${client.toolCalls} calls`}
        </span>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-expanded={open}
          aria-controls={open ? detailsId : undefined}
          aria-label={open ? `Hide ${client.name} activity` : `Show ${client.name} activity`}
          onClick={() => setOpen((value) => !value)}
        >
          {open ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
        </Button>
      </div>
      {open && (
        <div id={detailsId} className="flex flex-col gap-2 pl-11">
          <span className="text-xs text-muted-foreground">Recent activity</span>
          {calls.length === 0 ? (
            <span className="text-xs text-muted-foreground">No tool calls yet.</span>
          ) : (
            <ul className="flex flex-col gap-1">
              {calls.map((entry, index) => (
                <li
                  key={`${entry.atMs}-${entry.tool}-${index}`}
                  className="grid grid-cols-[5rem_minmax(0,9rem)_minmax(0,1fr)_auto] items-baseline gap-3 text-xs"
                >
                  <span className="whitespace-nowrap font-mono tabular-nums text-muted-foreground">
                    {clockTime(entry.atMs)}
                  </span>
                  <span className="truncate text-foreground">{toolLabel(entry.tool)}</span>
                  <span className="truncate font-mono text-muted-foreground">
                    {entry.threadId ?? ''}
                  </span>
                  <span className={entry.ok ? 'text-success' : 'text-warning'}>
                    {entry.ok ? 'Done' : 'Failed'}
                  </span>
                </li>
              ))}
            </ul>
          )}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs text-muted-foreground">
              Name reported by the app. Access comes from the token.
            </span>
            {canChange && (
              <Button variant="secondary" size="xs" onClick={() => onForget(client.id)}>
                Remove from list
              </Button>
            )}
          </div>
        </div>
      )}
    </div>
  )
}

interface TroupeMcpClientsProps {
  clients: TroupeMcpClient[]
  activity: TroupeMcpActivity[]
  enabled: boolean
  canChange: boolean
  onForget: (clientId: string) => void
}

/** The AI apps that used Troupe MCP since the host started, newest first. */
export function TroupeMcpClients({
  clients,
  activity,
  enabled,
  canChange,
  onForget
}: TroupeMcpClientsProps): React.JSX.Element {
  if (clients.length === 0) {
    return (
      <p className="px-4 py-3 text-xs leading-relaxed text-muted-foreground">
        {enabled
          ? 'No AI has connected yet. Paste the prompt below into one and it shows up here.'
          : 'Turn on Troupe MCP, then connect an AI. Every app that connects shows up here.'}
      </p>
    )
  }
  return (
    <>
      {clients.map((client) => (
        <ClientRow
          key={client.id}
          client={client}
          activity={activity}
          canChange={canChange}
          onForget={onForget}
        />
      ))}
    </>
  )
}
