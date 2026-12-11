import { renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => {
  const project = {
    activeProjectId: 'p1' as string | null,
    projects: [{ id: 'p1', path: '/work/p1' }] as { id: string; path: string }[],
    isLoaded: true,
    selectProject: () => {}
  }
  const acp = { agentConfigs: [{ id: 'c1' }], selectedAgentConfigId: 'c1', sessions: {} }
  const workspace = { activePaneId: 'pane-1', showAgentLauncher: () => {} }
  const store = <T extends object>(state: T) =>
    Object.assign((sel: (s: T) => unknown) => sel(state), { getState: () => state })
  return {
    project,
    acp,
    workspace,
    store,
    intent: null as Record<string, unknown> | null,
    toastError: vi.fn(),
    write: vi.fn(async () => ({ success: true })),
    saveIntent: vi.fn(() => true)
  }
})

vi.mock('sonner', () => ({ toast: { error: h.toastError } }))
vi.mock('@/components/agents/launcher/launch-chat', () => ({ launchChat: vi.fn() }))
vi.mock('@/lib/api', () => ({ persistenceApi: { write: h.write } }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: () => false }))
vi.mock('@/lib/web-auth-gate', () => ({ useWebAuthGateOk: () => true }))
vi.mock('@/lib/troupe-connect/launch-handoff', () => ({
  popPendingLaunchForActiveHost: () => h.intent,
  provisionGithubRepoForLaunch: vi.fn(),
  resolveLaunchProject: (projects: { id: string; path: string }[]) =>
    projects[0] ? { projectId: projects[0].id, projectPath: projects[0].path } : null
}))
vi.mock('@/lib/troupe-connect/store', () => ({
  isCrossHostLaunchIntentExpired: () => true,
  saveCrossHostLaunchIntent: h.saveIntent,
  useTroupeConnectStore: { getState: () => ({ initialize: async () => {} }) }
}))
vi.mock('@/stores/project-store', () => ({ useProjectStore: h.store(h.project) }))
vi.mock('@/stores/acp-store', () => ({ useAcpStore: h.store(h.acp) }))
vi.mock('@/stores/workspace-store', () => ({ useWorkspaceStore: h.store(h.workspace) }))

import { useTroupeConnectBoot } from './use-troupe-connect-boot'

const BASE = 'The chat launch timed out and was not started.'
const CONTEXT = [{ type: 'text', text: 'note context' }]

function expiredIntent(promptText: string, contextBlocks?: unknown[]) {
  return { hostId: 'h1', promptText, contextBlocks, configId: 'c1', createdAtMs: 0 }
}

async function toastFor(intent: Record<string, unknown>): Promise<string> {
  h.intent = intent
  renderHook(() => useTroupeConnectBoot())
  await waitFor(() => expect(h.toastError).toHaveBeenCalledTimes(1))
  return h.toastError.mock.calls[0][0] as string
}

describe('expired cross-computer launch toast', () => {
  beforeEach(() => {
    h.toastError.mockClear()
    h.write.mockClear()
    h.saveIntent.mockClear()
    h.project.projects = [{ id: 'p1', path: '/work/p1' }]
  })

  it('says the prompt was kept when its text went back into the composer', async () => {
    expect(await toastFor(expiredIntent('fix the bug'))).toBe(`${BASE} Your prompt was kept.`)
    expect(h.write).toHaveBeenCalledWith('last-launch-draft/p1', 'fix the bug')
  })

  it('does not claim anything was kept for an empty prompt', async () => {
    expect(await toastFor(expiredIntent('   '))).toBe(BASE)
    expect(h.write).not.toHaveBeenCalled()
  })

  it('says attached context was not kept, since the composer holds only text', async () => {
    expect(await toastFor(expiredIntent('fix the bug', CONTEXT))).toBe(
      `${BASE} Your prompt was kept, but its attached context was not; add it again.`
    )
    expect(await toastForFresh(expiredIntent('', CONTEXT))).toBe(
      `${BASE} Its attached context could not be kept; add it again.`
    )
  })

  it('does not claim the prompt was kept when no project can hold it', async () => {
    h.project.projects = []
    expect(await toastFor(expiredIntent('fix the bug'))).toBe(BASE)
    expect(h.saveIntent).not.toHaveBeenCalled()
  })
})

async function toastForFresh(intent: Record<string, unknown>): Promise<string> {
  h.toastError.mockClear()
  return toastFor(intent)
}
