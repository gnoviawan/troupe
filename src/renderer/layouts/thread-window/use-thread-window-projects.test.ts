import type { ProjectListPayload } from '@shared/types/web-projects.types'
import { renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

type Handlers = {
  onState: (list: ProjectListPayload) => void
  onDelta: (list: ProjectListPayload) => void
}

const mocks = vi.hoisted(() => ({
  subscribe: vi.fn(),
  unwatch: vi.fn(),
  loadProjectPrefs: vi.fn(),
  persistProjectPrefs: vi.fn(),
  writeActiveProject: vi.fn(),
  applyRegistryList: vi.fn(),
  gateOk: true,
  handlers: null as Handlers | null
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('@/lib/web-auth-gate', () => ({ useWebAuthGateOk: () => mocks.gateOk }))
vi.mock('@/lib/acp-transport', () => ({
  getAcpTransport: () => ({ watches: { subscribe: mocks.subscribe } })
}))
vi.mock('@/lib/project-prefs', () => ({
  loadProjectPrefs: mocks.loadProjectPrefs,
  persistProjectPrefs: mocks.persistProjectPrefs
}))
vi.mock('@/lib/active-project', () => ({ writeActiveProject: mocks.writeActiveProject }))
vi.mock('@/stores/project-registry-feed', () => ({ applyRegistryList: mocks.applyRegistryList }))

import { useThreadWindowProjects } from './use-thread-window-projects'

const list: ProjectListPayload = {
  projects: [{ id: 'p1', name: 'Alpha', color: 'blue', path: '/repo', isArchived: false }],
  defaultProjectId: 'p1'
} as ProjectListPayload

beforeEach(() => {
  vi.clearAllMocks()
  mocks.gateOk = true
  mocks.handlers = null
  mocks.loadProjectPrefs.mockResolvedValue(true)
  mocks.subscribe.mockImplementation((_topic: string, handlers: Handlers) => {
    mocks.handlers = handlers
    return mocks.unwatch
  })
})

describe('useThreadWindowProjects', () => {
  it('follows the projects watch and writes nothing back', async () => {
    const { unmount } = renderHook(() => useThreadWindowProjects())
    await waitFor(() => expect(mocks.subscribe).toHaveBeenCalledWith('projects', expect.anything()))
    mocks.handlers?.onState(list)
    mocks.handlers?.onDelta(list)
    expect(mocks.applyRegistryList).toHaveBeenCalledTimes(2)
    // No saved selection: the main window owns this device's active project.
    expect(mocks.applyRegistryList).toHaveBeenCalledWith(list, null)
    expect(mocks.persistProjectPrefs).not.toHaveBeenCalled()
    expect(mocks.writeActiveProject).not.toHaveBeenCalled()
    unmount()
    expect(mocks.unwatch).toHaveBeenCalled()
  })

  it('waits for the auth gate before asking for the watch', async () => {
    mocks.gateOk = false
    renderHook(() => useThreadWindowProjects())
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(mocks.subscribe).not.toHaveBeenCalled()
  })

  it('still follows the watch when the prefs cannot be read', async () => {
    mocks.loadProjectPrefs.mockRejectedValue(new Error('offline'))
    renderHook(() => useThreadWindowProjects())
    await waitFor(() => expect(mocks.subscribe).toHaveBeenCalled())
  })
})
