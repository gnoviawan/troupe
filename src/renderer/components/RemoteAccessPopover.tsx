import type { RemoteAccessLamp } from '@shared/remote-access/status'
import { forwardRef, useState } from 'react'
import type { DisplayHost } from '@/components/HostSwitcherRow'
import { AddComputerDialog } from '@/components/remote-access/AddComputerDialog'
import { type HostRowAction, RemoteOpenSection } from '@/components/remote-access/RemoteOpenSection'
import { RemoteShareSection } from '@/components/remote-access/RemoteShareSection'
import {
  joinRequests,
  remoteButton,
  remoteLink,
  type ShareAction,
  shareLine,
  shareState
} from '@/components/remote-access/remote-popover-model'
import {
  fillCopy,
  REMOTE_ACCESS_ANCHORS,
  REMOTE_ACCESS_COPY,
  REMOTE_ACCESS_PAGE_ID
} from '@/components/settings/remote-access/remote-access-copy'
import { statusCardState } from '@/components/settings/remote-access/StatusCard'
import {
  openRemoteAccessSetup,
  type RemoteAccessPageIntent,
  requestRemoteAccessPageIntent
} from '@/components/settings/remote-access/setup-store'
import { useRemoteAccessSummary } from '@/components/settings/remote-access/use-remote-access-summary'
import { RailHoverTooltipContent } from '@/components/shell/rail/rail-hover-panel'
import { Button } from '@/components/ui/button'
import { CountBadge } from '@/components/ui/count-badge'
import { QUIET_ICON_BUTTON_CLASS } from '@/components/ui/panel-styles'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Spinner } from '@/components/ui/spinner'
import { Tooltip, TooltipTrigger } from '@/components/ui/tooltip'
import { useHostPicker } from '@/components/use-host-picker'
import { useSavedHostActions } from '@/components/use-saved-host-actions'
import { useDeviceList } from '@/hooks/use-device-trust'
import { logFrontendError } from '@/lib/log-api'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { useShownConnectionStore } from '@/stores/connection-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

/** The strip button's tooltip gap (`ToolStrip.Button`). */
const TOOL_STRIP_TOOLTIP_OFFSET = 10

function log(message: string): void {
  void logFrontendError({ level: 'info', source: 'RemoteAccessPopover', message })
}

const DOT_CLASS: Record<Exclude<RemoteAccessLamp, 'spinner' | 'none'>, string> = {
  connection: 'bg-connection',
  muted: 'bg-muted-foreground/50',
  warning: 'bg-warning'
}

/** The button's 8px status dot; a spinner while connecting. */
function ButtonDot({ lamp }: { lamp: RemoteAccessLamp }): React.JSX.Element {
  if (lamp === 'spinner') return <Spinner size={8} decorative className="text-muted-foreground" />
  return (
    <span
      aria-hidden="true"
      data-lamp={lamp}
      className={cn(
        'size-2 shrink-0 rounded-full',
        lamp === 'none' ? DOT_CLASS.muted : DOT_CLASS[lamp]
      )}
    />
  )
}

interface RemoteButtonProps extends React.ComponentPropsWithoutRef<'button'> {
  lamp: RemoteAccessLamp
  label: string
  asking: number
}

/**
 * The tool strip's labelled Remote button: the status dot over "Remote".
 * Devices asking to join add their count; the button's name and tooltip
 * read "Remote · 1 asking". It replaces Switch host, Show server QR code and
 * the connection dot. As wide as the strip, so the 12px label fits.
 */
const RemoteButton = forwardRef<HTMLButtonElement, RemoteButtonProps>(function RemoteButton(
  { lamp, label, asking, className, ...props },
  ref
) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          ref={ref}
          type="button"
          aria-label={label}
          data-testid="remote-button"
          data-lamp={lamp}
          className={cn(
            QUIET_ICON_BUTTON_CLASS,
            'relative w-11 shrink-0 flex-col gap-1 rounded-lg py-1.5 data-[state=open]:bg-foreground/[0.06] data-[state=open]:text-foreground',
            className
          )}
          {...props}
        >
          <ButtonDot lamp={lamp} />
          <span aria-hidden="true" className="text-2xs leading-4">
            {REMOTE_ACCESS_COPY['remote.button']}
          </span>
          {asking > 0 && (
            <CountBadge
              count={asking}
              max={9}
              data-testid="remote-button-asking"
              className="absolute -top-[3px] -right-1 h-4 min-w-4 text-4xs"
            />
          )}
        </button>
      </TooltipTrigger>
      <RailHoverTooltipContent label={label} side="left" sideOffset={TOOL_STRIP_TOOLTIP_OFFSET} />
    </Tooltip>
  )
})

/**
 * Remote (build contract 2026-12-18, slice A): one button for both
 * directions. Share this computer says its one status line and action, lets a
 * device that asks in (Allow, full control · View only · Deny) and connects a
 * device; Open another computer lists your computers, renames, archives and
 * removes the saved ones, and adds one. The Rune twin is
 * `remote_access_popover_view.rs`.
 */
export function RemoteAccessPopover(): React.JSX.Element {
  const [open, setOpen] = useState(false)
  const [addOpen, setAddOpen] = useState(false)
  const summary = useRemoteAccessSummary()
  const busy = useTroupeConnectStore((s) => s.loading || s.linkingHost)
  const control = useShownConnectionStore((s) => s.controlChannel)
  const terminal = useShownConnectionStore((s) => s.terminalChannel)
  const picker = useHostPicker(open)
  const hostActions = useSavedHostActions(open, picker)
  const devices = useDeviceList({
    enabled: summary.isDesktop || summary.admitsWrites,
    remotePolicy: summary.remotePolicy
  })

  // The desktop app talks to its own computer over IPC: always live.
  const link = summary.isDesktop ? 'live' : remoteLink(control, terminal)
  const card = statusCardState({
    adminOff: summary.adminOff,
    signedIn: summary.signedIn,
    linked: summary.linked,
    relayConnected: summary.relayConnected,
    linkLost: summary.linkLost,
    limitReached: summary.limit !== null,
    webUrl: summary.webUrl,
    hostWrites: null
  })
  const share = shareState(card, link)
  const requests = joinRequests(devices.devices, devices.pendingApprovalCodes)
  const button = remoteButton(share, requests.length)
  const line = shareLine(share, {
    name: summary.name,
    windowName: picker.activeHostLabel,
    webUrl: summary.linked ? null : summary.webUrl,
    limit: summary.limit
  })
  const others = picker.visibleHosts.filter((host) => host.id !== picker.activeId)
  const saved = others.length > 0 || picker.archivedHosts.length > 0
  const listed = summary.signedIn || saved ? picker.visibleHosts : []

  const openPage = (intent?: RemoteAccessPageIntent): void => {
    setOpen(false)
    log(`opens Remote access settings${intent ? ` (${intent.kind})` : ''}`)
    // The page opens Add a device or focuses the section once it mounts.
    if (intent) requestRemoteAccessPageIntent(intent)
    useSettingsModalStore.getState().openApp(REMOTE_ACCESS_PAGE_ID)
  }

  const onRowAction = (host: DisplayHost, action: HostRowAction): void => {
    switch (action) {
      case 'rename':
        log('renames a computer')
        hostActions.startRename(host)
        return
      case 'archive':
        log(host.archived ? 'unarchives a computer' : 'archives a computer')
        void hostActions.toggleArchive(host.id, host.archived)
        return
      case 'remove': {
        const record = picker.hosts.find((entry) => entry.id === host.id)
        if (!record) return
        // The confirm asks over the window, as Add a computer's sheet does.
        setOpen(false)
        log('asks to remove a computer')
        hostActions.requestRemove(record)
        return
      }
    }
  }

  const onAction = (action: ShareAction): void => {
    switch (action) {
      case 'set-up':
      case 'sign-in':
        setOpen(false)
        log(action === 'set-up' ? 'Set up' : 'Sign in again')
        openRemoteAccessSetup('popover')
        return
      case 'link-again':
        log('Link again')
        void useTroupeConnectStore.getState().linkCurrentHost({ displayName: summary.name })
        return
      case 'limit':
        openPage({ kind: 'focus', anchor: REMOTE_ACCESS_ANCHORS.computers })
        return
    }
  }

  return (
    <>
      <Popover
        open={open}
        onOpenChange={(next) => {
          setOpen(next)
          if (next) {
            log('opened')
            void useTroupeConnectStore.getState().initialize()
          }
        }}
      >
        <PopoverTrigger asChild>
          <RemoteButton lamp={button.lamp} label={button.label} asking={requests.length} />
        </PopoverTrigger>
        <PopoverContent
          side="left"
          align="end"
          className="w-96 max-h-[var(--radix-popover-content-available-height)] overflow-y-auto p-0"
          data-testid="remote-popover"
          data-share={share}
          aria-label={REMOTE_ACCESS_COPY['popover.title']}
          onEscapeKeyDown={(event) => {
            // Escape in a rename cancels it and keeps the list open.
            if (!hostActions.rename.id) return
            event.preventDefault()
            hostActions.rename.cancel()
          }}
        >
          <header className="flex items-center justify-between gap-3 border-b-[0.5px] border-border px-4 py-3">
            <h2 className="text-sm font-semibold text-foreground">
              {REMOTE_ACCESS_COPY['popover.title']}
            </h2>
            {summary.login && (
              <span className="truncate text-xs text-muted-foreground">
                {fillCopy('account.login', { login: summary.login })}
              </span>
            )}
          </header>
          <RemoteShareSection
            line={line}
            share={
              summary.isDesktop && share === 'shared' && summary.linked
                ? {
                    on: true,
                    disabled: busy,
                    onChange: (on) => {
                      log(`Share this computer -> ${on}`)
                      const connect = useTroupeConnectStore.getState()
                      if (on) void connect.linkCurrentHost({ displayName: summary.name })
                      else void connect.unlinkCurrentHost()
                    }
                  }
                : null
            }
            requests={requests}
            busyDeviceIds={devices.busyDeviceIds}
            requestError={devices.actionError}
            fullControlAllowed={summary.remotePolicy !== 'view-only'}
            actionDisabled={busy && line.action?.kind !== 'set-up'}
            showConnectDevice={share === 'shared'}
            onAction={onAction}
            onAllow={(deviceId, access) => {
              log(`allows a device (${access})`)
              void devices.allowDevice(deviceId, access)
            }}
            onDeny={(deviceId) => {
              log('denies a device')
              void devices.reject(deviceId)
            }}
            onConnectDevice={() => openPage({ kind: 'add-device' })}
          />
          <RemoteOpenSection
            hosts={listed}
            archived={picker.archivedHosts}
            activeId={picker.activeId}
            openingHostId={picker.openingDesktopHostId}
            actionError={picker.actionError}
            rename={hostActions.rename}
            onRowAction={onRowAction}
            onOpen={(host) => {
              log('opens another computer')
              void picker.selectHost(host, { close: () => setOpen(false) })
            }}
            onAddComputer={() => {
              setOpen(false)
              log('opens Add a computer')
              setAddOpen(true)
            }}
          />
          <div className="border-t-[0.5px] border-border px-2 py-1.5">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="w-full justify-start"
              onClick={() => openPage()}
            >
              {REMOTE_ACCESS_COPY['popover.settings']}
            </Button>
          </div>
        </PopoverContent>
      </Popover>

      <AddComputerDialog open={addOpen} onOpenChange={setAddOpen} />
      {hostActions.removeConfirm}
    </>
  )
}
