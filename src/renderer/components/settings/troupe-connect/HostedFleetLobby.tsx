import { remoteAccessStatus, remoteAccessStatusLamp } from '@shared/remote-access/status'
import { type FormEvent, useEffect, useId, useState } from 'react'
import { Monitor, Plus, X } from '@/components/icons'
import { AddComputerSteps } from '@/components/remote-access/AddComputerSteps'
import { RowMenu } from '@/components/settings/RowMenu'
import { orderComputers } from '@/components/settings/remote-access/ComputersGroup'
import { InlineLink, Lamp } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger
} from '@/components/ui/dropdown-menu'
import { Label } from '@/components/ui/label'
import { PANEL_FIELD_CLASS } from '@/components/ui/panel-styles'
import { Spinner } from '@/components/ui/spinner'
import { WebTokenGateScreen } from '@/components/WebTokenGateScreen'
import { formatDeviceLastSeen } from '@/hooks/use-device-trust'
import { switchHost } from '@/lib/host-context'
import { logFrontendError } from '@/lib/log-api'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { isFleetLoading, useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { SETTINGS_CARD_CLASS } from '../SettingsGroup'
import { SettingsNotice } from '../SettingsNotice'
import { humanFleetStatus, planSummaryLabel } from './troupe-connect-copy'

/**
 * Your computers: the page a signed-in browser or phone lands on (build
 * contract 2026-12-18, mockups `Home.dc.html` and `Phone.dc.html`). Open is
 * the only button on a row; Disconnect sits in the row's menu; an offline row
 * says why instead of a dead Open. The Rune twin is `first_run_fleet.rs`.
 */

/** The computer list before its first read (Rune `first_run_fleet::FLEET_LOADING`). */
export const FLEET_LOADING = 'Loading your computers…'

/** How often the account is read while the page shows. */
const REFRESH_MS = 5000

/**
 * Add a computer opens by itself while the account has no computer or a
 * server waits for its code, until the user closes it.
 */
type AddSection = 'auto' | 'open' | 'closed'

function log(message: string): void {
  void logFrontendError({ level: 'info', source: 'HostedFleetLobby', message })
}

export function HostedFleetLobby(): React.JSX.Element {
  const initialized = useTroupeConnectStore((s) => s.initialized)
  const session = useTroupeConnectStore((s) => s.session)
  const initialize = useTroupeConnectStore((s) => s.initialize)
  const hasSession = Boolean(session)

  useEffect(() => {
    void initialize()
  }, [initialize])

  useEffect(() => {
    if (!hasSession) return
    const timer = window.setInterval(() => {
      void useTroupeConnectStore.getState().refresh()
    }, REFRESH_MS)
    return () => window.clearInterval(timer)
  }, [hasSession])

  if (!initialized && !session) {
    return (
      <div
        className="fixed inset-0 flex items-center justify-center bg-background"
        data-testid="hosted-fleet-lobby-loading"
      >
        <Spinner size={18} />
      </div>
    )
  }
  if (!session) return <WebTokenGateScreen />
  return <YourComputers />
}

function YourComputers(): React.JSX.Element {
  const { meta, session, entitlement, fleetHosts, fleetReadFor, pendingRequests, error } =
    useTroupeConnectStore()
  const quotaExceeded = useTroupeConnectStore((s) => s.quotaExceeded)
  const [addSection, setAddSection] = useState<AddSection>('auto')

  const login = session?.user?.githubLogin ?? 'you'
  const maxHosts = entitlement?.maxHosts ?? meta?.defaultMaxHosts ?? 3
  const activeHosts = entitlement?.activeHosts ?? fleetHosts.length
  const plan = entitlement?.plan ?? 'free'
  const fleetLoading = isFleetLoading({ session, fleetHosts, fleetReadFor })
  const computers = orderComputers(fleetHosts)
  const firstOnlineId = computers.find((h) => h.online)?.hostId ?? null
  const addOpen =
    addSection === 'open' ||
    (addSection === 'auto' &&
      !fleetLoading &&
      (computers.length === 0 || pendingRequests.length > 0))

  return (
    <div
      className="fixed inset-0 flex flex-col overflow-y-auto overscroll-contain bg-background pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)]"
      data-testid="hosted-fleet-lobby"
    >
      <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b-[0.5px] border-border px-5">
        <span className="text-sm font-semibold text-foreground">Troupe</span>
        <AccountMenu login={login} />
      </header>
      <main className="mx-auto flex w-full max-w-2xl flex-col gap-6 px-5 py-8">
        <div className="flex flex-col gap-1.5">
          <h1 className="text-lg font-semibold text-foreground">
            {REMOTE_ACCESS_COPY['home.title']}
          </h1>
          <p className="text-sm text-muted-foreground">{REMOTE_ACCESS_COPY['home.body']}</p>
        </div>
        {quotaExceeded ? (
          <SettingsNotice tone="warning">
            {fillCopy('status.limit.title', {
              n: quotaExceeded.activeHosts,
              max: quotaExceeded.maxHosts
            })}
            . {REMOTE_ACCESS_COPY['status.limit.action']}
          </SettingsNotice>
        ) : error ? (
          <SettingsNotice tone="danger">{error}</SettingsNotice>
        ) : null}
        {fleetLoading ? (
          <div
            className="flex items-center gap-2 rounded-lg px-4 py-4 text-xs text-muted-foreground ring-[0.5px] ring-border"
            role="status"
            data-testid="hosted-fleet-lobby-fleet-loading"
          >
            <Spinner size={14} decorative />
            <span>{FLEET_LOADING}</span>
          </div>
        ) : computers.length > 0 ? (
          <ul
            aria-label={REMOTE_ACCESS_COPY['home.title']}
            className={cn(
              'flex flex-col divide-y-[0.5px] divide-border overflow-hidden',
              SETTINGS_CARD_CLASS
            )}
          >
            {computers.map((host) => (
              <ComputerRow key={host.hostId} host={host} primary={host.hostId === firstOnlineId} />
            ))}
          </ul>
        ) : null}
        {addOpen ? (
          <section
            aria-labelledby="home-add-computer"
            className="flex flex-col gap-4 rounded-lg p-4 ring-[0.5px] ring-border"
          >
            <div className="flex items-center justify-between gap-3">
              <h2 id="home-add-computer" className="text-sm font-semibold text-foreground">
                {REMOTE_ACCESS_COPY['addComputer.title']}
              </h2>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label={REMOTE_ACCESS_COPY['addComputer.close']}
                className="pointer-coarse:size-11"
                onClick={() => setAddSection('closed')}
              >
                <X size={14} aria-hidden />
              </Button>
            </div>
            <AddComputerSteps initialTab={pendingRequests.length > 0 ? 'server' : 'screen'} />
          </section>
        ) : (
          <Button
            type="button"
            variant="outline"
            className="h-11"
            onClick={() => {
              log('Add a computer opened on Your computers')
              setAddSection('open')
            }}
          >
            <Plus size={14} aria-hidden />
            {REMOTE_ACCESS_COPY['addComputer.title']}
          </Button>
        )}
        <Footer
          planLine={
            fleetLoading && !entitlement
              ? null
              : plan === 'free'
                ? fillCopy('home.plan', { n: activeHosts, max: maxHosts })
                : planSummaryLabel(plan, activeHosts, maxHosts)
          }
        />
      </main>
    </div>
  )
}

function ComputerRow({
  host,
  primary
}: {
  host: FleetHostRecord
  primary: boolean
}): React.JSX.Element {
  const removeFleetHost = useTroupeConnectStore((s) => s.removeFleetHost)
  const status = remoteAccessStatus({
    isThisComputer: false,
    adminOff: false,
    linked: true,
    online: host.online,
    directRoute: false,
    needsYou: false,
    linkLost: false
  })
  const line = host.online
    ? host.repos.length === 1
      ? REMOTE_ACCESS_COPY['home.online.one']
      : fillCopy('home.online.line', { n: host.repos.length })
    : host.lastSeenAtMs > 0
      ? fillCopy('home.offline.line', { rel: formatDeviceLastSeen(host.lastSeenAtMs) })
      : humanFleetStatus(host)
  return (
    <li
      data-testid={`home-computer-${host.hostId}`}
      className="flex items-center gap-3 py-3 pr-2 pl-4 pointer-coarse:min-h-11"
    >
      <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-foreground/[0.05] text-muted-foreground">
        <Monitor size={14} aria-hidden="true" />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-sm font-medium text-foreground">{host.displayName}</span>
        <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <Lamp lamp={remoteAccessStatusLamp(status)} />
          {line}
        </span>
        {!host.online && (
          <span className="text-xs text-foreground">
            {fillCopy('home.offline.why', { name: host.displayName })}
          </span>
        )}
      </div>
      {host.online && (
        <Button
          type="button"
          variant={primary ? 'default' : 'secondary'}
          size="sm"
          className="shrink-0 pointer-coarse:h-11"
          onClick={() => {
            log(`opening ${host.hostId} from Your computers`)
            switchHost(host.hostId)
          }}
        >
          {REMOTE_ACCESS_COPY['home.open']}
        </Button>
      )}
      <RowMenu label={fillCopy('home.menu.more', { name: host.displayName })}>
        <DropdownMenuItem
          className="text-destructive focus:text-destructive"
          onSelect={() => {
            log(`disconnecting ${host.hostId} from Your computers`)
            void removeFleetHost(host.hostId)
          }}
        >
          {REMOTE_ACCESS_COPY['home.menu.disconnect']}
        </DropdownMenuItem>
      </RowMenu>
    </li>
  )
}

function AccountMenu({ login }: { login: string }): React.JSX.Element {
  const signOut = useTroupeConnectStore((s) => s.signOut)
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="text-muted-foreground pointer-coarse:h-11 data-[state=open]:bg-foreground/[0.06]"
        >
          {fillCopy('account.login', { login })}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-44">
        <DropdownMenuItem
          onSelect={() => {
            log('signed out from Your computers')
            void signOut()
          }}
        >
          {REMOTE_ACCESS_COPY['account.signOut']}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** The plan line, and the own-server link that opens the server field from setup. */
function Footer({ planLine }: { planLine: string | null }): React.JSX.Element {
  const connectUrl = useTroupeConnectStore((s) => s.connectUrl)
  const switchConnectServer = useTroupeConnectStore((s) => s.switchConnectServer)
  const [ownServer, setOwnServer] = useState(false)
  const [url, setUrl] = useState(connectUrl)
  const [switching, setSwitching] = useState(false)
  const urlId = useId()

  const save = (event: FormEvent): void => {
    event.preventDefault()
    const next = url.trim()
    if (!next || next === connectUrl || switching) return
    log('switching Your computers to another Troupe Connect server')
    setSwitching(true)
    // The sign-in screen comes once the new server's metadata is read.
    void switchConnectServer(next).finally(() => setSwitching(false))
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 text-xs text-muted-foreground">
        <span>{planLine}</span>
        <InlineLink aria-expanded={ownServer} onClick={() => setOwnServer((v) => !v)}>
          {REMOTE_ACCESS_COPY['home.ownServer']}
        </InlineLink>
      </div>
      {ownServer && (
        <form className="flex items-end gap-2" onSubmit={save}>
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <Label htmlFor={urlId} className="text-xs">
              {REMOTE_ACCESS_COPY['advanced.serverUrl']}
            </Label>
            <input
              id={urlId}
              type="url"
              value={url}
              spellCheck={false}
              onChange={(event) => setUrl(event.target.value)}
              className={cn(PANEL_FIELD_CLASS, 'h-8 w-full px-3 pointer-coarse:h-11')}
            />
          </div>
          <Button
            type="submit"
            variant="secondary"
            size="sm"
            className="pointer-coarse:h-11"
            disabled={!url.trim() || url.trim() === connectUrl || switching}
          >
            {REMOTE_ACCESS_COPY['advanced.save']}
          </Button>
        </form>
      )}
    </div>
  )
}
