/**
 * Host-side Troupe Connect operations (`connect.*` over `/ws`, falling back to
 * HTTP when the transport has no `callHostWs`). Kept apart from `client.ts`
 * because `device-auth` imports the client, and the transport import here
 * would close a module cycle through `saved-hosts` and `remote-db`.
 */

import type {
  ConnectLinkStatus,
  EnsureGithubRepoReply,
  EnsureGithubRepoRequest,
  GithubReposReply
} from '@shared/types/generated/protocol'
import { getAcpTransport } from '@/lib/acp-transport'
import { getJson, postJsonOnce } from '@/lib/ipc/http'
import { ConnectApiError } from './client'

export async function fetchHostConnectStatus(): Promise<ConnectLinkStatus | null> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    try {
      return await transport.callHostWs<ConnectLinkStatus>('connect.status', {})
    } catch {
      // Fall through to HTTP if applicable
    }
  }
  const res = await getJson<ConnectLinkStatus>('/connect/status')
  return res.success ? res.data : null
}

export async function linkThisHostToConnect(input: {
  sessionToken: string
  connectUrl?: string
  displayName?: string
  e2eeOnly?: boolean
  workspaceRoot?: string
}): Promise<ConnectLinkStatus> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<ConnectLinkStatus>('connect.link', input)
  }
  const res = await postJsonOnce<ConnectLinkStatus>('/connect/link', input)
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'LINK_FAILED')
  return res.data
}

export async function unlinkThisHostFromConnect(): Promise<ConnectLinkStatus> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<ConnectLinkStatus>('connect.unlink', {})
  }
  const res = await postJsonOnce<ConnectLinkStatus>('/connect/unlink', {})
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'UNLINK_FAILED')
  return res.data
}

export async function updateThisHostConnectSettings(input: {
  displayName?: string
  e2eeOnly?: boolean
  workspaceRoot?: string
  connectUrl?: string
}): Promise<ConnectLinkStatus> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<ConnectLinkStatus>('connect.settings', input)
  }
  const res = await postJsonOnce<ConnectLinkStatus>('/connect/settings', input)
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'SETTINGS_FAILED')
  return res.data
}

export async function fetchActiveHostGithubRepos(): Promise<GithubReposReply | null> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    try {
      return await transport.callHostWs<GithubReposReply>('connect.github_repos', {})
    } catch {
      return null
    }
  }
  const res = await postJsonOnce<GithubReposReply>('/github/repos', {})
  return res.success ? res.data : null
}

export async function ensureGithubRepoOnActiveHost(
  request: EnsureGithubRepoRequest
): Promise<EnsureGithubRepoReply> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<EnsureGithubRepoReply>(
      'projects.ensure_repo',
      request as unknown as Record<string, unknown>
    )
  }
  const res = await postJsonOnce<EnsureGithubRepoReply>('/projects/ensure-repo', request)
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'ENSURE_REPO_FAILED')
  return res.data
}
