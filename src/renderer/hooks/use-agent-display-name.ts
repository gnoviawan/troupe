import { configIdFromReuseKey } from '@/stores/acp-reuse-keys'
import { type AcpState, useAcpStore } from '@/stores/acp-store'

/**
 * Live `agentId` → configured display name. Consent/auth events carry the
 * live agent id, not the config id, so reverse it through `configToLiveAgent`
 * and look up `agentConfigs` — the same resolution `BrowserAuthDialogHost`
 * inlines for `pendingSignIn`. Returns undefined when the live id is
 * unmapped or the config list hasn't loaded; callers fall back to "the agent".
 */
export function useAgentDisplayName(agentId: string | undefined): string | undefined {
  return useAcpStore((s) => {
    if (!agentId) return undefined
    const reuseKey = Object.keys(s.configToLiveAgent).find(
      (k) => s.configToLiveAgent[k] === agentId
    )
    const configId = reuseKey ? configIdFromReuseKey(reuseKey) : null
    return s.agentConfigs.find((c) => c.id === configId)?.name
  })
}

type AgentNameState = Pick<
  AcpState,
  'sessions' | 'sessionIndex' | 'configToLiveAgent' | 'agentConfigs'
>

/**
 * The configured agent name of a chat. The live agent (`sessions[id].agentId`
 * reversed through `configToLiveAgent`) wins, since it is the agent the chat
 * runs on now. A chat restored after a reload has no live agent until it is
 * resumed, so `configToLiveAgent` has no entry for its `agentId` and the live
 * lookup finds nothing; the persisted session index still names the owning
 * config (`agentConfigId`), so fall back to that. Undefined only when neither
 * resolves or the config list has not loaded.
 */
export function sessionAgentDisplayName(
  state: AgentNameState,
  sessionId: string
): string | undefined {
  const agentId = state.sessions[sessionId]?.agentId
  const reuseKey = agentId
    ? Object.keys(state.configToLiveAgent).find((k) => state.configToLiveAgent[k] === agentId)
    : undefined
  const liveConfigId = reuseKey ? configIdFromReuseKey(reuseKey) : null
  const configId = liveConfigId ?? state.sessionIndex.find((e) => e.id === sessionId)?.agentConfigId
  return configId ? state.agentConfigs.find((c) => c.id === configId)?.name : undefined
}
