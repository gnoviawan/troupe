import { afterEach, describe, expect, it, vi } from 'vitest'
import { AcpTransportError } from '@/lib/acp-transport/types'
import { ensureGithubRepoOnActiveHost } from './host-calls'

const { mockCallHostWs, mockPostJsonOnce } = vi.hoisted(() => ({
  mockCallHostWs: vi.fn<(type: string, payload?: Record<string, unknown>) => Promise<unknown>>(),
  mockPostJsonOnce: vi.fn()
}))

vi.mock('@/lib/acp-transport', () => ({
  getAcpTransport: () => ({ callHostWs: mockCallHostWs })
}))

vi.mock('@/lib/ipc/http', () => ({
  getJson: vi.fn(),
  postJsonOnce: mockPostJsonOnce
}))

afterEach(() => {
  mockCallHostWs.mockReset()
  mockPostJsonOnce.mockReset()
})

describe('ensureGithubRepoOnActiveHost', () => {
  it('surfaces a WebSocket timeout without retrying the clone over HTTP', async () => {
    mockCallHostWs.mockRejectedValue(
      new AcpTransportError('timeout', 'Request projects.ensure_repo timed out')
    )

    await expect(
      ensureGithubRepoOnActiveHost({ repoFullName: 'octo/repo', createWorktree: false })
    ).rejects.toThrow(/timed out/)
    expect(mockCallHostWs).toHaveBeenCalledTimes(1)
    expect(mockCallHostWs.mock.calls[0]?.[0]).toBe('projects.ensure_repo')
    expect(mockPostJsonOnce).not.toHaveBeenCalled()
  })
})
