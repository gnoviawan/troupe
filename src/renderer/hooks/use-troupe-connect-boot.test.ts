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
    saveIntent: vi.fn(() => true),
    expired: true,
    provision: vi.fn(),
    announce: vi.fn()
  }
})

vi.mock('sonner', () => ({ toast: { error: h.toastError } }))
vi.mock('@/components/agents/launcher/launch-chat', () => ({ launchChat: vi.fn() }))
vi.mock('@/hooks/use-connect-account-watch', () => ({ useConnectAccountWatch: () => {} }))
vi.mock('@/lib/api', () => ({ persistenceApi: { write: h.write } }))
vi.mock('@/lib/copy-text', () => ({ copyText: vi.fn(async () => true) }))
vi.mock('@/lib/launch-draft-recovery', () => ({ announceRecoveredLaunchDraft: h.announce }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: () => false }))
vi.mock('@/lib/web-auth-gate', () => ({ useWebAuthGateOk: () => true }))
vi.mock('@/lib/troupe-connect/launch-handoff', () => ({
  popPendingLaunchForActiveHost: () => h.intent,
  provisionGithubRepoForLaunch: h.provision,
  resolveLaunchProject: (projects: { id: string; path: string }[]) =>
    projects[0] ? { projectId: projects[0].id, projectPath: projects[0].path } : null
}))
vi.mock('@/lib/troupe-connect/store', () => ({
  isCrossHostLaunchIntentExpired: () => h.expired,
  saveCrossHostLaunchIntent: h.saveIntent,
  useTroupeConnectStore: { getState: () => ({ initialize: async () => {} }) }
}))
vi.mock('@/stores/project-store', () => ({ useProjectStore: h.store(h.project) }))
vi.mock('@/stores/acp-store', () => ({ useAcpStore: h.store(h.acp) }))
vi.mock('@/stores/workspace-store', () => ({ useWorkspaceStore: h.store(h.workspace) }))

import { useTroupeConnectBoot } from './use-troupe-connect-boot'

const BASE = 'The chat launch timed out and was not started.'
const COPY_HINT = 'Your prompt could not be saved; use Copy prompt to keep it.'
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
    h.saveIntent.mockReset()
    h.saveIntent.mockReturnValue(true)
    h.write.mockReset()
    h.write.mockResolvedValue({ success: true })
    h.provision.mockReset()
    h.announce.mockClear()
    h.expired = true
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

  it('does not claim the prompt was kept when no project can hold it, and offers a copy', async () => {
    h.project.projects = []
    expect(await toastFor(expiredIntent('fix the bug'))).toBe(`${BASE} ${COPY_HINT}`)
    expect(h.saveIntent).not.toHaveBeenCalled()
    expect(h.toastError.mock.calls[0][1]?.action?.label).toBe('Copy prompt')
  })

  it('hands the recovered prompt to the mounted launcher of the active pane', async () => {
    await toastFor(expiredIntent('fix the bug'))
    expect(h.announce).toHaveBeenCalledWith({
      projectId: 'p1',
      paneId: 'pane-1',
      text: 'fix the bug'
    })
  })

  it('does not claim the prompt was kept when the draft write reports failure', async () => {
    h.write.mockResolvedValue({ success: false })
    expect(await toastFor(expiredIntent('fix the bug'))).toBe(`${BASE} ${COPY_HINT}`)
    expect(h.announce).not.toHaveBeenCalled()
    expect(h.toastError.mock.calls[0][1]?.action?.label).toBe('Copy prompt')
  })

  it('never writes a repository-targeted prompt over the fallback project draft', async () => {
    expect(await toastFor({ ...expiredIntent('work on repo B'), repoFullName: 'acme/b' })).toBe(
      `${BASE} ${COPY_HINT}`
    )
    expect(h.write).not.toHaveBeenCalled()
    expect(h.saveIntent).not.toHaveBeenCalled()
  })
})

describe('failed cross-computer launch recovery', () => {
  beforeEach(() => {
    h.toastError.mockClear()
    h.write.mockReset()
    h.write.mockResolvedValue({ success: true })
    h.saveIntent.mockReset()
    h.saveIntent.mockReturnValue(true)
    h.provision.mockReset()
    h.expired = false
    h.project.projects = [{ id: 'p1', path: '/work/p1' }]
  })

  it('does not re-queue a failed repository launch, so later changes cannot retry the clone', async () => {
    h.provision.mockRejectedValue(new Error('clone failed'))
    h.intent = { ...expiredIntent('work on repo B'), repoFullName: 'acme/b' }
    const { rerender } = renderHook(() => useTroupeConnectBoot())
    await waitFor(() => expect(h.toastError).toHaveBeenCalledTimes(1))
    expect(h.toastError.mock.calls[0][0]).toBe(`clone failed ${COPY_HINT}`)
    expect(h.toastError.mock.calls[0][1]?.action?.label).toBe('Copy prompt')
    expect(h.write).not.toHaveBeenCalled()
    expect(h.saveIntent).not.toHaveBeenCalled()

    h.project.projects = [...h.project.projects, { id: 'p2', path: '/work/p2' }]
    rerender()
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(h.provision).toHaveBeenCalledTimes(1)
    expect(h.toastError).toHaveBeenCalledTimes(1)
  })

  it('re-queues a launch that is not ready yet: no project to run in', async () => {
    h.project.projects = []
    const intent = expiredIntent('fix the bug')
    expect(await toastFor(intent)).toBe(
      'Select a GitHub repository or open a folder on this computer first.'
    )
    expect(h.saveIntent).toHaveBeenCalledWith(intent)
  })
})

async function toastForFresh(intent: Record<string, unknown>): Promise<string> {
  h.toastError.mockClear()
  return toastFor(intent)
}
