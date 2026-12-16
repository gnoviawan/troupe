import { useEffect, useState } from 'react'
import { GitBranch, Lock, Monitor, RefreshCw } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { WebTokenGateScreen } from '@/components/WebTokenGateScreen'
import { switchHost } from '@/lib/host-context'
import { isFleetLoading, useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { SettingsCard, SettingsGroup } from '../SettingsGroup'
import { SettingsNotice } from '../SettingsNotice'
import { humanFleetStatus, planSummaryLabel } from './troupe-connect-copy'

/** The computer list before its first read (Rune `first_run_fleet::FLEET_LOADING`). */
export const FLEET_LOADING = 'Loading your computers…'

export function HostedFleetLobby(): React.JSX.Element {
  const {
    initialized,
    loading,
    connectUrl,
    meta,
    session,
    entitlement,
    fleetHosts,
    fleetReadFor,
    pendingRequests,
    githubRepos,
    error,
    quotaExceeded,
    initialize,
    refresh,
    signOut,
    approvePendingHost,
    removeFleetHost
  } = useTroupeConnectStore()

  const [approvalCodes, setApprovalCodes] = useState<Record<string, string>>({})
  const hasSession = Boolean(session)

  useEffect(() => {
    void initialize()
  }, [initialize])

  useEffect(() => {
    if (!hasSession) return
    const timer = window.setInterval(() => {
      void useTroupeConnectStore.getState().refresh()
    }, 5000)
    return () => window.clearInterval(timer)
  }, [hasSession])

  const maxHosts = entitlement?.maxHosts ?? meta?.defaultMaxHosts ?? 3
  const activeCount = entitlement?.activeHosts ?? fleetHosts.length
  const planName = entitlement?.plan ?? 'free'
  const login = session?.user?.githubLogin ?? 'you'
  const firstOnlineId = fleetHosts.find((h) => h.online)?.hostId ?? null
  const isDefaultConnectUrl = connectUrl === 'https://connect.usetroupe.dev'
  const fleetLoading = isFleetLoading({ session, fleetHosts, fleetReadFor })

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

  if (!session) {
    return <WebTokenGateScreen />
  }

  return (
    <div
      className="fixed inset-0 overflow-y-auto bg-background px-6 py-10"
      data-testid="hosted-fleet-lobby"
    >
      <div className="mx-auto flex w-full max-w-2xl flex-col gap-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-col gap-1">
            <h1 className="text-lg font-semibold text-foreground">Troupe Connect</h1>
            <p className="text-xs text-muted-foreground">
              Pick an online computer to open its workspace, or link a computer below.
            </p>
          </div>
          <div className="flex items-center gap-2">
            <Button
              variant="secondary"
              size="xs"
              disabled={loading}
              onClick={() => {
                void refresh()
              }}
            >
              {loading ? (
                <Spinner size={12} decorative className="mr-1.5" />
              ) : (
                <RefreshCw className="mr-1.5 size-3" />
              )}
              Refresh
            </Button>
            <Button
              variant="ghost"
              size="xs"
              onClick={() => {
                void signOut()
              }}
            >
              Sign out
            </Button>
          </div>
        </div>

        <SettingsGroup
          title="Account"
          meta={
            session && (!fleetLoading || entitlement)
              ? planSummaryLabel(planName, activeCount, maxHosts)
              : undefined
          }
        >
          <SettingsCard>
            <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
              <div className="flex items-center gap-2">
                <span className="size-1.5 rounded-full bg-success" aria-hidden="true" />
                <span className="text-sm font-medium text-foreground">@{login}</span>
              </div>
              <span className="font-mono text-xs text-muted-foreground">{connectUrl}</span>
            </div>
          </SettingsCard>
          {quotaExceeded && (
            <SettingsNotice tone="warning">
              Computer limit reached ({quotaExceeded.activeHosts} of {quotaExceeded.maxHosts}).{' '}
              {quotaExceeded.message}
            </SettingsNotice>
          )}
          {error && !quotaExceeded && <SettingsNotice tone="danger">{error}</SettingsNotice>}
        </SettingsGroup>

        {pendingRequests.length > 0 && (
          <SettingsGroup
            title="Waiting for approval"
            description="Enter the 6-digit verification code shown on your server terminal."
          >
            <SettingsCard>
              {pendingRequests.map((req) => {
                const draft = approvalCodes[req.requestId] ?? ''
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
                        value={draft}
                        onChange={(e) =>
                          setApprovalCodes((prev) => ({
                            ...prev,
                            [req.requestId]: e.target.value.replace(/\D+/g, '').slice(0, 6)
                          }))
                        }
                        placeholder="6-digit code"
                        aria-label={`Verification code for ${req.displayName}`}
                        className="h-7 w-32 font-mono text-xs tracking-widest placeholder:tracking-normal"
                      />
                      <Button
                        variant="secondary"
                        size="xs"
                        disabled={draft.length !== 6 || loading}
                        onClick={() => {
                          void approvePendingHost(req.requestId, draft)
                        }}
                      >
                        Approve
                      </Button>
                    </div>
                  </div>
                )
              })}
            </SettingsCard>
          </SettingsGroup>
        )}

        <SettingsGroup
          title="Your computers"
          description="Computers linked to your GitHub account appear here automatically."
          meta={fleetLoading ? undefined : `${fleetHosts.length} of ${maxHosts}`}
        >
          <SettingsCard>
            {fleetLoading ? (
              <div
                className="flex items-center gap-2 px-4 py-4 text-xs text-muted-foreground"
                role="status"
                data-testid="hosted-fleet-lobby-fleet-loading"
              >
                <Spinner size={14} decorative />
                <span>{FLEET_LOADING}</span>
              </div>
            ) : fleetHosts.length === 0 ? (
              <div className="flex flex-col gap-3 px-4 py-4">
                <span className="text-sm font-medium text-foreground">No computers linked yet</span>
                <div className="flex flex-col gap-2 text-xs text-muted-foreground">
                  <p>
                    <strong className="font-medium text-foreground">1. Troupe Desktop:</strong> Open{' '}
                    <span className="text-foreground">Settings → Troupe Connect</span>
                    {!isDefaultConnectUrl ? (
                      <>
                        , set server under <span className="text-foreground">Advanced options</span>{' '}
                        to <code className="font-mono text-foreground">{connectUrl}</code>
                      </>
                    ) : null}
                    , sign in with GitHub, and turn on{' '}
                    <span className="text-foreground">Include this computer in Troupe Connect</span>
                    .
                  </p>
                  <p>
                    <strong className="font-medium text-foreground">
                      2. Headless VPS / Linux:
                    </strong>{' '}
                    Run this command on your server, then open the link it prints:
                  </p>
                  <pre className="overflow-x-auto rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-[11px] text-foreground">
                    {`troupe-server connect${isDefaultConnectUrl ? '' : ` --url ${connectUrl}`}`}
                  </pre>
                </div>
              </div>
            ) : (
              fleetHosts.map((host) => {
                const statusWord = humanFleetStatus(host)
                const isPrimary = host.hostId === firstOnlineId
                return (
                  <div
                    key={host.hostId}
                    className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <Monitor className="size-4 shrink-0 text-muted-foreground" />
                      <div className="flex min-w-0 flex-col gap-0.5">
                        <span className="truncate text-sm font-medium text-foreground">
                          {host.displayName}
                        </span>
                        <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                          <span
                            className={cn(
                              'size-1.5 rounded-full',
                              host.online ? 'bg-success' : 'bg-muted-foreground'
                            )}
                            aria-hidden="true"
                          />
                          <span>{statusWord}</span>
                          {host.repos.length > 0 && (
                            <span>
                              · {host.repos.length}{' '}
                              {host.repos.length === 1 ? 'project' : 'projects'}
                            </span>
                          )}
                        </span>
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        variant={isPrimary ? 'default' : 'secondary'}
                        size="xs"
                        disabled={!host.online}
                        onClick={() => switchHost(host.hostId)}
                      >
                        Open
                      </Button>
                      <Button
                        variant="ghost"
                        size="xs"
                        onClick={() => {
                          void removeFleetHost(host.hostId)
                        }}
                      >
                        Disconnect
                      </Button>
                    </div>
                  </div>
                )
              })
            )}
          </SettingsCard>
        </SettingsGroup>

        {githubRepos.length > 0 && (
          <SettingsGroup
            title="Accessible GitHub repositories"
            description="Available in the chat composer once you open any connected computer above."
            meta={`${githubRepos.length} repos`}
          >
            <SettingsCard>
              {githubRepos.slice(0, 8).map((repo) => (
                <div
                  key={repo.fullName}
                  className="flex items-center justify-between gap-3 px-4 py-2.5"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    {repo.private ? (
                      <Lock className="size-3.5 shrink-0 text-muted-foreground" />
                    ) : (
                      <GitBranch className="size-3.5 shrink-0 text-muted-foreground" />
                    )}
                    <span className="truncate text-xs font-medium text-foreground">
                      {repo.fullName}
                    </span>
                  </div>
                  <span className="shrink-0 font-mono text-[11px] text-muted-foreground">
                    {repo.defaultBranch}
                  </span>
                </div>
              ))}
            </SettingsCard>
          </SettingsGroup>
        )}
      </div>
    </div>
  )
}
