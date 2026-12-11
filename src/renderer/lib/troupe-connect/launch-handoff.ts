/**
 * Composer launch handoff for Troupe Connect (`#2386`):
 *
 * 1. Cross-computer launch: when the user picks another linked computer in the
 *    Composer strip, stashes a short-lived `CrossHostLaunchIntent` in
 *    `sessionStorage` and switches the active host (`switchHost`). Once the
 *    destination host authenticates and agents load, `consumePendingCrossHostLaunch`
 *    provisions the selected GitHub repo (if any) and starts the chat.
 * 2. Auto-clone ("Download & start"): when the user picks an uncloned GitHub
 *    repository on the current computer, mints a 1-hour single-repo ephemeral
 *    GitHub token from Troupe Connect and calls `projects.ensure_repo` over the
 *    encrypted `/ws` channel so zero credentials touch disk or `.git/config`.
 */

import type {
  EnsureGithubRepoReply,
  EphemeralGithubCloneToken
} from '@shared/types/generated/protocol'
import { toast } from 'sonner'
import type { ContentBlock } from '@/lib/acp-api'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import { logFrontendError } from '@/lib/log-api'
import { projectSwitch } from '@/lib/project-switch/coordinator'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useProjectStore } from '@/stores/project-store'
import { findPaneById, useWorkspaceStore } from '@/stores/workspace-store'
import type { Project } from '@/types/project'
import { mintRepoCloneToken } from './client'
import { ensureGithubRepoOnActiveHost } from './host-calls'
import {
  type CrossHostLaunchIntent,
  saveCrossHostLaunchIntent,
  takeCrossHostLaunchIntent,
  useTroupeConnectStore
} from './store'

const SOURCE = 'troupe-connect.launchHandoff'

function log(level: 'info' | 'warn' | 'error', message: string): void {
  void logFrontendError({ level, source: SOURCE, message })
}

/** Resolves the current host ID (either remote `activeHostId` or linked local `hostStatus.hostId`). */
export function resolveCurrentConnectHostId(): string {
  const active = getActiveHostId()
  if (active !== 'local') return active
  return useTroupeConnectStore.getState().hostStatus?.hostId ?? 'local'
}

/** True when Composer's selected computer differs from the currently connected host. */
export function resolveDifferentTargetHostId(): string | null {
  const { composerTargetHostId, hostStatus } = useTroupeConnectStore.getState()
  if (!composerTargetHostId) return null
  const active = getActiveHostId()
  if (composerTargetHostId === active) return null
  if (hostStatus?.hostId && composerTargetHostId === hostStatus.hostId) return null
  return composerTargetHostId
}

/**
 * The base branch a launch uses. The composer's branch picker lists the open
 * project's branches, so with a GitHub target repo selected its pick belongs
 * to another repository; the target's default branch applies instead.
 */
export function launchBaseBranch(
  targetRepo: { defaultBranch: string } | null,
  pickedBaseBranch: string | null
): string | null {
  if (targetRepo) return targetRepo.defaultBranch || null
  return pickedBaseBranch
}

/**
 * The project a resumed cross-computer launch runs in: the active project when
 * it has a folder, else the first project with one. ID and path always come
 * from the same project.
 */
export function resolveLaunchProject(
  projects: readonly Pick<Project, 'id' | 'path'>[],
  activeProjectId: string | null
): { projectId: string; projectPath: string } | null {
  const active = projects.find((p) => p.id === activeProjectId && p.path)
  const chosen = active ?? projects.find((p) => p.path)
  if (!chosen?.path) return null
  return { projectId: chosen.id, projectPath: chosen.path }
}

async function waitForProjectListed(projectId: string, timeoutMs = 2000): Promise<boolean> {
  if (useProjectStore.getState().projects.some((p) => p.id === projectId)) {
    return true
  }
  return new Promise((resolve) => {
    const unsub = useProjectStore.subscribe((state) => {
      if (state.projects.some((p) => p.id === projectId)) {
        clearTimeout(timer)
        unsub()
        resolve(true)
      }
    })
    const timer = setTimeout(() => {
      unsub()
      resolve(false)
    }, timeoutMs)
  })
}

/**
 * Waits until the workspace shows `projectId`'s tree. Selecting a project only
 * records the intent; the tree commits later, and a launch that opens its chat
 * tab before then would target the previous project's panes. Resolves `false`
 * on timeout, or when the selection moves elsewhere (another pick, a rollback).
 */
export async function waitForVisibleProject(
  projectId: string,
  timeoutMs = 10_000
): Promise<boolean> {
  const visible = (): boolean => useWorkspaceStore.getState().activeProjectId === projectId
  if (visible()) return true
  // No mounted workspace: nothing will commit a tree, so there is nothing to wait for.
  if (!projectSwitch.isBound()) return false
  return new Promise((resolve) => {
    const finish = (result: boolean): void => {
      clearTimeout(timer)
      unsubWorkspace()
      unsubProject()
      resolve(result)
    }
    const unsubWorkspace = useWorkspaceStore.subscribe(() => {
      if (visible()) finish(true)
    })
    const unsubProject = useProjectStore.subscribe((state) => {
      if (state.activeProjectId !== projectId) finish(false)
    })
    const timer = setTimeout(() => finish(false), timeoutMs)
  })
}

/**
 * The pane a launch opens its chat in, resolved against the tree that is on
 * screen now: a pane captured before a project switch is gone from the new
 * tree, so the launch falls back to that tree's active pane.
 */
export function paneInVisibleTree(paneId: string | undefined): string | undefined {
  if (!paneId) return undefined
  const pane = findPaneById(useWorkspaceStore.getState().root, paneId)
  return pane?.type === 'leaf' ? paneId : undefined
}

/**
 * Provisions a GitHub repo on the active host (`~/Troupe/<owner>/<repo>`),
 * minting a 1-hour single-repo ephemeral GitHub clone token if signed into
 * Troupe Connect. Selects the registered project in `useProjectStore`.
 */
export async function provisionGithubRepoForLaunch(input: {
  repoFullName: string
  baseBranch?: string | null
}): Promise<EnsureGithubRepoReply> {
  const state = useTroupeConnectStore.getState()
  let ephemeralCloneToken: EphemeralGithubCloneToken | undefined
  let cloneBaseUrl: string | undefined

  if (state.session) {
    try {
      const minted = await mintRepoCloneToken(state.session, input.repoFullName)
      ephemeralCloneToken = minted.token
      cloneBaseUrl = minted.cloneBaseUrl
    } catch (err) {
      log(
        'warn',
        `Could not mint ephemeral clone token for ${input.repoFullName}, proceeding unauthenticated: ${
          err instanceof Error ? err.message : String(err)
        }`
      )
    }
  }

  log('info', `Ensuring GitHub repository ${input.repoFullName} on active host`)
  const reply = await ensureGithubRepoOnActiveHost({
    repoFullName: input.repoFullName,
    baseBranch: input.baseBranch ?? undefined,
    createWorktree: false,
    ephemeralCloneToken,
    cloneBaseUrl
  })

  await waitForProjectListed(reply.projectId)
  useProjectStore.getState().selectProject(reply.projectId)
  if (!(await waitForVisibleProject(reply.projectId)) && projectSwitch.isBound()) {
    log('warn', `Workspace for project ${reply.projectId} did not open before the launch`)
  }
  log(
    'info',
    `Repository ${input.repoFullName} ready as project ${reply.projectId} (cloned=${reply.cloned})`
  )
  return reply
}

/**
 * Provisions `composerTargetRepo` if one is selected in `useTroupeConnectStore`,
 * clearing the selection once the project is registered.
 */
export async function provisionSelectedComposerRepo(): Promise<EnsureGithubRepoReply | null> {
  const { composerTargetRepo } = useTroupeConnectStore.getState()
  if (!composerTargetRepo) return null
  const reply = await provisionGithubRepoForLaunch({
    repoFullName: composerTargetRepo.fullName,
    baseBranch: launchBaseBranch(composerTargetRepo, null)
  })
  // The picker stays usable while the repository downloads: consume only the
  // selection this launch used, never one the user made meanwhile.
  const store = useTroupeConnectStore.getState()
  if (store.composerTargetRepo === composerTargetRepo) store.setComposerTargetRepo(null)
  return reply
}

/**
 * Saves a cross-computer launch intent in `sessionStorage` and switches the
 * browser/client to `targetHostId`. Returns `false` (leaving composer draft
 * intact) when the handoff cannot proceed on this surface.
 */
export function handoffLaunchToComputer(input: {
  targetHostId: string
  baseBranch: string | null
  createWorktree: boolean
  promptText: string
  displayPromptText?: string
  contextBlocks?: ContentBlock[]
  configId: string | null
  hasAttachments?: boolean
}): boolean {
  if (isTauriContext()) {
    toast.error(
      'Open Troupe Web (app.usetroupe.dev) to launch a chat on another remote computer; Tauri desktop runs local sessions.'
    )
    return false
  }
  if (input.hasAttachments) {
    toast.error(
      'Switch to the destination computer before attaching local files so attachments are not lost.'
    )
    return false
  }
  const { composerTargetRepo, setComposerTargetHostId, setComposerTargetRepo } =
    useTroupeConnectStore.getState()
  const intent: CrossHostLaunchIntent = {
    targetHostId: input.targetHostId,
    repoFullName: composerTargetRepo?.fullName ?? null,
    baseBranch: launchBaseBranch(composerTargetRepo, input.baseBranch),
    createWorktree: input.createWorktree,
    promptText: input.promptText,
    ...(input.displayPromptText !== undefined
      ? { displayPromptText: input.displayPromptText }
      : {}),
    ...(input.contextBlocks && input.contextBlocks.length > 0
      ? { contextBlocks: input.contextBlocks }
      : {}),
    configId: input.configId,
    createdAtMs: Date.now()
  }
  if (!saveCrossHostLaunchIntent(intent)) {
    log(
      'warn',
      `Could not persist cross-host launch intent in sessionStorage for target ${input.targetHostId}`
    )
    toast.error(
      'Could not hand off your prompt to the selected computer because browser session storage is unavailable.'
    )
    return false
  }
  setComposerTargetHostId(null)
  setComposerTargetRepo(null)
  log(
    'info',
    `Handing off chat launch to linked computer ${input.targetHostId} (repo=${intent.repoFullName ?? 'active'})`
  )
  switchHost(input.targetHostId)
  return true
}

/** Pops any pending cross-host launch intent targeted at the active host. */
export function popPendingLaunchForActiveHost(): CrossHostLaunchIntent | null {
  const active = getActiveHostId()
  if (!active || active === 'local') return null
  return takeCrossHostLaunchIntent(active)
}
