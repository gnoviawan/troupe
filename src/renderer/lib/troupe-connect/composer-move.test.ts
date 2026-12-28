import { PersistenceKeys } from '@shared/types/persistence.types'
import { renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({
  active: 'laptop',
  isTauri: false,
  stored: new Map<string, string>(),
  failWrites: false,
  switchHost: vi.fn(),
  announce: vi.fn(),
  selectProject: vi.fn(),
  showAgentLauncher: vi.fn(),
  openLauncher: vi.fn(),
  toast: { error: vi.fn(), info: vi.fn() },
  projects: [] as { id: string; name: string; path: string }[]
}))

vi.mock('sonner', () => ({ toast: h.toast }))
vi.mock('@/lib/api', () => ({
  persistenceApi: {
    read: async (key: string) => ({ success: true, data: h.stored.get(key) }),
    write: async (key: string, value: string) => {
      if (h.failWrites) return { success: false }
      h.stored.set(key, value)
      return { success: true }
    },
    delete: async (key: string) => {
      h.stored.delete(key)
      return { success: true }
    }
  }
}))
vi.mock('@/lib/host-context', () => ({
  getActiveHostId: () => h.active,
  switchHost: h.switchHost
}))
vi.mock('@/lib/launch-draft-recovery', async (original) => ({
  ...(await original<typeof import('@/lib/launch-draft-recovery')>()),
  announceRecoveredLaunchDraft: h.announce
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: () => h.isTauri }))
vi.mock('@/stores/project-store', () => ({
  useProjectStore: {
    getState: () => ({
      projects: h.projects,
      activeProjectId: 'p-a',
      selectProject: h.selectProject
    })
  }
}))
vi.mock('@/stores/quick-chat-store', () => ({
  useQuickChatStore: { getState: () => ({ openLauncher: h.openLauncher }) }
}))
vi.mock('@/stores/workspace-store', () => ({
  useWorkspaceStore: {
    getState: () => ({ activePaneId: 'pane-1', showAgentLauncher: h.showAgentLauncher })
  }
}))
vi.mock('./launch-handoff', () => ({
  resolveLaunchProject: (projects: { id: string }[]) =>
    projects[0] ? { projectId: projects[0].id } : null,
  waitForVisibleProject: async () => true
}))

import { FILE_TOKEN_START } from '@/lib/skill-tokens'
import {
  _resetComposerMoveForTesting,
  landComposerMove,
  openComputerFromComposer,
  useLiveComposerDraft,
  withoutMovedDraft
} from './composer-move'

const HERE = PersistenceKeys.lastLaunchDraft('laptop-project')

/** Types `text` on the laptop and picks the cloud computer, whose page then loads. */
async function pickCloud(text: string, hasAttachments = false, projectName = 'beta') {
  renderHook(() => useLiveComposerDraft(HERE, text, hasAttachments))
  await openComputerFromComposer({
    hostId: 'cloud',
    fromName: 'My Laptop',
    draftKey: HERE,
    projectName
  })
  const move = sessionStorage.getItem('troupe.composerMove')
  _resetComposerMoveForTesting()
  if (move) sessionStorage.setItem('troupe.composerMove', move)
}

beforeEach(() => {
  _resetComposerMoveForTesting()
  vi.clearAllMocks()
  h.active = 'laptop'
  h.isTauri = false
  h.failWrites = false
  h.stored.clear()
  h.projects = [
    { id: 'p-a', name: 'alpha', path: '/w/alpha' },
    { id: 'p-b', name: 'beta', path: '/w/beta' }
  ]
})

describe('picking a computer under a composer', () => {
  it('opens New chat of the same project there with the message', async () => {
    await pickCloud('ship it')
    expect(h.switchHost).toHaveBeenCalledWith('cloud')
    expect(h.stored.get(HERE)).toBe('ship it')

    h.active = 'cloud'
    await landComposerMove()

    expect(h.selectProject).toHaveBeenCalledWith('p-b')
    expect(h.showAgentLauncher).toHaveBeenCalledWith('pane-1')
    expect(h.stored.get(PersistenceKeys.lastLaunchDraft('p-b'))).toBe('ship it')
    expect(h.announce).toHaveBeenCalledWith({
      projectId: 'p-b',
      paneId: 'pane-1',
      text: 'ship it'
    })
  })

  it('puts the message after the one that waits there', async () => {
    h.stored.set(PersistenceKeys.lastLaunchDraft('p-b'), 'not sent yet')
    await pickCloud('ship it')
    h.active = 'cloud'
    await landComposerMove()

    expect(h.stored.get(PersistenceKeys.lastLaunchDraft('p-b'))).toBe('not sent yet\n\nship it')
  })

  it('opens the quick chat launcher on a computer without a project', async () => {
    h.projects = []
    await pickCloud('ship it')
    h.active = 'cloud'
    await landComposerMove()

    expect(h.openLauncher).toHaveBeenCalled()
    expect(h.stored.get(PersistenceKeys.lastLaunchDraft('__unassigned__'))).toBe('ship it')
  })

  it('empties the composer it was written in only after the message landed', async () => {
    await pickCloud('ship it')
    expect(withoutMovedDraft(HERE, 'ship it')).toBe('ship it')

    h.active = 'cloud'
    await landComposerMove()
    h.active = 'laptop'

    expect(withoutMovedDraft(HERE, 'ship it, edited since')).toBe('ship it, edited since')
    expect(withoutMovedDraft(HERE, 'ship it')).toBe('')
    expect(h.stored.has(HERE)).toBe(false)
    expect(withoutMovedDraft(HERE, 'ship it')).toBe('ship it')
  })

  it('keeps the message when the user goes back before the computer answers', async () => {
    await pickCloud('ship it')
    await landComposerMove()
    h.active = 'cloud'
    await landComposerMove()

    expect(h.showAgentLauncher).not.toHaveBeenCalled()
    h.active = 'laptop'
    expect(withoutMovedDraft(HERE, 'ship it')).toBe('ship it')
  })

  it('keeps the message where it was written when it cannot be saved there', async () => {
    await pickCloud('ship it')
    h.active = 'cloud'
    h.failWrites = true
    await landComposerMove()

    expect(h.toast.error).toHaveBeenCalledWith(
      'Could not bring your message along. It is still on My Laptop.'
    )
    h.active = 'laptop'
    expect(withoutMovedDraft(HERE, 'ship it')).toBe('ship it')
  })

  it.each([
    ['an attachment', 'ship it', true],
    ['a file mention', `see ${FILE_TOKEN_START}`, false]
  ])('leaves a message with %s where it was written and says so', async (_name, text, attached) => {
    await pickCloud(text, attached)
    h.active = 'cloud'
    await landComposerMove()

    expect(h.showAgentLauncher).toHaveBeenCalled()
    expect(h.stored.has(PersistenceKeys.lastLaunchDraft('p-b'))).toBe(false)
    expect(h.toast.info.mock.calls[0][0]).toBe('Your message stayed on My Laptop')
    h.active = 'laptop'
    expect(withoutMovedDraft(HERE, text)).toBe(text)
  })

  it('stays on this computer in the desktop app', async () => {
    h.isTauri = true
    await pickCloud('ship it')

    expect(h.switchHost).not.toHaveBeenCalled()
    expect(h.toast.error).toHaveBeenCalled()
  })
})
