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

import { useProjectStore } from '@/stores/project-store'
import {
  consumeConnectSessionFragment,
  hasConnectSession,
  loadPersistedConnectSession,
  savePersistedConnectSession
} from './client'
import {
  handoffLaunchToComputer,
  launchBaseBranch,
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
