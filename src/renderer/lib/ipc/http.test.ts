import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AcpTransportError } from '../acp-transport/types'
import { __resetCommandEngineForTesting } from '../command-engine'
import { __resetCommandJournalForTesting } from '../command-journal'
import { __resetHostAuthenticationForTesting } from '../host-context'
import { runIpcCommand } from './http'

vi.mock('../log-api', () => ({ logFrontendError: vi.fn() }))

describe('runIpcCommand transport/preflight failure mapping', () => {
  beforeEach(() => {
    __resetHostAuthenticationForTesting()
    __resetCommandEngineForTesting()
    __resetCommandJournalForTesting()
    sessionStorage.clear()
  })

  afterEach(() => {
    __resetHostAuthenticationForTesting()
    __resetCommandEngineForTesting()
    __resetCommandJournalForTesting()
    sessionStorage.clear()
  })

  it.each([
    ['closed', 'preflight socket closed'],
    ['timeout', 'preflight request timed out']
  ] as const)('maps AcpTransportError(%s) to literal NETWORK_ERROR', async (code, message) => {
    const result = await runIpcCommand<void>({
      kind: 'git_create_branch',
      entityKey: 'repo:main',
      delaysMs: [],
      send: async () => {
        throw new AcpTransportError(code, message)
      }
    })
    expect(result).toEqual({
      success: false,
      code: 'NETWORK_ERROR',
      error: message
    })
  })
})
