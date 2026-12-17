import type { RemoteBindMode, TunnelMode } from '@shared/types/ipc.types'
import { useEffect, useState } from 'react'
import { SettingsSection, useSettingsSectionVisible } from '@/components/settings/SettingsLayout'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { DEVICE_TRUST_COPY } from '@/hooks/use-device-trust'
import { useHostDeviceApproval, useSetHostDeviceApproval } from '@/hooks/use-host-device-approval'
import {
  useHostRemoteWrites,
  useSetHostRemoteWrites,
  withDesktopRemoteLock
} from '@/hooks/use-host-remote-writes'
import { useServerAdmitsRemoteWrites } from '@/hooks/use-server-admits-remote-writes'
import { useServerRemotePolicy } from '@/hooks/use-server-remote-policy'
import { useTunnelAddress } from '@/hooks/use-tunnel-address'
import { type AcpTransport, getAcpTransport } from '@/lib/acp-transport'
import { switchHost } from '@/lib/host-context'
import { logFrontendError } from '@/lib/log-api'
import { remoteServerApi } from '@/lib/tauri-remote-api'
import { isTauriContext, type ServerRemotePolicy } from '@/lib/tauri-runtime'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useRemoteStatus, useRemoteStatusStore } from '@/stores/remote-status-store'
import { planSummaryLabel } from '../troupe-connect/troupe-connect-copy'
import { AccountGroup, useAccountState } from './AccountGroup'
import { AddDeviceSheet, type PairBlock } from './AddDeviceSheet'
import { AdvancedGroup } from './AdvancedGroup'
import { ComputersGroup } from './ComputersGroup'
import { ConnectionGroup } from './ConnectionGroup'
import { DevicesGroup } from './DevicesGroup'
import { effectiveHostWrites } from './effective-writes'
import {
  fillCopy,
  REMOTE_ACCESS_ANCHORS,
  REMOTE_ACCESS_COPY,
  REMOTE_ACCESS_PAGE_ID
} from './remote-access-copy'
import { StatusCard } from './StatusCard'
import {
  openRemoteAccessSetup,
  takeRemoteAccessPageIntent,
  useRemoteAccessSetupStore
} from './setup-store'
import { ThisComputerGroup } from './ThisComputerGroup'
import { useConflictFocus } from './use-conflict-focus'
import { startRemoteAccessSignIn } from './use-remote-access-summary'

/** The page re-reads Connect and the host while it is open and visible (D13). */
export const REMOTE_ACCESS_REFRESH_MS = 30_000

const DEFAULT_APP_URL = 'https://app.usetroupe.dev'
const LOG_SOURCE = 'RemoteAccessSettings'

function stripFragment(url: string | null | undefined): string | null {
  return url ? url.split('#')[0] || null : null
}

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: LOG_SOURCE, message })
}

/**
 * Desktop: stop running remote access, then start it again with `next`. A
 * `null` tunnel mode leaves it stopped (Web address: Off): desktop remote
 * access always runs with a web address, so Off stops it, Same Wi-Fi included.
 *
 * Runs under the shared desktop lock, so it reads the write level the last
 * "Let my devices make changes" change left. A bind-only change (Same Wi-Fi)
 * that finds remote access stopped by the time it runs does nothing: it never
 * starts remote access again after Off. When the new settings fail to start,
 * the previous listener is started again with `previousTunnelMode` (the
 * persisted selection captured before the change, since a start reply may not
 * carry it); a failed restore is named.
 */
export function restartDesktopRemote(
  next: {
    tunnelMode?: TunnelMode | null
    bindMode?: RemoteBindMode
  },
  previousTunnelMode?: TunnelMode | null
): Promise<void> {
  return withDesktopRemoteLock(async () => {
    const store = useRemoteStatusStore.getState()
    const current = store.status
    if (next.tunnelMode === undefined && !current?.running) {
      log('info', 'Same Wi-Fi change skipped: remote access is off')
      return
    }
    const allowWrites = current?.running ? current.allowWrites : store.allowWritesChoice
    // The selection to restore, read before anything changes: the host's
    // status query carries the persisted tunnel mode (a start reply doesn't).
    let persisted: TunnelMode | null | undefined
    if (current?.running) {
      try {
        const before = await remoteServerApi.status()
        if (before.success) persisted = before.data.tunnelMode
      } catch {
        log('warn', 'could not read the tunnel selection before restarting')
      }
    }
    const restoreTunnel = persisted ?? previousTunnelMode ?? current?.tunnelMode ?? undefined
    if (current?.running) {
      const stopped = await remoteServerApi.stop()
      if (!stopped.success) throw new Error(stopped.error)
      store.setStatus(stopped.data)
    }
    if (next.tunnelMode === null) return
    const started = await remoteServerApi.start({
      bindMode: next.bindMode ?? current?.bindMode ?? undefined,
      tunnelMode: next.tunnelMode ?? restoreTunnel,
      allowWrites
    })
    if (!started.success) {
      if (current?.running) {
        log('warn', 'new remote access settings failed; restoring the previous listener')
        const restored = await remoteServerApi.start({
          bindMode: current.bindMode ?? undefined,
          tunnelMode: restoreTunnel,
          allowWrites
        })
        if (restored.success) {
          store.setStatus(restored.data)
          window.dispatchEvent(new Event('troupe:tunnel-address-changed'))
        } else {
          log('warn', 'restoring the previous remote access listener failed')
          throw new Error(
            fillCopy('connection.restoreFailed', { error: started.error, restore: restored.error })
          )
        }
      }
      throw new Error(started.error)
    }
    store.setStatus(started.data)
    window.dispatchEvent(new Event('troupe:tunnel-address-changed'))
  })
}

export interface RemoteAccessSettingsProps {
  /** Injectable device-trust transport override for tests. */
  transport?: Partial<AcpTransport>
}

/**
 * Settings > App > Remote access (#2840): one page for opening this computer
 * from other devices and choosing what they can do. It replaces the Troupe
 * Connect page and the remote rows that were in About.
 */
export function RemoteAccessSettings({
  transport
}: RemoteAccessSettingsProps = {}): React.JSX.Element {
  const visible = useSettingsSectionVisible()
  const connect = useTroupeConnectStore()
  const {
    loading,
    linkingHost,
    connectUrl,
    meta,
    session,
    entitlement,
    fleetHosts,
    pendingRequests,
    hostStatus,
    savingConnectUrl,
    error,
    quotaExceeded,
    initialize
  } = connect
  const isDesktop = isTauriContext()
  const remoteStatus = useRemoteStatus()
  const serverPolicy = useServerRemotePolicy()
  const remotePolicy: ServerRemotePolicy = isDesktop
    ? (remoteStatus?.remotePolicy ?? 'unresolved')
    : serverPolicy
  const adminOff = remotePolicy === 'off'
  const admitsWrites = useServerAdmitsRemoteWrites()
  const hostWrites = useHostRemoteWrites(visible)
  const writesOn = effectiveHostWrites(remotePolicy, hostWrites)
  const writes = useSetHostRemoteWrites()
  const requireApproval = useHostDeviceApproval(visible)
  const approval = useSetHostDeviceApproval()
  const tunnel = useTunnelAddress(visible)
  const focus = useConflictFocus()
  const [addOpen, setAddOpen] = useState(false)
  const [devLogin, setDevLogin] = useState('gnoviawan')
  const [savingName, setSavingName] = useState(false)
  const [savingE2ee, setSavingE2ee] = useState(false)
  const [savingLan, setSavingLan] = useState(false)
  const [lanError, setLanError] = useState<string | null>(null)

  const signedIn = session !== null
  const account = useAccountState({
    signedIn,
    loading: loading || connect.signingIn,
    hasError: Boolean(error)
  })

  useEffect(() => {
    if (visible) void initialize()
  }, [visible, initialize])

  // An entry point outside the page (the tool-strip popover) asked for Add a
  // device or a section; do it once the page is on screen.
  const pageIntent = useRemoteAccessSetupStore((s) => s.pageIntent)
  useEffect(() => {
    if (!visible || !pageIntent) return
    const intent = takeRemoteAccessPageIntent()
    if (!intent) return
    log('info', `page intent from outside the page: ${intent.kind}`)
    if (intent.kind === 'add-device') setAddOpen(true)
    else focus(intent.anchor)
  }, [visible, pageIntent, focus])

  // D13: no Refresh button; re-read every 30 s while the page is on screen.
  useEffect(() => {
    if (!visible) return
    const id = window.setInterval(() => {
      if (document.visibilityState === 'visible') void useTroupeConnectStore.getState().refresh()
    }, REMOTE_ACCESS_REFRESH_MS)
    return () => window.clearInterval(id)
  }, [visible])

  const name = hostStatus?.displayName?.trim() || 'This computer'
  const linked = Boolean(hostStatus?.linked)
  const relayConnected = Boolean(hostStatus?.relayConnected)
  const linkLost = Boolean(hostStatus?.linkLost)
  const e2eeOnly = Boolean(hostStatus?.e2eeOnly)
  const login = session?.user?.githubLogin ?? hostStatus?.githubLogin ?? null
  const maxHosts = entitlement?.maxHosts ?? meta?.defaultMaxHosts ?? 3
  const activeHosts = entitlement?.activeHosts ?? fleetHosts.length
  const limit =
    quotaExceeded !== null
      ? { n: quotaExceeded.activeHosts, max: quotaExceeded.maxHosts }
      : signedIn && !linked && entitlement && activeHosts >= maxHosts
        ? { n: activeHosts, max: maxHosts }
        : null
  const webUrl = isDesktop
    ? remoteStatus?.running
      ? stripFragment(remoteStatus.tunnelUrl)
      : null
    : stripFragment(tunnel.publicUrl)
  const lanOn = isDesktop && remoteStatus?.running === true && remoteStatus.bindMode === 'all'

  const signIn = (): void => {
    account.startSignIn()
    startRemoteAccessSignIn({ devLogin })
  }

  // The status card's "Set up remote access" opens the guided flow (spec 3.1).
  const setUp = (): void => openRemoteAccessSetup('status-card')

  const rename = async (next: string): Promise<void> => {
    setSavingName(true)
    log('info', 'renaming this computer')
    try {
      await connect.updateCurrentHostSettings({ displayName: next })
    } finally {
      setSavingName(false)
    }
  }

  const setE2ee = async (on: boolean): Promise<void> => {
    setSavingE2ee(true)
    log('info', `End-to-end encrypted only -> ${on}`)
    try {
      await connect.updateCurrentHostSettings({ e2eeOnly: on })
    } finally {
      setSavingE2ee(false)
    }
  }

  const saveWebAddress = async (value: TunnelMode | null): Promise<void> => {
    log('info', `saving web address (${value?.mode ?? 'off'})`)
    try {
      if (isDesktop)
        await restartDesktopRemote({ tunnelMode: value }, tunnel.loading ? null : tunnel.saved)
      else if (value) await tunnel.save(value)
    } catch (err) {
      log('warn', 'saving web address failed')
      throw err
    }
  }

  const setLan = async (on: boolean): Promise<void> => {
    setSavingLan(true)
    setLanError(null)
    log('info', `Same Wi-Fi -> ${on}`)
    try {
      await restartDesktopRemote(
        { bindMode: on ? 'all' : 'localhost' },
        tunnel.loading ? null : tunnel.saved
      )
    } catch (err) {
      log('warn', 'changing Same Wi-Fi failed')
      setLanError(err instanceof Error ? err.message : String(err))
    } finally {
      setSavingLan(false)
    }
  }

  // Spec section 4: why "Pair without GitHub" is off, and what fixes it. A
  // browser that is itself a view-only device can't create pairing codes; a
  // host-local owner (no device credential) and full-control devices can.
  const ownAccess = isDesktop
    ? null
    : ((transport ?? getAcpTransport()).getAuthenticatedDeviceAccess?.() ?? null)
  const canPair = isDesktop
    ? remotePolicy !== 'off' && remotePolicy !== 'unresolved'
    : remotePolicy === 'unrestricted' && admitsWrites && ownAccess !== 'view-only'
  // H3 (#2844): a linked host with its relay up pairs through Troupe Connect,
  // and a relay-only host pairs through it alone (`pick_pairing_route`).
  const relayPairing = linked && relayConnected
  const hasPairingRoute = relayPairing || (isDesktop ? Boolean(remoteStatus?.running) : true)
  let pairBlock: PairBlock | null = null
  if (!canPair) pairBlock = { reason: DEVICE_TRUST_COPY.pairingNotAllowed }
  else if (e2eeOnly && !relayPairing)
    pairBlock = {
      reason: REMOTE_ACCESS_COPY['conflict.e2eePair'],
      focusAnchor: REMOTE_ACCESS_ANCHORS.e2eeOnly
    }
  else if (!hasPairingRoute)
    pairBlock = {
      reason: REMOTE_ACCESS_COPY['conflict.noRoutePair'],
      focusAnchor: REMOTE_ACCESS_ANCHORS.webAddress
    }
  // Full-control pairing follows the host's "Let my devices make changes",
  // never this browser's own write admission (always true for a localhost
  // owner, even with remote writes off).
  const pairAllowWrites = writesOn === true && (isDesktop || admitsWrites)

  const appUrl = (meta?.appPublicUrl || DEFAULT_APP_URL).replace(/\/+$/, '')
  const githubLink = linked && hostStatus?.hostId ? `${appUrl}/c/${hostStatus.hostId}` : null
  const githubBlock: PairBlock | null = !signedIn
    ? {
        reason: REMOTE_ACCESS_COPY['conflict.signedOut'],
        focusAnchor: REMOTE_ACCESS_ANCHORS.account
      }
    : !linked
      ? {
          reason: REMOTE_ACCESS_COPY['addDevice.github.notReachable'],
          focusAnchor: REMOTE_ACCESS_ANCHORS.reachable
        }
      : null

  const showStoreError = Boolean(error) && account.state !== 'error' && quotaExceeded === null

  return (
    <div className="flex flex-col gap-8" data-testid="remote-access-settings">
      <div className="flex flex-col gap-3">
        <StatusCard
          adminOff={adminOff}
          signedIn={signedIn || !isDesktop}
          linked={linked}
          relayConnected={relayConnected}
          linkLost={linkLost}
          limitReached={limit !== null}
          webUrl={webUrl}
          hostWrites={writesOn}
          name={name}
          e2eeOnly={e2eeOnly}
          limit={limit}
          busy={loading || linkingHost}
          onSetUp={setUp}
          onSignIn={signIn}
          onLinkAgain={() => {
            log('info', 'Link again')
            void connect.linkCurrentHost({ displayName: name })
          }}
          onOpenOnAnotherDevice={() => setAddOpen(true)}
          onFocus={focus}
        />
        {showStoreError && (
          <SettingsNotice tone="danger" role="alert">
            {error}
          </SettingsNotice>
        )}
      </div>

      <AccountGroup
        state={account.state}
        login={login}
        planSummary={
          signedIn ? planSummaryLabel(entitlement?.plan ?? 'free', activeHosts, maxHosts) : null
        }
        maxHosts={meta?.defaultMaxHosts ?? 3}
        busy={loading || savingConnectUrl}
        savingConnectUrl={savingConnectUrl}
        continueUrl={connect.signInContinueUrl}
        devAuthEnabled={meta?.devAuthEnabled}
        devLogin={devLogin}
        onDevLoginChange={setDevLogin}
        onSignIn={signIn}
        onCancelSignIn={() => {
          account.stopSignIn()
          connect.cancelSignIn()
        }}
        onSignOut={() => void connect.signOut()}
      />

      <ThisComputerGroup
        name={name}
        signedIn={signedIn}
        linked={linked}
        relayConnected={relayConnected}
        linkLost={linkLost}
        adminOff={adminOff}
        limit={limit}
        webUrl={webUrl}
        lanReachable={lanOn}
        linking={linkingHost}
        saving={savingName}
        onRename={rename}
        onReachableChange={(on) => {
          log('info', `Reachable through Troupe Connect -> ${on}`)
          if (on) void connect.linkCurrentHost({ displayName: name })
          else void connect.unlinkCurrentHost()
        }}
        onSignIn={signIn}
        onFocus={focus}
      />

      <DevicesGroup
        enabled={visible}
        remotePolicy={remotePolicy}
        hostWrites={writesOn}
        writesSaving={writes.saving}
        writesError={writes.error}
        writesUnavailable={writes.unavailableReason}
        onWritesChange={(allow) => void writes.setAllowWrites(allow)}
        approval={
          approval.supported
            ? {
                value: requireApproval,
                saving: approval.saving,
                error: approval.error,
                unavailableReason: approval.unavailableReason,
                onChange: (require) => void approval.setRequireApproval(require)
              }
            : null
        }
        login={login}
        onAddDevice={() => setAddOpen(true)}
        transport={transport}
      />

      {signedIn && (
        <ComputersGroup
          hosts={fleetHosts}
          pendingRequests={pendingRequests}
          thisHostId={hostStatus?.hostId ?? null}
          thisName={name}
          login={login ?? 'you'}
          max={maxHosts}
          onOpen={(hostId) => switchHost(hostId)}
          onDisconnect={(hostId) => {
            log('info', 'disconnecting a computer from the account')
            if (hostId === hostStatus?.hostId) void connect.unlinkCurrentHost()
            else void connect.removeFleetHost(hostId)
          }}
          onApproveRequest={(requestId, code) => void connect.approvePendingHost(requestId, code)}
        />
      )}

      {adminOff ? (
        <SettingsNotice>{REMOTE_ACCESS_COPY['conflict.adminOff']}</SettingsNotice>
      ) : (
        <ConnectionGroup
          name={name}
          signedIn={signedIn}
          adminOff={adminOff}
          addressLocked={remotePolicy !== 'unrestricted'}
          lockReason={
            remotePolicy === 'view-only' ? REMOTE_ACCESS_COPY['conflict.adminViewOnly'] : null
          }
          e2eeOnly={e2eeOnly}
          e2eeSaving={savingE2ee || !hostStatus}
          onE2eeChange={(on) => void setE2ee(on)}
          onSignIn={signIn}
          currentMode={isDesktop && !webUrl ? 'off' : tunnel.saved.mode}
          savedTunnel={tunnel.saved}
          canTurnOff={isDesktop}
          connectTunnel={tunnel.connectTunnel}
          currentUrl={webUrl}
          loading={tunnel.loading && !tunnel.error}
          loadError={tunnel.error}
          onRetry={tunnel.retry}
          onSaveWebAddress={saveWebAddress}
          lanError={lanError}
          lan={
            isDesktop && remoteStatus?.running
              ? {
                  url: lanOn ? remoteStatus.url : null,
                  on: lanOn,
                  saving: savingLan,
                  onChange: (on) => void setLan(on)
                }
              : null
          }
          onFocus={focus}
        />
      )}

      <AdvancedGroup
        name={name}
        signedIn={signedIn}
        busy={loading}
        connectUrl={connectUrl}
        savingConnectUrl={savingConnectUrl}
        onSaveConnectUrl={(url) => void connect.saveConnectUrl(url)}
        onTokenSignIn={(token) => void connect.signInDevOrToken({ githubToken: token })}
        workspaceRoot={hostStatus ? hostStatus.workspaceRoot : null}
        onSaveWorkspaceRoot={(path) =>
          void connect.updateCurrentHostSettings({ workspaceRoot: path })
        }
      />

      <AddDeviceSheet
        open={addOpen}
        onOpenChange={setAddOpen}
        name={name}
        login={signedIn ? login : null}
        githubLink={githubLink}
        githubBlock={githubBlock}
        pairBlock={pairBlock}
        pairAllowWrites={pairAllowWrites}
        remotePolicy={remotePolicy}
        createPairing={transport?.createPairing}
        onFocus={focus}
      />
    </div>
  )
}

/** The page, mounted in App Preferences. */
export function RemoteAccessSection(): React.JSX.Element {
  return (
    <SettingsSection id={REMOTE_ACCESS_PAGE_ID}>
      <RemoteAccessSettings />
    </SettingsSection>
  )
}
