import { describe, expect, it } from 'vitest'
import { mockAcpSession, mockSessionIndexEntry } from '@/lib/test-utils/acp'
import { agentReuseKey } from '@/stores/acp-reuse-keys'
import type { AcpState } from '@/stores/acp-store'
import { sessionAgentDisplayName } from './use-agent-display-name'

const agentConfigs = [{ id: 'cfg-qa', name: 'QA Fake Agent' }] as AcpState['agentConfigs']

function state(overrides: Partial<Parameters<typeof sessionAgentDisplayName>[0]> = {}) {
  return {
    sessions: { s1: mockAcpSession({ id: 's1', agentId: 'agent-1' }) },
    sessionIndex: [],
    configToLiveAgent: {},
    agentConfigs,
    ...overrides
  }
}

describe('sessionAgentDisplayName', () => {
  it('names the agent of a live chat through the reuse map', () => {
    const live = state({ configToLiveAgent: { [agentReuseKey('cfg-qa', '/work')]: 'agent-1' } })
    expect(sessionAgentDisplayName(live, 's1')).toBe('QA Fake Agent')
  })

  it('names the agent of a chat restored after a reload, which has no live agent yet', () => {
    // The restored session keeps its old agentId; nothing maps it in
    // configToLiveAgent until the chat is resumed. The index knows the config.
    const restored = state({
      sessionIndex: [mockSessionIndexEntry({ id: 's1', agentConfigId: 'cfg-qa' })]
    })
    expect(sessionAgentDisplayName(restored, 's1')).toBe('QA Fake Agent')
  })

  it('prefers the live agent over the index when they differ', () => {
    const configs = [
      ...agentConfigs,
      { id: 'cfg-new', name: 'New Agent' }
    ] as AcpState['agentConfigs']
    const switched = state({
      agentConfigs: configs,
      configToLiveAgent: { [agentReuseKey('cfg-new', '/work')]: 'agent-1' },
      sessionIndex: [mockSessionIndexEntry({ id: 's1', agentConfigId: 'cfg-qa' })]
    })
    expect(sessionAgentDisplayName(switched, 's1')).toBe('New Agent')
  })

  it('names a chat that has an index entry but no session record yet', () => {
    const indexOnly = state({
      sessions: {},
      sessionIndex: [mockSessionIndexEntry({ id: 's1', agentConfigId: 'cfg-qa' })]
    })
    expect(sessionAgentDisplayName(indexOnly, 's1')).toBe('QA Fake Agent')
  })

  it('is undefined when nothing resolves or the config list has not loaded', () => {
    expect(sessionAgentDisplayName(state(), 's1')).toBeUndefined()
    const unloaded = state({
      agentConfigs: [],
      sessionIndex: [mockSessionIndexEntry({ id: 's1', agentConfigId: 'cfg-qa' })]
    })
    expect(sessionAgentDisplayName(unloaded, 's1')).toBeUndefined()
  })
})
