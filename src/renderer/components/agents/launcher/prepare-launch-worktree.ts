import { toast } from 'sonner'
import { logFrontendError } from '@/lib/log-api'
import { randomUUID } from '@/lib/uuid'
import { worktreeApi } from '@/lib/worktree-api'
import { reconcileProjectWorktrees, worktreeKey } from '@/lib/worktree-reconciler'
import { useProjectStore } from '@/stores/project-store'
import { useWorktreeProgressStore } from '@/stores/worktree-progress-store'

/**
 * Workspace chip mode selected in the launcher context strip: the current
 * checkout, an already-listed worktree, or a new chat worktree.
 */
export type LaunchIsolationMode = 'current' | 'existing' | 'worktree'

/** What the composer persists: an existing-worktree launch is a read, so it
 * persists as the current checkout and never pins a worktree preference. */
export function persistedIsolationMode(mode: LaunchIsolationMode): 'current' | 'worktree' {
  return mode === 'worktree' ? 'worktree' : 'current'
}

/**
 * The isolation a launch uses once its project is known. An Existing-worktree
 * pick names a worktree of the project the launcher opened on; when the launch
 * moves to another project (a Troupe Connect repository the composer just
 * provisioned), that pick does not apply and the launch runs in the target
 * project's checkout instead.
 */
export function launchIsolationForProject(
  mode: LaunchIsolationMode,
  pickedForProjectId: string | null,
  launchProjectId: string
): LaunchIsolationMode {
  if (mode === 'existing' && pickedForProjectId !== launchProjectId) return 'current'
  return mode
}

export interface PrepareLaunchWorktreeInput {
  isolationMode: LaunchIsolationMode
  /** Needed for `'worktree'`; an `'existing'` launch is a read and ignores it. */
  canUseWorktree?: boolean
  baseBranch?: string | null
  projectRoot: string
  projectId: string
  /** `Worktree.id` of the listed worktree an `'existing'` launch runs in. */
  existingWorktreeId?: string | null
  /**
   * Correlation id for the in-timeline worktree-creation progress card. When
   * set, git's `worktree add` stderr lines stream into
   * `useWorktreeProgressStore` (Tauri event / web NDJSON stream), and the
   * card's `copying`/`complete` phases are driven from here.
   */
  progressId?: string
  /**
   * Name the new branch `chat/<slug>` (and the worktree folder `<slug>`)
   * instead of a random id, e.g. `issue-15-fix-the-crash` for an issue's
   * Start working. Must already be a valid slug (`a-z0-9` runs joined by `-`).
   */
  branchSlug?: string
}

export interface PrepareLaunchWorktreeResult {
  launchCwd: string
  worktreePath?: string
  worktreeBranch?: string
}

/**
 * The listed worktree an Existing-worktree launch runs in. A read: no network,
 * no reconcile, no progress card and no Workspace-switcher pick write.
 */
function resolveExistingWorktree(
  projectId: string,
  worktreeId: string | null | undefined
): PrepareLaunchWorktreeResult {
  const worktree = useProjectStore
    .getState()
    .projects.find((p) => p.id === projectId)
    ?.worktrees?.find((w) => w.id === worktreeId)
  if (!worktree || worktree.outsideProjectRoot === true) {
    throw new Error('That worktree is no longer available.')
  }
  return {
    launchCwd: worktree.path,
    worktreePath: worktree.path,
    worktreeBranch: worktree.branch
  }
}

/**
 * Create and register a launch worktree when New worktree is selected, or
 * resolve the listed worktree when Existing worktree is selected. Current
 * checkout mode returns the project root unchanged.
 *
 * CAP-3: the isolated worktree exists before the chat opens so the agent cwd
 * is the worktree path from the first turn. Branch is `chat/{id}`
 * (deterministic, id-scoped), or `chat/{branchSlug}` when the caller names it. Collision-retry appends `-2` once.
 */
export async function prepareLaunchWorktree(
  input: PrepareLaunchWorktreeInput
): Promise<PrepareLaunchWorktreeResult> {
  const { isolationMode, canUseWorktree, baseBranch, projectRoot, projectId } = input
  if (isolationMode === 'existing') {
    return resolveExistingWorktree(projectId, input.existingWorktreeId)
  }
  if (isolationMode !== 'worktree' || !canUseWorktree) {
    return { launchCwd: projectRoot }
  }
  if (!baseBranch) {
    throw new Error('Pick a base branch for the worktree')
  }

  const progressId = input.progressId
  const progressStore = progressId ? useWorktreeProgressStore.getState() : null

  const chatId = input.branchSlug || randomUUID().slice(0, 8)
  const branchName = `chat/${chatId}`
  if (progressId) progressStore?.begin(progressId, branchName)
  const createResult = await worktreeApi.create({
    projectPath: projectRoot,
    name: chatId,
    branch: branchName,
    isNewBranch: true,
    startRef: baseBranch,
    progressId,
    onProgress: progressStore?.handleEvent
  })
  let worktreePathResult: string | null =
    createResult.success && createResult.data ? createResult.data.path : null
  let createWarning: string | undefined =
    createResult.success && createResult.data ? createResult.data.warning : undefined
  let worktreeBranchResult: string = branchName
  if (!worktreePathResult) {
    const failCode = createResult.success ? 'UNKNOWN' : createResult.code
    if (
      failCode === 'WORKTREE_EXISTS' ||
      failCode === 'BRANCH_EXISTS' ||
      failCode === 'BRANCH_ALREADY_HAS_WORKTREE'
    ) {
      // Collision-retry: append `-2` suffix once (stale state from a
      // prior crashed run). Never deadlock — a second collision surfaces
      // an error.
      // A named slug is reused by every Start on the same item, so its retry
      // takes a short random suffix; a random id only collides on stale state.
      const suffix = input.branchSlug ? randomUUID().slice(0, 4) : '2'
      const retryId = `${chatId}-${suffix}`
      const retryBranch = `${branchName}-${suffix}`
      void logFrontendError({
        level: 'warn',
        source: 'agentLauncher.worktreeCreate',
        message: `collision on ${branchName}, retrying as ${retryBranch}`
      })
      // Fresh `begin` resets the card (branch label + step states) for the
      // collision retry; the failed first attempt's lines are discarded.
      if (progressId) progressStore?.begin(progressId, retryBranch)
      const retryResult = await worktreeApi.create({
        projectPath: projectRoot,
        name: retryId,
        branch: retryBranch,
        isNewBranch: true,
        startRef: baseBranch,
        progressId,
        onProgress: progressStore?.handleEvent
      })
      if (retryResult.success && retryResult.data) {
        worktreePathResult = retryResult.data.path
        createWarning = retryResult.data.warning
        worktreeBranchResult = retryBranch
      } else {
        const retryCode = retryResult.success ? 'UNKNOWN' : retryResult.code
        const retryErr = retryResult.success ? 'unknown' : retryResult.error
        void logFrontendError({
          level: 'warn',
          source: 'agentLauncher.worktreeCreate',
          message: `worktree create retry failed name=${retryId} code=${retryCode} branch=${retryBranch}: ${retryErr}`
        })
        if (progressId) {
          progressStore?.finish(progressId, `Worktree creation failed: ${retryErr}`)
        }
        throw new Error(`Worktree creation failed: ${retryErr}`)
      }
    } else {
      const createErr = createResult.success ? 'unknown' : createResult.error
      void logFrontendError({
        level: 'warn',
        source: 'agentLauncher.worktreeCreate',
        message: `worktree create failed name=${chatId} code=${failCode} branch=${branchName}: ${createErr}`
      })
      if (progressId) {
        progressStore?.finish(progressId, `Worktree creation failed: ${createErr}`)
      }
      throw new Error(`Worktree creation failed: ${createErr}`)
    }
  }

  if (!worktreePathResult) {
    return { launchCwd: projectRoot }
  }
  if (createWarning) {
    toast.warning('Worktree created with warnings', { description: createWarning })
  }

  // CAP-5: carry over untracked files listed in `.worktree-include`.
  // Symlink/path-escape/already-present defenses run on the host.
  // Best-effort: a copy failure must not orphan the freshly created
  // worktree + branch — log and continue launching into it.
  // The host first links the folders the project shares with its worktrees: a
  // file copied into one would make it a real folder, and the link never comes.
  if (progressId) progressStore?.appendLine(progressId, 'Copying .worktree-include files…')
  try {
    const project = useProjectStore.getState().projects.find((p) => p.id === projectId)
    const includeResult = await worktreeApi.copyIncludeFiles(
      projectRoot,
      worktreePathResult,
      project?.symlinkDirs ?? []
    )
    if (!includeResult.success) {
      void logFrontendError({
        level: 'warn',
        source: 'agentLauncher.worktreeInclude',
        message: `copyIncludeFiles failed: ${includeResult.success ? '' : includeResult.error}`
      })
    } else if (includeResult.data) {
      // Boundary log (info-level): not an error, so console.info is
      // appropriate (logFrontendError is error/warn only).
      console.info(
        `[agentLauncher.worktreeInclude] carry-over ran=${includeResult.data.ran} copied=${includeResult.data.copied} skipped=${includeResult.data.skipped.length}`
      )
    }
  } catch (includeErr) {
    void logFrontendError({
      level: 'warn',
      source: 'agentLauncher.worktreeInclude',
      message: `copyIncludeFiles threw: ${includeErr instanceof Error ? includeErr.message : String(includeErr)}`
    })
  }

  // Register the just-created worktree through the single-flight reconciler
  // (the only writer of `project.worktrees`) so it is listed immediately (no
  // 60s reconciler wait). Launching never changes the Workspace-switcher pick.
  // Best-effort: a failure logs a warn and the chat still opens below.
  try {
    await reconcileProjectWorktrees(projectId)
    const projectStore = useProjectStore.getState()
    const resultKey = worktreeKey(worktreePathResult)
    const stored = projectStore.projects
      .find((p) => p.id === projectId)
      ?.worktrees?.find((w) => worktreeKey(w.path) === resultKey)
    if (stored) {
      // Branch names are logged at debug level only.
      console.debug(
        `[agentLauncher.worktreeRegister] registered branch=${worktreeBranchResult} path=${worktreePathResult}`
      )
    } else {
      void logFrontendError({
        level: 'warn',
        source: 'agentLauncher.worktreeRegister',
        message: `created worktree not found after reconcile path=${worktreePathResult}`
      })
    }
  } catch (registerErr) {
    void logFrontendError({
      level: 'warn',
      source: 'agentLauncher.worktreeRegister',
      message: `register failed: ${registerErr instanceof Error ? registerErr.message : String(registerErr)}`
    })
  }

  if (progressId) progressStore?.finish(progressId)

  return {
    launchCwd: worktreePathResult,
    worktreePath: worktreePathResult,
    worktreeBranch: worktreeBranchResult
  }
}
