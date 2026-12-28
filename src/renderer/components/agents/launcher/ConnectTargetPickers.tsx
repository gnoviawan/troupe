import { FolderGit2, Monitor } from '@/components/icons'
import { humanFleetStatus } from '@/components/settings/troupe-connect/troupe-connect-copy'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
import { getActiveHostId } from '@/lib/host-context'
import { openComputerFromComposer } from '@/lib/troupe-connect/composer-move'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { useProjectStore } from '@/stores/project-store'
import { ROW_TRIGGER_CLASS, STRIP_MENU_ITEM_CLASS } from './launcher-classes'

const CURRENT_HOST_VALUE = '__this_computer__'
const CURRENT_PROJECT_VALUE = '__current_project__'

function isRepoAlreadyRegistered(
  repoFullName: string,
  projectPaths: readonly (string | undefined)[]
): boolean {
  const needle = `/${repoFullName.toLowerCase()}`
  return projectPaths.some((p) => {
    if (!p) return false
    const normalized = p.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase()
    return normalized.endsWith(needle)
  })
}

export function useHasConnectTargetPickers(): boolean {
  return useTroupeConnectStore(
    (s) =>
      s.fleetHosts.length > 0 ||
      s.githubRepos.length > 0 ||
      s.composerTargetHostId !== null ||
      s.composerTargetRepo !== null
  )
}

/**
 * Antigravity-style connected Computer Picker + GitHub Repository Picker
 * rendered inside `LauncherContextStrip` (`#2386`). Picking a computer opens
 * New chat there and takes the message along (`composer-move`).
 *
 * Uses the exact 24px ghost button geometry (`ROW_TRIGGER_CLASS`) and semantic
 * tokens (`bg-connection`, `text-secondary-foreground`, `bg-muted`) from
 * `DESIGN.md`. When the user selects an uncloned GitHub repository, nothing
 * downloads until first Send (`provisionSelectedComposerRepo`).
 */
export function ConnectTargetPickers({
  draftKey
}: {
  /** Where the composer above saves its draft. */
  draftKey: string | null
}): React.JSX.Element | null {
  const fleetHosts = useTroupeConnectStore((s) => s.fleetHosts)
  const githubRepos = useTroupeConnectStore((s) => s.githubRepos)
  const hostStatus = useTroupeConnectStore((s) => s.hostStatus)
  const composerTargetHostId = useTroupeConnectStore((s) => s.composerTargetHostId)
  const composerTargetRepo = useTroupeConnectStore((s) => s.composerTargetRepo)
  const setComposerTargetRepo = useTroupeConnectStore((s) => s.setComposerTargetRepo)
  const projects = useProjectStore((s) => s.projects)
  const activeProjectId = useProjectStore((s) => s.activeProjectId)

  if (
    fleetHosts.length === 0 &&
    githubRepos.length === 0 &&
    !composerTargetHostId &&
    !composerTargetRepo
  ) {
    return null
  }

  const activeHostId = getActiveHostId()
  const currentResolvedHostId =
    activeHostId !== 'local' ? activeHostId : (hostStatus?.hostId ?? CURRENT_HOST_VALUE)
  const hasCurrentInFleet = fleetHosts.some((h) => h.hostId === currentResolvedHostId)
  const selectedHostValue = composerTargetHostId ?? currentResolvedHostId
  const selectedFleetHost = fleetHosts.find((h) => h.hostId === selectedHostValue)

  const projectPaths = projects.map((p) => p.path)
  const activeProject = projects.find((p) => p.id === activeProjectId)
  const selectedRepoValue = composerTargetRepo?.fullName ?? CURRENT_PROJECT_VALUE
  const selectedRepoCloned = composerTargetRepo
    ? isRepoAlreadyRegistered(composerTargetRepo.fullName, projectPaths)
    : true

  return (
    <>
      {(fleetHosts.length > 0 || Boolean(composerTargetHostId)) && (
        <Select
          value={selectedHostValue}
          onValueChange={(value) => {
            if (value === CURRENT_HOST_VALUE || value === currentResolvedHostId) return
            void openComputerFromComposer({
              hostId: value,
              fromName:
                fleetHosts.find((h) => h.hostId === currentResolvedHostId)?.displayName ??
                hostStatus?.displayName ??
                'This computer',
              draftKey,
              projectName: activeProject?.name ?? null
            })
          }}
        >
          <SelectTrigger
            aria-label="Target computer"
            data-testid="composer-computer-picker"
            className={cn(ROW_TRIGGER_CLASS, 'min-w-0 shrink [&>span]:truncate')}
          >
            <Monitor />
            <span
              aria-hidden="true"
              className={cn(
                'size-1.5 shrink-0 rounded-full',
                selectedFleetHost
                  ? selectedFleetHost.online
                    ? 'bg-connection'
                    : 'bg-muted-foreground/50'
                  : composerTargetHostId
                    ? 'bg-muted-foreground/50'
                    : 'bg-connection'
              )}
            />
            <SelectValue>
              {selectedFleetHost?.displayName ??
                (composerTargetHostId
                  ? composerTargetHostId
                  : (hostStatus?.displayName ?? 'This computer'))}
            </SelectValue>
          </SelectTrigger>
          <SelectContent>
            {!hasCurrentInFleet && (
              <SelectItem value={CURRENT_HOST_VALUE} className={STRIP_MENU_ITEM_CLASS}>
                <span className="inline-flex items-center gap-2">
                  <span
                    aria-hidden="true"
                    className="size-1.5 shrink-0 rounded-full bg-connection"
                  />
                  <span>{hostStatus?.displayName ?? 'This computer'}</span>
                  <span className="text-xs text-muted-foreground">Current</span>
                </span>
              </SelectItem>
            )}
            {composerTargetHostId && !selectedFleetHost && (
              <SelectItem value={composerTargetHostId} className={STRIP_MENU_ITEM_CLASS}>
                <span className="inline-flex items-center gap-2">
                  <span
                    aria-hidden="true"
                    className="size-1.5 shrink-0 rounded-full bg-muted-foreground/50"
                  />
                  <span>{composerTargetHostId}</span>
                  <span className="text-xs text-muted-foreground">Unavailable</span>
                </span>
              </SelectItem>
            )}
            {fleetHosts.map((host) => {
              const statusLabel = humanFleetStatus(host)
              return (
                <SelectItem
                  key={host.hostId}
                  value={host.hostId}
                  disabled={!host.online && host.hostId !== currentResolvedHostId}
                  className={STRIP_MENU_ITEM_CLASS}
                >
                  <span className="inline-flex items-center gap-2">
                    <span
                      aria-hidden="true"
                      className={cn(
                        'size-1.5 shrink-0 rounded-full',
                        host.online ? 'bg-connection' : 'bg-muted-foreground/50'
                      )}
                    />
                    <span>{host.displayName}</span>
                    <span className="text-xs text-muted-foreground">{statusLabel}</span>
                  </span>
                </SelectItem>
              )
            })}
          </SelectContent>
        </Select>
      )}

      {(githubRepos.length > 0 || composerTargetRepo !== null) && (
        <Select
          value={selectedRepoValue}
          onValueChange={(value) => {
            if (value === CURRENT_PROJECT_VALUE) {
              setComposerTargetRepo(null)
              return
            }
            const found = githubRepos.find((r) => r.fullName === value)
            if (found) setComposerTargetRepo(found)
          }}
        >
          <SelectTrigger
            aria-label="GitHub repository"
            data-testid="composer-github-repo-picker"
            className={cn(ROW_TRIGGER_CLASS, 'min-w-0 shrink [&>span]:truncate')}
          >
            <FolderGit2 />
            <SelectValue>
              {composerTargetRepo ? (
                <>
                  {composerTargetRepo.fullName}
                  {!selectedRepoCloned && (
                    <span className="ml-1.5 font-normal text-muted-foreground">
                      · Download &amp; start
                    </span>
                  )}
                </>
              ) : (
                (activeProject?.name ?? 'Select GitHub repo')
              )}
            </SelectValue>
          </SelectTrigger>
          <SelectContent>
            {activeProject && (
              <SelectItem value={CURRENT_PROJECT_VALUE} className={STRIP_MENU_ITEM_CLASS}>
                Current folder ({activeProject.name})
              </SelectItem>
            )}
            {githubRepos.map((repo) => {
              const cloned = isRepoAlreadyRegistered(repo.fullName, projectPaths)
              return (
                <SelectItem
                  key={repo.fullName}
                  value={repo.fullName}
                  className={STRIP_MENU_ITEM_CLASS}
                >
                  <span className="inline-flex items-center gap-2">
                    <span>{repo.fullName}</span>
                    <span className="text-xs text-muted-foreground">
                      {cloned ? 'Ready' : 'Download on start'}
                    </span>
                  </span>
                </SelectItem>
              )
            })}
          </SelectContent>
        </Select>
      )}
    </>
  )
}
