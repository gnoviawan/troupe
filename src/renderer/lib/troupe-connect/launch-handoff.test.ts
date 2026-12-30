import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { switchHost, ensureRepo } = vi.hoisted(() => ({
  switchHost: vi.fn(),
  ensureRepo: vi.fn()
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/host-context', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/host-context')>()),
  switchHost
}))
vi.mock('./host-calls', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./host-calls')>()),
  ensureGithubRepoOnActiveHost: ensureRepo
}))

import { projectSwitch } from '@/lib/project-switch/coordinator'
import { useProjectStore } from '@/stores/project-store'
import { useWorkspaceStore } from '@/stores/workspace-store'
import {
  consumeConnectSessionFragment,
  hasConnectSession,
  loadPersistedConnectSession,
  savePersistedConnectSession
} from './client'
import {
  handoffLaunchToComputer,
  launchBaseBranch,
  paneInVisibleTree,
  provisionSelectedComposerRepo,
  resolveLaunchProject
} from './launch-handoff'
import {
  CROSS_HOST_LAUNCH_TTL_MS,
  type CrossHostLaunchIntent,
  isCrossHostLaunchIntentExpired,
  saveCrossHostLaunchIntent,
  takeCrossHostLaunchIntent,
  useTroupeConnectStore
} from './store'

const repo = {
  fullName: 'acme/other',
  owner: 'acme',
  name: 'other',
  defaultBranch: 'main',
  private: false,
  description: null
}

beforeEach(() => {
  vi.clearAllMocks()
  useTroupeConnectStore.setState({
    session: null,
    composerTargetHostId: null,
    composerTargetRepo: null
  })
})

afterEach(() => {
  vi.restoreAllMocks()
  savePersistedConnectSession(null)
  globalThis.sessionStorage?.clear()
})

describe('Connect session persistence', () => {
  it('keeps a consumed OAuth session in memory when localStorage refuses the write', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('QuotaExceededError')
    })
    window.history.replaceState(null, '', '/#connect_session=tcs_private_1')

    const consumed = consumeConnectSessionFragment()

    expect(consumed?.sessionToken).toBe('tcs_private_1')
    expect(window.location.hash).toBe('')
    expect(loadPersistedConnectSession()?.sessionToken).toBe('tcs_private_1')
    expect(hasConnectSession()).toBe(true)

    savePersistedConnectSession(null)
    expect(hasConnectSession()).toBe(false)
  })
})

describe('cross-computer launch intents', () => {
  const intent = (over: Partial<CrossHostLaunchIntent> = {}): CrossHostLaunchIntent => ({
    targetHostId: 'host-2',
    repoFullName: null,
    baseBranch: null,
    createWorktree: false,
    promptText: 'fix the bug',
    configId: null,
    createdAtMs: Date.now(),
    ...over
  })

  it('returns an expired intent so its prompt can be restored, instead of dropping it', () => {
    const stale = intent({ createdAtMs: Date.now() - CROSS_HOST_LAUNCH_TTL_MS - 1 })
    expect(saveCrossHostLaunchIntent(stale)).toBe(true)

    const taken = takeCrossHostLaunchIntent('host-2')

    expect(taken?.promptText).toBe('fix the bug')
    expect(taken && isCrossHostLaunchIntentExpired(taken)).toBe(true)
    expect(takeCrossHostLaunchIntent('host-2')).toBeNull()
  })

  it('carries resolved conversation context blocks to the destination', () => {
    const contextBlocks = [
      { type: 'text' as const, text: '<conversation>transcript</conversation>' }
    ]

    expect(
      handoffLaunchToComputer({
        targetHostId: 'host-2',
        baseBranch: null,
        createWorktree: false,
        promptText: 'summarise (chat)',
        contextBlocks,
        configId: null
      })
    ).toBe(true)

    expect(switchHost).toHaveBeenCalledWith('host-2')
    expect(takeCrossHostLaunchIntent('host-2')?.contextBlocks).toEqual(contextBlocks)
  })

  it("hands off a target repository with its own default branch, not the source project's", () => {
    useTroupeConnectStore.setState({ composerTargetRepo: repo })

    handoffLaunchToComputer({
      targetHostId: 'host-2',
      baseBranch: 'feature-a',
      createWorktree: true,
      promptText: 'go',
      configId: null
    })

    expect(takeCrossHostLaunchIntent('host-2')).toMatchObject({
      repoFullName: 'acme/other',
      baseBranch: 'main'
    })
  })
})

describe('launch branch and project resolution', () => {
  it('uses the picked branch only without a target repository', () => {
    expect(launchBaseBranch(null, 'feature-a')).toBe('feature-a')
    expect(launchBaseBranch(repo, 'feature-a')).toBe('main')
  })

  it('clones the selected repository with its default branch', async () => {
    useProjectStore.setState({ projects: [{ id: 'pb', name: 'other', path: '/b' }] } as never)
    useTroupeConnectStore.setState({ composerTargetRepo: repo })
    ensureRepo.mockResolvedValueOnce({ projectId: 'pb', projectPath: '/b', cloned: true })

    await provisionSelectedComposerRepo()

    expect(ensureRepo).toHaveBeenCalledWith(
      expect.objectContaining({ repoFullName: 'acme/other', baseBranch: 'main' })
    )
  })

  it('keeps a repository the user picked while the previous one downloaded', async () => {
    useProjectStore.setState({ projects: [{ id: 'pb', name: 'other', path: '/b' }] } as never)
    useTroupeConnectStore.setState({ composerTargetRepo: repo })
    const newer = { ...repo, fullName: 'acme/third', name: 'third' }
    ensureRepo.mockImplementationOnce(async () => {
      useTroupeConnectStore.getState().setComposerTargetRepo(newer)
      return { projectId: 'pb', projectPath: '/b', cloned: true }
    })

    await provisionSelectedComposerRepo()

    expect(useTroupeConnectStore.getState().composerTargetRepo).toBe(newer)
  })

  it('consumes the selection it downloaded', async () => {
    useProjectStore.setState({ projects: [{ id: 'pb', name: 'other', path: '/b' }] } as never)
    useTroupeConnectStore.setState({ composerTargetRepo: repo })
    ensureRepo.mockResolvedValueOnce({ projectId: 'pb', projectPath: '/b', cloned: true })

    await provisionSelectedComposerRepo()

    expect(useTroupeConnectStore.getState().composerTargetRepo).toBeNull()
  })

  it("returns only once the target project's workspace tree is on screen", async () => {
    vi.spyOn(projectSwitch, 'isBound').mockReturnValue(true)
    useWorkspaceStore.setState({ activeProjectId: 'pa' } as never)
    useProjectStore.setState({
      activeProjectId: 'pa',
      projects: [{ id: 'pb', name: 'other', path: '/b' }]
    } as never)
    useTroupeConnectStore.setState({ composerTargetRepo: repo })
    ensureRepo.mockResolvedValueOnce({ projectId: 'pb', projectPath: '/b', cloned: true })

    let done = false
    const pending = provisionSelectedComposerRepo().then(() => {
      done = true
    })
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(done).toBe(false)

    useWorkspaceStore.setState({ activeProjectId: 'pb' } as never)
    await pending
    expect(done).toBe(true)
  })

  it('resolves a pane captured before a project switch against the new tree', () => {
    useWorkspaceStore.setState({
      root: { type: 'leaf', id: 'pane-b', tabs: [], activeTabId: null }
    } as never)
    expect(paneInVisibleTree('pane-a')).toBeUndefined()
    expect(paneInVisibleTree('pane-b')).toBe('pane-b')
    expect(paneInVisibleTree(undefined)).toBeUndefined()
  })

  it('takes the project ID and path from the same project', () => {
    const projects = [
      { id: 'a', path: '/a' },
      { id: 'b', path: undefined }
    ]
    expect(resolveLaunchProject(projects, 'b')).toEqual({ projectId: 'a', projectPath: '/a' })
    expect(resolveLaunchProject(projects, 'a')).toEqual({ projectId: 'a', projectPath: '/a' })
    expect(resolveLaunchProject([{ id: 'b', path: undefined }], 'b')).toBeNull()
  })
})
