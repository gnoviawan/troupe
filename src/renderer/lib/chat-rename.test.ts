import { beforeEach, describe, expect, it, vi } from 'vitest'

const rename = vi.hoisted(() => vi.fn())
const toastError = vi.hoisted(() => vi.fn())
vi.mock('@/lib/acp-api', () => ({ acpRenameChat: (...args: unknown[]) => rename(...args) }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('sonner', () => ({ toast: { error: toastError } }))

import { mockSessionIndexEntry } from '@/lib/test-utils/acp'
import { useAcpStore } from '@/stores/acp-store'
import { renameChat } from './chat-rename'

function deferred() {
  let resolve!: () => void
  let reject!: (error: Error) => void
  const promise = new Promise<void>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const title = (): string | undefined =>
  useAcpStore.getState().sessionIndex.find((entry) => entry.id === 'q')?.title

describe('renameChat', () => {
  beforeEach(() => {
    rename.mockReset()
    toastError.mockReset()
    useAcpStore.setState({
      sessions: {},
      sessionIndex: [mockSessionIndexEntry({ id: 'q', title: 'A', kind: 'quick' })]
    })
  })

  it('does nothing for a blank or unchanged title', () => {
    renameChat('q', '   ', 'A')
    renameChat('q', 'A', 'A')
    expect(rename).not.toHaveBeenCalled()
  })

  it('renames a project chat too, in the index and the open session', () => {
    rename.mockResolvedValue({ title: 'Login fix' })
    useAcpStore.setState({
      sessionIndex: [mockSessionIndexEntry({ id: 'p', title: 'Agent title' })],
      sessions: { p: { id: 'p', title: 'Agent title' } as never }
    })
    renameChat('p', '  Login fix ', 'Agent title')
    expect(rename).toHaveBeenCalledWith('p', 'Login fix')
    const state = useAcpStore.getState()
    expect(state.sessionIndex[0]?.title).toBe('Login fix')
    expect(state.sessions.p?.title).toBe('Login fix')
  })

  it('shows the title the host stored once it answers', async () => {
    rename.mockResolvedValue('Trimmed by host')
    renameChat('q', 'B'.repeat(200), 'A')
    await vi.waitFor(() => expect(title()).toBe('Trimmed by host'))
  })

  it('compares an edit with the shown title but rolls back to the stored one', async () => {
    renameChat('q', 'Plans', 'A', 'Plans')
    expect(rename).not.toHaveBeenCalled()
    rename.mockRejectedValue(new Error('no'))
    renameChat('q', 'New', 'A', 'Plans')
    expect(title()).toBe('New')
    await vi.waitFor(() => expect(title()).toBe('A'))
  })

  it("marks a pending title as the user's own and puts the old flag back on refusal", async () => {
    const entry = () => useAcpStore.getState().sessionIndex.find((e) => e.id === 'q')
    rename.mockRejectedValue(new Error('no'))
    renameChat('q', 'Untitled Chat 2', 'A')
    expect(entry()?.localAlias).toBe(true)
    await vi.waitFor(() => expect(title()).toBe('A'))
    expect(entry()?.localAlias).toBeUndefined()
  })

  it('keeps the alias flag of a stored rename that a refused newer one goes back to', async () => {
    const first = deferred()
    const second = deferred()
    rename.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    renameChat('q', 'Untitled Chat 2', 'A')
    renameChat('q', 'C', 'Untitled Chat 2')
    first.resolve()
    await first.promise
    second.reject(new Error('no'))
    await vi.waitFor(() => expect(title()).toBe('Untitled Chat 2'))
    expect(useAcpStore.getState().sessionIndex[0]?.localAlias).toBe(true)
  })

  it('rolls back to the old title when the host refuses', async () => {
    rename.mockRejectedValue(new Error('no'))
    renameChat('q', 'B', 'A')
    expect(title()).toBe('B')
    await vi.waitFor(() => expect(title()).toBe('A'))
    expect(toastError).toHaveBeenCalled()
  })

  it('does not let an older failure undo a newer rename', async () => {
    const first = deferred()
    const second = deferred()
    rename.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    renameChat('q', 'B', 'A')
    renameChat('q', 'C', 'B')
    first.reject(new Error('no'))
    await vi.waitFor(() => expect(toastError).toHaveBeenCalled())
    expect(title()).toBe('C')
    second.resolve()
    await second.promise
    expect(title()).toBe('C')
  })

  it('rolls a newer failure back to the last title the host stored', async () => {
    const first = deferred()
    const second = deferred()
    rename.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    renameChat('q', 'B', 'A')
    renameChat('q', 'C', 'B')
    first.resolve()
    await first.promise
    second.reject(new Error('no'))
    await vi.waitFor(() => expect(title()).toBe('B'))
  })
})
