import { useEffect, useState } from 'react'
import { Monitor, RefreshCw } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useHostRemoteWrites, useSetHostRemoteWrites } from '@/hooks/use-host-remote-writes'
import { remotePolicyAdminText, useServerRemotePolicy } from '@/hooks/use-server-remote-policy'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import { isTauriContext } from '@/lib/tauri-runtime'
import { buildGithubOAuthStartUrl } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { useRemoteStatus } from '@/stores/remote-status-store'
import { SettingsDisclosure } from '../SettingsDisclosure'
import { SettingsCard, SettingsGroup } from '../SettingsGroup'
import { SettingsSection, useSettingsSectionVisible } from '../SettingsLayout'
import { SettingsNotice } from '../SettingsNotice'
import { SettingsSwitchRow } from '../SettingsSwitchRow'
import {
  CONNECT_FULL_CONTROL_ROW,
  CONNECT_VIEW_ONLY_NOTICE,
  humanFleetStatus,
  planSummaryLabel,
  showConnectViewOnlyNotice,
  TROUPE_CONNECT_ANCHORS,
  TROUPE_CONNECT_PAGE_ID,
  thisComputerStatusLabel
} from './troupe-connect-copy'

export function TroupeConnectSettings(): React.JSX.Element {
  const visible = useSettingsSectionVisible()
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
    initialize,
    refresh,
    saveConnectUrl,
    signInDevOrToken,
    signInViaSystemBrowser,
    signOut,
    linkCurrentHost,
    unlinkCurrentHost,
    updateCurrentHostSettings,
    approvePendingHost,
    removeFleetHost
  } = useTroupeConnectStore()

  const [urlDraft, setUrlDraft] = useState(connectUrl)
  const [workspaceDraft, setWorkspaceDraft] = useState(hostStatus?.workspaceRoot ?? '')
  const [nameDraft, setNameDraft] = useState(hostStatus?.displayName ?? '')
  const [tokenDraft, setTokenDraft] = useState('')
  const [devLoginDraft, setDevLoginDraft] = useState('gnoviawan')
  const [approvalCodes, setApprovalCodes] = useState<Record<string, string>>({})
  // The host's own "Allow full control" setting: the desktop remote status, or
  // the host's `/server/tunnel/status` on web. Never this browser's write
  // admission, which a localhost owner always has. Unresolved hides the notice.
  const isDesktop = isTauriContext()
  const remoteStatus = useRemoteStatus()
  const serverPolicy = useServerRemotePolicy()
  const remotePolicy = isDesktop ? (remoteStatus?.remotePolicy ?? 'unresolved') : serverPolicy
  const hostRemoteWrites = useHostRemoteWrites(visible && Boolean(hostStatus?.linked))
  const fullControl = useSetHostRemoteWrites()
  const fullControlAdminText = remotePolicyAdminText(remotePolicy)

  useEffect(() => {
    if (visible) {
      void initialize()
    }
  }, [visible, initialize])

  useEffect(() => {
    setUrlDraft(connectUrl)
  }, [connectUrl])

  useEffect(() => {
    if (hostStatus?.workspaceRoot) setWorkspaceDraft(hostStatus.workspaceRoot)
    if (hostStatus?.displayName) setNameDraft(hostStatus.displayName)
  }, [hostStatus?.workspaceRoot, hostStatus?.displayName])

  const activeHostId = getActiveHostId()
  const thisHostId = hostStatus?.hostId ?? null
  const isLinked = Boolean(hostStatus?.linked)
  const maxHosts = entitlement?.maxHosts ?? meta?.defaultMaxHosts ?? 3
  const activeCount = entitlement?.activeHosts ?? fleetHosts.length
  const planName = entitlement?.plan ?? 'free'

  const handlePrimarySignIn = (): void => {
    if (meta?.devAuthEnabled) {
      void signInDevOrToken({ devLogin: devLoginDraft.trim() || 'gnoviawan' })
      return
    }
    if (isTauriContext()) {
      void signInViaSystemBrowser()
      return
    }
    if (typeof window !== 'undefined') {
      let startUrl: string
      try {
        startUrl = buildGithubOAuthStartUrl(connectUrl)
      } catch (err) {
        // The issuer could not be kept across the redirect: stay here and say so.
        useTroupeConnectStore.setState({
          error: err instanceof Error ? err.message : String(err),
          quotaExceeded: null
        })
        return
      }
      window.location.assign(startUrl)
    }
  }

  return (
    <div className="flex flex-col gap-6" data-testid="troupe-connect-settings">
      {/* Account */}
      <SettingsGroup
        title="Account"
        description="Sign in once with GitHub to reach your computers and repositories from any browser or phone."
        meta={session ? planSummaryLabel(planName, activeCount, maxHosts) : undefined}
      >
        <SettingsCard id={TROUPE_CONNECT_ANCHORS.account}>
          {!session ? (
            <div className="flex flex-col gap-3 px-4 py-3.5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex min-w-0 flex-col gap-0.5">
                  <span className="text-sm font-medium text-foreground">
                    Sign in to Troupe Connect
                  </span>
                  <span className="text-xs text-muted-foreground">
                    Free includes up to {meta?.defaultMaxHosts ?? 3} connected computers. Phones and
                    browsers do not count toward the limit.
                  </span>
                </div>
                <Button
                  size="sm"
                  disabled={loading || savingConnectUrl}
                  onClick={handlePrimarySignIn}
                >
                  Sign in with GitHub
                </Button>
              </div>
              {savingConnectUrl && (
                <span className="text-xs text-muted-foreground" role="status">
                  Saving the Troupe Connect server on this computer…
                </span>
              )}
              {meta?.devAuthEnabled && (
                <div className="flex items-center gap-2 border-t-[0.5px] border-border pt-2.5">
                  <span className="text-xs text-muted-foreground">Local preview username</span>
                  <Input
                    value={devLoginDraft}
                    onChange={(e) => setDevLoginDraft(e.target.value)}
                    aria-label="Local preview GitHub username"
                    className="h-7 max-w-[180px] text-xs"
                  />
                </div>
              )}
            </div>
          ) : (
            <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
              <div className="flex min-w-0 flex-col gap-0.5">
                <span className="flex items-center gap-1.5 text-sm font-medium text-foreground">
                  <span aria-hidden="true" className="size-1.5 rounded-full bg-success" />@
                  {session.user?.githubLogin ?? 'github'}
                </span>
                <span className="text-xs text-muted-foreground">
                  {planSummaryLabel(planName, activeCount, maxHosts)}
                </span>
              </div>
              <div className="flex items-center gap-2">
                <Button
                  variant="secondary"
                  size="xs"
                  disabled={loading}
                  onClick={() => void refresh()}
                >
                  <RefreshCw size={12} />
                  Refresh
                </Button>
                <Button
                  variant="secondary"
                  size="xs"
                  disabled={loading}
                  onClick={() => void signOut()}
                >
                  Sign out
                </Button>
              </div>
            </div>
          )}
        </SettingsCard>

        {quotaExceeded && (
          <SettingsNotice tone="warning">
            <div className="flex flex-col gap-1">
              <span className="font-medium text-foreground">
                Computer limit reached ({quotaExceeded.activeHosts} of {quotaExceeded.maxHosts})
              </span>
              <span>
                {quotaExceeded.message} Disconnect an unused computer below, or upgrade your account
                to Pro for up to {meta?.proMaxHosts ?? 15} computers.
              </span>
            </div>
          </SettingsNotice>
        )}

        {error && !quotaExceeded && <SettingsNotice tone="danger">{error}</SettingsNotice>}
      </SettingsGroup>

      {/* Pending 6-digit headless requests */}
      {session && pendingRequests.length > 0 && (
        <SettingsGroup
          title="Waiting for approval"
          description="Enter the 6-digit verification code shown on your server terminal."
        >
          <SettingsCard>
            <div className="divide-y divide-border">
              {pendingRequests.map((req) => {
                const code = approvalCodes[req.requestId] ?? ''
                return (
                  <div
                    key={req.requestId}
                    className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                  >
                    <div className="flex min-w-0 flex-col gap-0.5">
                      <span className="text-sm font-medium text-foreground">{req.displayName}</span>
                      <span className="font-mono text-xs text-muted-foreground">{req.hostId}</span>
                    </div>
                    <div className="flex items-center gap-2">
                      <Input
                        value={code}
                        onChange={(e) =>
                          setApprovalCodes((prev) => ({ ...prev, [req.requestId]: e.target.value }))
                        }
                        placeholder="6-digit code"
                        maxLength={6}
                        aria-label={`Verification code for ${req.displayName}`}
                        className="h-7 w-28 font-mono text-xs"
                      />
                      <Button
                        variant="secondary"
                        size="xs"
                        disabled={code.trim().length !== 6}
                        onClick={() => void approvePendingHost(req.requestId, code)}
                      >
                        Approve
                      </Button>
                    </div>
                  </div>
                )
              })}
            </div>
          </SettingsCard>
        </SettingsGroup>
      )}

      {/* This computer */}
      {hostStatus && (
        <SettingsGroup
          title="This computer"
          description="Link this Troupe host so your other devices can open its chats and download GitHub projects automatically."
        >
          <SettingsCard id={TROUPE_CONNECT_ANCHORS.thisComputer}>
            <div className="flex items-center justify-between gap-3 border-b-[0.5px] border-border px-4 py-3">
              <div className="flex min-w-0 flex-col gap-0.5">
                <span className="flex items-center gap-1.5 text-sm text-foreground">
                  <span
                    aria-hidden="true"
                    className={cn(
                      'size-1.5 rounded-full',
                      isLinked && hostStatus.relayConnected
                        ? 'bg-success'
                        : isLinked
                          ? 'bg-warning'
                          : 'bg-muted-foreground'
                    )}
                  />
                  {thisComputerStatusLabel(
                    isLinked,
                    Boolean(hostStatus.relayConnected),
                    Boolean(hostStatus.e2eeOnly)
                  )}
                </span>
                <span className="truncate text-xs text-muted-foreground">
                  {hostStatus.displayName}
                  {hostStatus.githubLogin ? ` · @${hostStatus.githubLogin}` : ''}
                </span>
              </div>
            </div>
            <SettingsSwitchRow
              id="troupe-connect-link-switch"
              label="Include this computer in Troupe Connect"
              description={
                session
                  ? 'Make this computer available whenever Troupe is running.'
                  : 'Sign in with GitHub above before linking this computer.'
              }
              checked={isLinked}
              disabled={linkingHost || (!session && !isLinked)}
              onToggle={(checked) => {
                if (checked) {
                  void linkCurrentHost({ displayName: nameDraft.trim() || undefined })
                } else {
                  void unlinkCurrentHost()
                }
              }}
            />
            {isLinked && (
              <SettingsSwitchRow
                id={CONNECT_FULL_CONTROL_ROW.id}
                label={CONNECT_FULL_CONTROL_ROW.label}
                description={
                  fullControlAdminText ??
                  fullControl.unavailableReason ??
                  CONNECT_FULL_CONTROL_ROW.description
                }
                checked={remotePolicy === 'unrestricted' && hostRemoteWrites === true}
                disabled={
                  fullControl.saving ||
                  fullControl.unavailableReason !== null ||
                  remotePolicy !== 'unrestricted' ||
                  hostRemoteWrites === null
                }
                onToggle={(checked) => void fullControl.setAllowWrites(checked)}
              />
            )}
          </SettingsCard>
          {fullControl.error && (
            <SettingsNotice tone="danger" role="alert">
              {fullControl.error}
            </SettingsNotice>
          )}
          {showConnectViewOnlyNotice(isLinked, remotePolicy, hostRemoteWrites) && (
            <SettingsNotice tone="warning" data-testid="troupe-connect-view-only-notice">
              <div className="flex flex-col gap-1">
                <span className="font-medium text-foreground">
                  {CONNECT_VIEW_ONLY_NOTICE.title}
                </span>
                <span>{CONNECT_VIEW_ONLY_NOTICE.body}</span>
              </div>
            </SettingsNotice>
          )}
        </SettingsGroup>
      )}

      {/* Fleet list */}
      {session && (
        <SettingsGroup
          title="Your computers"
          description="Open any linked computer directly in this window or pick it from the chat composer."
          meta={`${fleetHosts.length} of ${maxHosts}`}
        >
          <SettingsCard id={TROUPE_CONNECT_ANCHORS.fleet}>
            {fleetHosts.length === 0 ? (
              <div className="px-4 py-6 text-center text-xs text-muted-foreground">
                No computers linked yet. Turn on &ldquo;Include this computer in Troupe
                Connect&rdquo; above, or run{' '}
                <code className="rounded-sm bg-muted px-1.5 py-0.5 font-mono text-foreground">
                  troupe-server connect request --for {session.user?.githubLogin ?? 'you'}
                </code>{' '}
                on a remote server.
              </div>
            ) : (
              <div className="divide-y divide-border">
                {fleetHosts.map((host) => {
                  const isHere =
                    host.hostId === activeHostId ||
                    (activeHostId === 'local' && host.hostId === thisHostId)
                  const statusWord = humanFleetStatus(host)
                  return (
                    <div
                      key={host.hostId}
                      className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        <Monitor size={14} className="shrink-0 text-muted-foreground" />
                        <div className="flex min-w-0 flex-col gap-0.5">
                          <div className="flex items-center gap-2">
                            <span className="truncate text-sm font-medium text-foreground">
                              {host.displayName}
                            </span>
                            {isHere && (
                              <span className="rounded-sm bg-muted px-1.5 py-0.5 text-xs text-secondary-foreground">
                                This window
                              </span>
                            )}
                          </div>
                          <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                            <span
                              aria-hidden="true"
                              className={cn(
                                'size-1.5 rounded-full',
                                host.online ? 'bg-success' : 'bg-muted-foreground'
                              )}
                            />
                            {statusWord}
                            {host.repos.length > 0
                              ? ` · ${host.repos.length} ${host.repos.length === 1 ? 'project' : 'projects'}`
                              : ''}
                          </span>
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5">
                        {!isHere && !isTauriContext() && (
                          <Button
                            variant="secondary"
                            size="xs"
                            disabled={!host.online}
                            onClick={() => switchHost(host.hostId)}
                          >
                            Open
                          </Button>
                        )}
                        <Button
                          variant="ghost"
                          size="xs"
                          onClick={() => void removeFleetHost(host.hostId)}
                        >
                          Disconnect
                        </Button>
                      </div>
                    </div>
                  )
                })}
              </div>
            )}
          </SettingsCard>
        </SettingsGroup>
      )}

      {/* Advanced disclosure (collapsed by default; force-mounted so search reveal works) */}
      <SettingsDisclosure
        id="troupe-connect-advanced"
        title="Advanced"
        description="Encryption posture, folder location for downloaded repositories, and self-hosted server settings."
        summary="Relay encryption, downloaded repositories folder, and server URL"
      >
        <SettingsSwitchRow
          id={TROUPE_CONNECT_ANCHORS.e2eeOnly}
          label="End-to-end encrypted relay only"
          description="Disable managed cloud hostnames and carry every remote frame through P-256 + AES-256-GCM encrypted relay sockets."
          checked={hostStatus?.e2eeOnly ?? false}
          disabled={!hostStatus}
          onToggle={(checked) => {
            if (hostStatus) {
              void updateCurrentHostSettings({ e2eeOnly: checked })
            }
          }}
        />

        {hostStatus && (
          <>
            <div className="flex flex-col gap-2 px-4 py-3">
              <label
                htmlFor="troupe-connect-computer-name"
                className="text-sm font-medium text-foreground"
              >
                Computer name
              </label>
              <div className="flex items-center gap-2">
                <Input
                  id="troupe-connect-computer-name"
                  value={nameDraft}
                  onChange={(e) => setNameDraft(e.target.value)}
                  className="h-8 text-sm"
                />
                <Button
                  variant="secondary"
                  size="xs"
                  onClick={() => void updateCurrentHostSettings({ displayName: nameDraft.trim() })}
                >
                  Save
                </Button>
              </div>
            </div>

            <div
              id={TROUPE_CONNECT_ANCHORS.workspaceFolder}
              className="flex flex-col gap-2 px-4 py-3"
            >
              <label
                htmlFor="troupe-connect-workspace-input"
                className="text-sm font-medium text-foreground"
              >
                Downloaded repositories folder
              </label>
              <span className="text-xs text-muted-foreground">
                When you start a chat on a GitHub repository that is not on this computer yet,
                Troupe downloads it here.
              </span>
              <div className="flex items-center gap-2">
                <Input
                  id="troupe-connect-workspace-input"
                  value={workspaceDraft}
                  onChange={(e) => setWorkspaceDraft(e.target.value)}
                  className="h-8 font-mono text-xs"
                />
                <Button
                  variant="secondary"
                  size="xs"
                  onClick={() =>
                    void updateCurrentHostSettings({
                      workspaceRoot: workspaceDraft.trim()
                    })
                  }
                >
                  Save
                </Button>
              </div>
            </div>
          </>
        )}

        <div id={TROUPE_CONNECT_ANCHORS.serverUrl} className="flex flex-col gap-2 px-4 py-3">
          <label htmlFor="troupe-connect-url-input" className="text-sm font-medium text-foreground">
            Troupe Connect server
          </label>
          <span className="text-xs text-muted-foreground">
            Use the hosted service or point to your own self-hosted Troupe Connect instance.
          </span>
          <div className="flex items-center gap-2">
            <Input
              id="troupe-connect-url-input"
              value={urlDraft}
              onChange={(e) => setUrlDraft(e.target.value)}
              className="h-8 font-mono text-xs"
            />
            <Button
              variant="secondary"
              size="xs"
              disabled={savingConnectUrl}
              onClick={() => void saveConnectUrl(urlDraft)}
            >
              Save
            </Button>
          </div>
        </div>

        {!session && (
          <div className="flex flex-col gap-2 px-4 py-3">
            <label
              htmlFor="troupe-connect-pat-input"
              className="text-sm font-medium text-foreground"
            >
              Sign in with a GitHub token
            </label>
            <span className="text-xs text-muted-foreground">
              For self-hosted servers without a browser OAuth callback configured.
            </span>
            <div className="flex items-center gap-2">
              <Input
                id="troupe-connect-pat-input"
                type="password"
                value={tokenDraft}
                onChange={(e) => setTokenDraft(e.target.value)}
                placeholder="ghp_..."
                className="h-8 font-mono text-xs"
              />
              <Button
                variant="secondary"
                size="xs"
                disabled={!tokenDraft.trim() || loading || savingConnectUrl}
                onClick={() => {
                  const tok = tokenDraft.trim()
                  setTokenDraft('')
                  void signInDevOrToken({ githubToken: tok })
                }}
              >
                Sign in
              </Button>
            </div>
          </div>
        )}
      </SettingsDisclosure>
    </div>
  )
}

export function TroupeConnectSection(): React.JSX.Element {
  return (
    <SettingsSection id={TROUPE_CONNECT_PAGE_ID}>
      <TroupeConnectSettings />
    </SettingsSection>
  )
}
