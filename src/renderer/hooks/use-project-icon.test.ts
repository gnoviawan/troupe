import { renderHook, waitFor } from '@testing-library/react'
import { act } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { resetProjectCustomIconsForTest, setProjectCustomIcon } from '@/lib/project-custom-icons'
import { mockProject } from '@/lib/test-utils/store'
import { useProjectStore } from '@/stores/project-store'
import { customIconUpdate, useProjectIcon } from './use-project-icon'

const { mockGetProjectIcon, mockLogFrontendError, mockPersistence } = vi.hoisted(() => ({
  mockGetProjectIcon: vi.fn(),
  mockLogFrontendError: vi.fn(),
  mockPersistence: {
    read: vi.fn(),
    write: vi.fn(),
    delete: vi.fn(),
    watchShared: vi.fn()
  }
}))

vi.mock('@/lib/api', () => ({
  gitApi: { getProjectIcon: mockGetProjectIcon },
  persistenceApi: mockPersistence
}))
vi.mock('@/lib/log-api', () => ({
  logFrontendError: mockLogFrontendError
}))

const ICON = {
  dataUri: 'data:image/png;base64,QUJD',
  mime: 'image/png',
  source: 'file' as const
}

function seed(projects: ReturnType<typeof mockProject>[]): void {
  useProjectStore.setState({
    projects,
    groups: [],
    activeProjectId: projects[0]?.id ?? '',
    isLoaded: true
  })
}

/** A promise the test resolves by hand — models an in-flight backend resolve. */
function deferred<T>() {
  let resolve!: (v: T) => void
  let reject!: (e: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

describe('useProjectIcon', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    resetProjectCustomIconsForTest()
    // No custom icon stored on the host unless a test says so.
    mockPersistence.read.mockResolvedValue({ success: false, code: 'FILE_NOT_FOUND', error: '' })
    mockPersistence.write.mockResolvedValue({ success: true, data: undefined })
    mockPersistence.delete.mockResolvedValue({ success: true, data: undefined })
    mockPersistence.watchShared.mockReturnValue(() => undefined)
    seed([])
  })

  it('resolves every project that has a path and stamps fetchedAt', async () => {
    mockGetProjectIcon.mockResolvedValue(ICON)
    seed([
      mockProject({ id: 'a', path: '/repo/a' }),
      mockProject({ id: 'b', path: '/repo/b' }),
      mockProject({ id: 'c', path: undefined }) // no path → skipped
    ])
    renderHook(() => useProjectIcon())

    await waitFor(() => {
      const [a, b, c] = useProjectStore.getState().projects
      expect(a.icon?.dataUri).toBe(ICON.dataUri)
      expect(b.icon?.dataUri).toBe(ICON.dataUri)
      expect(c.icon).toBeUndefined()
    })
    expect(mockGetProjectIcon).toHaveBeenCalledTimes(2)
    expect(mockGetProjectIcon).toHaveBeenCalledWith('/repo/a')
    expect(mockGetProjectIcon).toHaveBeenCalledWith('/repo/b')
    const stamped = useProjectStore.getState().projects[0].icon?.fetchedAt
    expect(typeof stamped).toBe('number')
  })

  it('skips re-resolving a freshly fetched icon (<24 h)', async () => {
    const fresh = { ...ICON, fetchedAt: Date.now() - 60_000 }
    seed([mockProject({ id: 'a', path: '/repo/a', icon: fresh })])
    renderHook(() => useProjectIcon())
    // Give the effect a beat — nothing should be requested.
    await Promise.resolve()
    expect(mockGetProjectIcon).not.toHaveBeenCalled()
    expect(useProjectStore.getState().projects[0].icon).toEqual(fresh)
  })

  it('re-resolves a stale icon (>24 h)', async () => {
    const stale = { ...ICON, fetchedAt: Date.now() - 25 * 60 * 60 * 1000 }
    mockGetProjectIcon.mockResolvedValue({ ...ICON, source: 'remote' as const })
    seed([mockProject({ id: 'a', path: '/repo/a', icon: stale })])
    renderHook(() => useProjectIcon())

    await waitFor(() => {
      expect(useProjectStore.getState().projects[0].icon?.source).toBe('remote')
    })
    expect(mockGetProjectIcon).toHaveBeenCalledWith('/repo/a')
  })

  it('clears the stored icon when the resolver reports null (monogram)', async () => {
    mockGetProjectIcon.mockResolvedValue(null)
    seed([mockProject({ id: 'a', path: '/repo/a', icon: ICON })])
    renderHook(() => useProjectIcon())

    await waitFor(() => {
      expect(useProjectStore.getState().projects[0].icon).toBeUndefined()
    })
  })

  it('retains the existing icon and logs when the transport throws', async () => {
    mockGetProjectIcon.mockRejectedValue(new Error('NETWORK_ERROR'))
    seed([mockProject({ id: 'a', path: '/repo/a', icon: ICON })])
    renderHook(() => useProjectIcon())

    await waitFor(() => {
      expect(mockLogFrontendError).toHaveBeenCalled()
    })
    // A thrown error retains whatever icon is stored — it keeps rendering.
    expect(useProjectStore.getState().projects[0].icon).toEqual(ICON)
    expect(mockLogFrontendError.mock.calls[0][0].source).toBe('useProjectIcon')
  })

  it('discards a stale in-flight result when the project is re-resolved', async () => {
    // First resolve hangs; a path change triggers a second resolve — the
    // earlier completion must NOT overwrite the newer result.
    const first = deferred<typeof ICON | null>()
    const second = deferred<typeof ICON | null>()
    mockGetProjectIcon.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)

    const project = mockProject({ id: 'a', path: '/repo/a' })
    seed([project])
    renderHook(() => useProjectIcon())
    expect(mockGetProjectIcon).toHaveBeenCalledWith('/repo/a')

    // Path change re-triggers resolution (attempt clock keyed on path).
    useProjectStore.setState((s) => ({
      projects: [{ ...s.projects[0], path: '/repo/a2' }]
    }))
    await waitFor(() => expect(mockGetProjectIcon).toHaveBeenCalledWith('/repo/a2'))

    // Newer request wins; the stale first request is then discarded.
    second.resolve(ICON)
    await waitFor(() => {
      expect(useProjectStore.getState().projects[0].icon?.dataUri).toBe(ICON.dataUri)
    })
    first.resolve(null)
    await Promise.resolve()
    expect(useProjectStore.getState().projects[0].icon?.dataUri).toBe(ICON.dataUri)
  })

  it('keeps a slow resolve when another project resolves first', async () => {
    // Regression: a landed icon mutates `projects`, which re-runs the effect.
    // A cleanup-style cancel flag would drop every slower still-in-flight
    // resolve — and the attempt clock would suppress the retry — leaving
    // remote (slower) icons permanently unresolved.
    const slow = deferred<typeof ICON | null>()
    mockGetProjectIcon
      .mockResolvedValueOnce(ICON) // a lands fast (local-file speed)
      .mockReturnValueOnce(slow.promise) // b is still in flight
    seed([mockProject({ id: 'a', path: '/repo/a' }), mockProject({ id: 'b', path: '/repo/b' })])
    renderHook(() => useProjectIcon())

    await waitFor(() => {
      expect(useProjectStore.getState().projects[0].icon?.dataUri).toBe(ICON.dataUri)
    })

    slow.resolve({ ...ICON, source: 'remote' as const })
    await waitFor(() => {
      expect(useProjectStore.getState().projects[1].icon?.source).toBe('remote')
    })
  })

  it('does not re-resolve in a loop after a null result', async () => {
    mockGetProjectIcon.mockResolvedValue(null)
    seed([mockProject({ id: 'a', path: '/repo/a' })])
    renderHook(() => useProjectIcon())

    await waitFor(() => expect(mockGetProjectIcon).toHaveBeenCalledTimes(1))
    // An unrelated store change re-runs the effect; the in-memory attempt
    // clock must suppress a second backend call for the same path.
    useProjectStore.setState((s) => ({
      projects: [{ ...s.projects[0], name: 'renamed' }]
    }))
    await Promise.resolve()
    expect(mockGetProjectIcon).toHaveBeenCalledTimes(1)
  })

  it('never resolves over a custom icon stored on the device while the shared key is unread', async () => {
    mockGetProjectIcon.mockResolvedValue(ICON)
    mockPersistence.read.mockReturnValue(new Promise(() => undefined))
    const custom = {
      dataUri: 'data:image/png;base64,Q1VTVE9N',
      mime: 'image/png',
      source: 'custom' as const
    }
    seed([mockProject({ id: 'a', path: '/repo/a', icon: custom })])
    renderHook(() => useProjectIcon())
    await waitFor(() => expect(mockPersistence.read).toHaveBeenCalled())
    await Promise.resolve()
    expect(mockGetProjectIcon).not.toHaveBeenCalled()
    expect(useProjectStore.getState().projects[0].icon).toEqual(custom)
  })

  it('mirrors the shared custom icon over a resolved one and stops resolving', async () => {
    mockGetProjectIcon.mockResolvedValue(ICON)
    mockPersistence.read.mockResolvedValue({
      success: true,
      data: { dataUri: 'data:image/png;base64,U0hBUkVE', mime: 'image/png', source: 'custom' }
    })
    seed([mockProject({ id: 'a', path: '/repo/a', icon: { ...ICON, fetchedAt: Date.now() } })])
    renderHook(() => useProjectIcon())
    await waitFor(() => {
      const icon = useProjectStore.getState().projects[0].icon
      expect(icon?.source).toBe('custom')
      expect(icon?.dataUri).toBe('data:image/png;base64,U0hBUkVE')
    })
    expect(mockGetProjectIcon).not.toHaveBeenCalled()
  })

  it('drops a resolve that lands after a custom icon was set', async () => {
    const pending = deferred<typeof ICON>()
    mockGetProjectIcon.mockReturnValue(pending.promise)
    seed([mockProject({ id: 'a', path: '/repo/a' })])
    renderHook(() => useProjectIcon())
    await waitFor(() => expect(mockGetProjectIcon).toHaveBeenCalledTimes(1))
    const custom = {
      dataUri: 'data:image/png;base64,TkVX',
      mime: 'image/png',
      source: 'custom' as const
    }
    await act(async () => {
      expect(await setProjectCustomIcon('a', custom)).toBeNull()
    })
    await waitFor(() => expect(useProjectStore.getState().projects[0].icon?.source).toBe('custom'))
    await act(async () => {
      pending.resolve(ICON)
      await pending.promise
    })
    expect(useProjectStore.getState().projects[0].icon?.dataUri).toBe(custom.dataUri)
  })

  it('Reset to default clears the custom icon and resolves the default again', async () => {
    mockGetProjectIcon.mockResolvedValue(ICON)
    mockPersistence.read.mockResolvedValue({
      success: true,
      data: { dataUri: 'data:image/png;base64,Q1VTVE9N', mime: 'image/png', source: 'custom' }
    })
    seed([mockProject({ id: 'a', path: '/repo/a' })])
    renderHook(() => useProjectIcon())
    await waitFor(() => expect(useProjectStore.getState().projects[0].icon?.source).toBe('custom'))
    await act(async () => {
      expect(await setProjectCustomIcon('a', null)).toBeNull()
    })
    expect(mockPersistence.delete).toHaveBeenCalledWith('project-icons/a')
    await waitFor(() => {
      const icon = useProjectStore.getState().projects[0].icon
      expect(icon?.source).toBe('file')
      expect(icon?.dataUri).toBe(ICON.dataUri)
    })
    expect(mockGetProjectIcon).toHaveBeenCalledWith('/repo/a')
  })

  it('applies a custom icon another device saves through the shared key watch', async () => {
    const listeners = new Map<string, (change: { exists: boolean; data?: unknown }) => void>()
    mockPersistence.watchShared.mockImplementation((key: string, listener) => {
      listeners.set(key, listener)
      return () => undefined
    })
    mockGetProjectIcon.mockResolvedValue(null)
    seed([mockProject({ id: 'a', path: '/repo/a' })])
    renderHook(() => useProjectIcon())
    await waitFor(() => expect(listeners.has('project-icons/a')).toBe(true))
    act(() => {
      listeners.get('project-icons/a')?.({
        exists: true,
        data: { dataUri: 'data:image/png;base64,UkVNT1RF', mime: 'image/png', source: 'custom' }
      })
    })
    await waitFor(() =>
      expect(useProjectStore.getState().projects[0].icon?.dataUri).toBe(
        'data:image/png;base64,UkVNT1RF'
      )
    )
  })
})

describe('customIconUpdate', () => {
  const custom = {
    dataUri: 'data:image/png;base64,QQ==',
    mime: 'image/png',
    source: 'custom' as const
  }

  it('changes nothing while the key is unread', () => {
    expect(customIconUpdate({ icon: custom }, undefined)).toBeNull()
    expect(customIconUpdate({ icon: undefined }, undefined)).toBeNull()
  })

  it('stores a custom icon the project does not show yet', () => {
    expect(customIconUpdate({ icon: ICON }, custom)).toBe(custom)
    expect(customIconUpdate({ icon: custom }, custom)).toBeNull()
  })

  it('clears only a custom icon when the key is gone', () => {
    expect(customIconUpdate({ icon: custom }, null)).toBe('clear')
    expect(customIconUpdate({ icon: ICON }, null)).toBeNull()
  })
})
