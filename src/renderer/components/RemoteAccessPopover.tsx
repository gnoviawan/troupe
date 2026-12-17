import { useState } from 'react'
import { Lock, Monitor, QrCode } from '@/components/icons'
import { effectiveHostWrites } from '@/components/settings/remote-access/effective-writes'
import { InlineLink, Lamp } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_ANCHORS,
  REMOTE_ACCESS_COPY,
  REMOTE_ACCESS_PAGE_ID
} from '@/components/settings/remote-access/remote-access-copy'
import {
  type StatusCardInput,
  type StatusCardState,
  statusCardLamp,
  statusCardState
} from '@/components/settings/remote-access/StatusCard'
import {
  openRemoteAccessSetup,
  type RemoteAccessPageIntent,
  requestRemoteAccessPageIntent
} from '@/components/settings/remote-access/setup-store'
import { useRemoteAccessSummary } from '@/components/settings/remote-access/use-remote-access-summary'
import { ToolStrip } from '@/components/shell/tool-strip/ToolStrip'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Switch } from '@/components/ui/switch'
import { useHostRemoteWrites, useSetHostRemoteWrites } from '@/hooks/use-host-remote-writes'
import { logFrontendError } from '@/lib/log-api'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

const WRITES_SWITCH_ID = 'remote-access-popover-writes'

/** Title and body of the popover's status line, the same words as the status card. */
function statusLine(
  state: StatusCardState,
  vars: { name: string; url: string; n: number; max: number }
): { title: string; body: string } {
  switch (state) {
    case 'not-set-up':
      return {
        title: REMOTE_ACCESS_COPY['status.notSetUp.title'],
        body: REMOTE_ACCESS_COPY['status.notSetUp.body']
      }
    case 'connecting':
      return {
        title: fillCopy('status.connecting.title', vars),
        body: REMOTE_ACCESS_COPY['status.connecting.body']
      }
    case 'online':
      return {
        title: fillCopy('status.online.title', vars),
        body: REMOTE_ACCESS_COPY['status.online.body']
      }
    case 'online-view-only':
      return {
        title: fillCopy('status.online.title', vars),
        body: REMOTE_ACCESS_COPY['status.onlineViewOnly.body']
      }
    case 'online-changes':
      return {
        title: fillCopy('status.online.title', vars),
        body: REMOTE_ACCESS_COPY['status.onlineChanges.body']
      }
    case 'online-web-only':
      return {
        title: fillCopy('status.online.title', vars),
        body: fillCopy('status.onlineWebOnly.body', vars)
      }
    case 'signed-out':
      return {
        title: fillCopy('status.signedOut.title', vars),
        body: REMOTE_ACCESS_COPY['status.signedOut.body']
      }
    case 'link-lost':
      return {
        title: fillCopy('status.linkLost.title', vars),
        body: REMOTE_ACCESS_COPY['status.linkLost.body']
      }
    case 'limit':
      return {
        title: fillCopy('status.limit.title', vars),
        body: fillCopy('status.limit.body', vars)
      }
    case 'admin-off':
      return {
        title: REMOTE_ACCESS_COPY['status.adminOff.title'],
        body: REMOTE_ACCESS_COPY['status.adminOff.body']
      }
  }
}

function log(message: string): void {
  void logFrontendError({ level: 'info', source: 'RemoteAccessPopover', message })
}

/**
 * The tool-strip Remote access popover (desktop, #2840 spec section 7): the
 * status line, the one share action, "Let my devices make changes", and the
 * way to the Remote access page. When remote access is off it starts the
 * guided setup flow. The web address form lives on the page only.
 */
export function RemoteAccessPopover(): React.JSX.Element {
  const [open, setOpen] = useState(false)
  const summary = useRemoteAccessSummary()
  const hostWrites = useHostRemoteWrites(open)
  const writesOn = effectiveHostWrites(summary.remotePolicy, hostWrites)
  const writes = useSetHostRemoteWrites()
  const loading = useTroupeConnectStore((s) => s.loading || s.linkingHost)

  const input: StatusCardInput = {
    adminOff: summary.adminOff,
    signedIn: summary.signedIn,
    linked: summary.linked,
    relayConnected: summary.relayConnected,
    linkLost: summary.linkLost,
    limitReached: summary.limit !== null,
    webUrl: summary.webUrl,
    hostWrites: writesOn
  }
  const state = statusCardState(input)
  const online = state.startsWith('online')
  const { title, body } = statusLine(state, {
    name: summary.name,
    url: summary.webUrl ?? '',
    n: summary.limit?.n ?? 0,
    max: summary.limit?.max ?? 0
  })
  const adminViewOnly = summary.remotePolicy === 'view-only'
  const showWrites = state !== 'not-set-up' && state !== 'admin-off'

  const openPage = (intent?: RemoteAccessPageIntent): void => {
    setOpen(false)
    log(`opens Remote access settings${intent ? ` (${intent.kind})` : ''}`)
    // The page opens Add a device or focuses the section once it mounts.
    if (intent) requestRemoteAccessPageIntent(intent)
    useSettingsModalStore.getState().openApp(REMOTE_ACCESS_PAGE_ID)
  }

  const startSetup = (): void => {
    setOpen(false)
    openRemoteAccessSetup('popover')
  }

  const openOnAnotherDevice = (): void => {
    setOpen(false)
    // Linked: the flow's last step shows the QR for app.usetroupe.dev/c/{hostId}.
    // A web address alone needs a paired device, which the page's Add a device sheet makes.
    if (summary.linked) openRemoteAccessSetup('popover', { startStep: 'open' })
    else openPage({ kind: 'add-device' })
  }

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (next) void useTroupeConnectStore.getState().initialize()
      }}
    >
      <PopoverTrigger asChild>
        <ToolStrip.Button
          label={REMOTE_ACCESS_COPY['page.title']}
          aria-label={REMOTE_ACCESS_COPY['page.title']}
          className="data-[state=open]:bg-foreground/[0.06] data-[state=open]:text-foreground"
          icon={<Monitor size={14} aria-hidden className={cn(online && 'text-connection')} />}
          badge={online ? <span className="sr-only">{title}</span> : undefined}
        />
      </PopoverTrigger>
      <PopoverContent
        side="left"
        align="end"
        className="w-80 p-3"
        data-testid="remote-access-popover"
        data-state-name={state}
      >
        <div className="flex flex-col gap-3">
          <div className="flex flex-col gap-0.5 px-1">
            <div className="flex items-center gap-2">
              <Lamp lamp={statusCardLamp(input)} />
              <span role="status" className="min-w-0 text-sm font-medium text-foreground">
                {title}
              </span>
              {summary.e2eeOnly && online && (
                <Lock
                  size={12}
                  aria-label={REMOTE_ACCESS_COPY['computers.lock']}
                  className="shrink-0 text-muted-foreground"
                />
              )}
            </div>
            <span className="text-xs text-muted-foreground">
              {body}
              {state === 'limit' && (
                <>
                  {' '}
                  <InlineLink
                    onClick={() =>
                      openPage({ kind: 'focus', anchor: REMOTE_ACCESS_ANCHORS.computers })
                    }
                  >
                    {REMOTE_ACCESS_COPY['status.limit.link']}
                  </InlineLink>
                </>
              )}
            </span>
          </div>

          {state === 'not-set-up' && (
            <Button type="button" size="sm" className="w-full" onClick={startSetup}>
              {REMOTE_ACCESS_COPY['status.notSetUp.action']}
            </Button>
          )}
          {state === 'signed-out' && (
            <Button
              type="button"
              size="sm"
              className="w-full"
              disabled={loading}
              onClick={startSetup}
            >
              {REMOTE_ACCESS_COPY['status.signedOut.action']}
            </Button>
          )}
          {state === 'link-lost' && (
            <Button
              type="button"
              size="sm"
              className="w-full"
              disabled={loading}
              onClick={() => {
                log('Link again')
                void useTroupeConnectStore.getState().linkCurrentHost({ displayName: summary.name })
              }}
            >
              {REMOTE_ACCESS_COPY['status.linkLost.action']}
            </Button>
          )}
          {online && (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              className="w-full"
              onClick={openOnAnotherDevice}
            >
              <QrCode size={12} aria-hidden="true" />
              {REMOTE_ACCESS_COPY['status.openOnAnotherDevice']}
            </Button>
          )}

          {showWrites && (
            <div className="flex items-center justify-between gap-3 px-1">
              <label htmlFor={WRITES_SWITCH_ID} className="min-w-0 flex-1">
                <span className="block text-sm text-foreground">
                  {REMOTE_ACCESS_COPY['devices.writes']}
                </span>
                <span className="mt-0.5 block text-xs text-muted-foreground">
                  {adminViewOnly
                    ? REMOTE_ACCESS_COPY['devices.writes.adminViewOnly']
                    : (writes.error ?? REMOTE_ACCESS_COPY['popover.writes.description'])}
                </span>
              </label>
              <Switch
                id={WRITES_SWITCH_ID}
                checked={writesOn === true}
                disabled={
                  summary.remotePolicy !== 'unrestricted' ||
                  hostWrites === null ||
                  writes.saving ||
                  Boolean(writes.unavailableReason)
                }
                onCheckedChange={(allow) => {
                  log(`Let my devices make changes -> ${allow}`)
                  void writes.setAllowWrites(allow)
                }}
              />
            </div>
          )}

          <div className="border-t-[0.5px] border-border pt-2">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="w-full"
              onClick={() => openPage()}
            >
              {REMOTE_ACCESS_COPY['popover.settings']}
            </Button>
          </div>
        </div>
      </PopoverContent>
    </Popover>
  )
}
