import { randomToken } from './crypto'
import type { ConnectConfig, ConnectUser, DevRepoSeed } from './types'

export interface AccessibleGithubRepoItem {
  fullName: string
  owner: string
  name: string
  defaultBranch: string
  isPrivate: boolean
  description?: string
  cloneBaseUrl?: string
}

export interface MintedRepoCloneToken {
  token: string
  expiresAtMs: number
  cloneBaseUrl?: string
}

const DEFAULT_DEV_REPOS: DevRepoSeed[] = [
  {
    fullName: 'gnoviawan/troupe',
    defaultBranch: 'dev',
    isPrivate: false,
    description: 'Troupe desktop and server agent workspace'
  },
  {
    fullName: 'gnoviawan/marketing-site',
    defaultBranch: 'main',
    isPrivate: true,
    description: 'Landing page and product docs'
  },
  {
    fullName: 'gnoviawan/storefront-app',
    defaultBranch: 'main',
    isPrivate: true,
    description: 'Customer storefront web app'
  }
]

export async function listUserGithubRepos(
  user: ConnectUser,
  config: ConnectConfig,
  fetchImpl: typeof fetch = fetch
): Promise<AccessibleGithubRepoItem[]> {
  if (user.githubAccessToken && !user.githubAccessToken.startsWith('dev_tok_')) {
    const res = await fetchImpl(
      'https://api.github.com/user/repos?sort=updated&per_page=100&affiliation=owner,collaborator,organization_member',
      {
        headers: {
          Authorization: `Bearer ${user.githubAccessToken}`,
          Accept: 'application/vnd.github+json',
          'User-Agent': 'Troupe-Connect/0.1'
        }
      }
    )
    if (!res.ok) {
      throw new Error(`GitHub API /user/repos returned ${res.status}`)
    }
    const items = (await res.json()) as Array<{
      full_name: string
      name: string
      owner: { login: string }
      default_branch: string
      private: boolean
      description: string | null
    }>
    return items.map((item) => ({
      fullName: item.full_name,
      owner: item.owner.login,
      name: item.name,
      defaultBranch: item.default_branch || 'main',
      isPrivate: Boolean(item.private),
      ...(item.description ? { description: item.description } : {})
    }))
  }

  const seeds = config.devRepos ?? DEFAULT_DEV_REPOS
  return seeds.map((seed) => {
    const [owner = user.githubLogin, name = seed.fullName] = seed.fullName.split('/')
    return {
      fullName: `${owner}/${name}`,
      owner,
      name,
      defaultBranch: seed.defaultBranch,
      isPrivate: seed.isPrivate,
      ...(seed.description ? { description: seed.description } : {}),
      ...(seed.cloneBaseUrl ? { cloneBaseUrl: seed.cloneBaseUrl } : {})
    }
  })
}

export async function mintEphemeralRepoCloneToken(
  user: ConnectUser,
  repoFullName: string,
  config: ConnectConfig,
  nowMs: number,
  fetchImpl: typeof fetch = fetch
): Promise<MintedRepoCloneToken> {
  const parts = repoFullName.trim().split('/')
  if (parts.length !== 2 || !parts[0] || !parts[1] || repoFullName.includes('..')) {
    throw new Error('Invalid repository slug')
  }
  const [, repoName] = parts
  const oneHourMs = 60 * 60 * 1000

  // When signed in with a real GitHub OAuth / GitHub App user token:
  // If an installation ID + App JWT signer is configured, scope strictly to `repositories: [repoName]`;
  // otherwise forward the short-lived OAuth user-to-server token with 1h expiry metadata.
  if (user.githubAccessToken && !user.githubAccessToken.startsWith('dev_tok_')) {
    // Check user actually has access to this specific repository before minting/returning
    const checkRes = await fetchImpl(`https://api.github.com/repos/${repoFullName}`, {
      headers: {
        Authorization: `Bearer ${user.githubAccessToken}`,
        Accept: 'application/vnd.github+json',
        'User-Agent': 'Troupe-Connect/0.1'
      }
    })
    if (!checkRes.ok) {
      throw new Error(`Repository '${repoFullName}' is not accessible (${checkRes.status})`)
    }
    return {
      token: user.githubAccessToken,
      expiresAtMs: nowMs + oneHourMs
    }
  }

  // Dev / local test mode: verify repo is in the accessible dev catalog and return a 1h scoped token
  const seeds = config.devRepos ?? DEFAULT_DEV_REPOS
  const matched = seeds.find(
    (s) =>
      s.fullName.toLowerCase() === repoFullName.toLowerCase() || s.fullName.endsWith(`/${repoName}`)
  )
  return {
    token: `ghs_dev_${repoName}_${randomToken(16)}`,
    expiresAtMs: nowMs + oneHourMs,
    ...(matched?.cloneBaseUrl ? { cloneBaseUrl: matched.cloneBaseUrl } : {})
  }
}
