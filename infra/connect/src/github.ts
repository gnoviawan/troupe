import { randomToken, signGithubAppJwt } from './crypto'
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

export class RepoAccessDeniedError extends Error {
  readonly code = 'REPO_ACCESS_DENIED'
  readonly status = 403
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

const MAX_GITHUB_REPO_PAGES = 10

function parseGithubNextLink(linkHeader: string | null): string | null {
  if (!linkHeader) return null
  for (const part of linkHeader.split(',')) {
    const match = part.match(/<([^>]+)>;\s*rel="next"/)
    const candidate = match?.[1]?.trim()
    if (candidate?.startsWith('https://api.github.com/')) {
      return candidate
    }
  }
  return null
}

export async function listUserGithubRepos(
  user: ConnectUser,
  config: ConnectConfig,
  fetchImpl: typeof fetch = fetch
): Promise<AccessibleGithubRepoItem[]> {
  if (user.githubAccessToken && !user.githubAccessToken.startsWith('dev_tok_')) {
    const collected: AccessibleGithubRepoItem[] = []
    const seen = new Set<string>()
    let nextUrl: string | null =
      'https://api.github.com/user/repos?sort=updated&per_page=100&affiliation=owner,collaborator,organization_member'

    for (let page = 0; page < MAX_GITHUB_REPO_PAGES && nextUrl; page++) {
      const res = await fetchImpl(nextUrl, {
        headers: {
          Authorization: `Bearer ${user.githubAccessToken}`,
          Accept: 'application/vnd.github+json',
          'User-Agent': 'Troupe-Connect/0.1'
        }
      })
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
      for (const item of items) {
        const key = item.full_name.toLowerCase()
        if (seen.has(key)) continue
        seen.add(key)
        collected.push({
          fullName: item.full_name,
          owner: item.owner.login,
          name: item.name,
          defaultBranch: item.default_branch || 'main',
          isPrivate: Boolean(item.private),
          ...(item.description ? { description: item.description } : {})
        })
      }
      nextUrl = parseGithubNextLink(res.headers.get('Link'))
    }
    return collected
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
  const trimmed = repoFullName.trim()
  const parts = trimmed.split('/')
  if (parts.length !== 2 || !parts[0] || !parts[1] || trimmed.includes('..')) {
    throw new Error('Invalid repository slug')
  }
  const [owner, repoName] = parts as [string, string]
  const encodedOwner = encodeURIComponent(owner)
  const encodedRepo = encodeURIComponent(repoName)
  const oneHourMs = 60 * 60 * 1000

  // Real GitHub user token: verify user repo + contents read access, then mint a single-repo read-only GitHub App installation token.
  if (user.githubAccessToken && !user.githubAccessToken.startsWith('dev_tok_')) {
    const apiBase = 'https://api.github.com'
    const userHeaders = {
      Authorization: `Bearer ${user.githubAccessToken}`,
      Accept: 'application/vnd.github+json',
      'User-Agent': 'Troupe-Connect/0.1'
    }
    const checkRes = await fetchImpl(`${apiBase}/repos/${encodedOwner}/${encodedRepo}`, {
      headers: userHeaders
    })
    if (!checkRes.ok) {
      throw new RepoAccessDeniedError(
        `Repository '${trimmed}' is not accessible (${checkRes.status})`
      )
    }
    const repoMeta = (await checkRes.json().catch(() => null)) as { size?: unknown } | null

    const contentsRes = await fetchImpl(
      `${apiBase}/repos/${encodedOwner}/${encodedRepo}/contents`,
      { headers: userHeaders }
    )
    if (contentsRes.status !== 200) {
      let isEmptyRepo404 = false
      if (contentsRes.status === 404) {
        const errBody = (await contentsRes.json().catch(() => null)) as {
          message?: unknown
        } | null
        const errMsg = typeof errBody?.message === 'string' ? errBody.message.toLowerCase() : ''
        if (repoMeta?.size === 0 || errMsg.includes('empty')) {
          isEmptyRepo404 = true
        }
      }
      if (!isEmptyRepo404) {
        throw new RepoAccessDeniedError(
          `Repository '${trimmed}' contents read access denied (${contentsRes.status})`
        )
      }
    }

    const appId = config.githubAppId?.trim()
    const appPrivateKeyPem = config.githubAppPrivateKeyPem?.trim()
    if (!appId || !appPrivateKeyPem) {
      throw new Error('GitHub App installation token minting is not configured')
    }

    const appJwt = await signGithubAppJwt(appId, appPrivateKeyPem, nowMs)
    const instRes = await fetchImpl(
      `https://api.github.com/repos/${encodedOwner}/${encodedRepo}/installation`,
      {
        headers: {
          Authorization: `Bearer ${appJwt}`,
          Accept: 'application/vnd.github+json',
          'User-Agent': 'Troupe-Connect/0.1'
        }
      }
    )
    if (!instRes.ok) {
      throw new Error(`GitHub App is not installed on '${trimmed}' (${instRes.status})`)
    }
    const instJson = (await instRes.json().catch(() => null)) as { id?: unknown } | null
    const installationId =
      typeof instJson?.id === 'number' && Number.isInteger(instJson.id) && instJson.id > 0
        ? instJson.id
        : null
    if (!installationId) {
      throw new Error('Invalid GitHub App installation response')
    }

    const tokRes = await fetchImpl(
      `https://api.github.com/app/installations/${installationId}/access_tokens`,
      {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${appJwt}`,
          Accept: 'application/vnd.github+json',
          'Content-Type': 'application/json',
          'User-Agent': 'Troupe-Connect/0.1'
        },
        body: JSON.stringify({
          repositories: [repoName],
          permissions: { contents: 'read' }
        })
      }
    )
    if (!tokRes.ok) {
      throw new Error(`Failed to mint GitHub App installation token (${tokRes.status})`)
    }
    const tokJson = (await tokRes.json().catch(() => null)) as {
      token?: unknown
      expires_at?: unknown
    } | null
    const mintedToken = typeof tokJson?.token === 'string' ? tokJson.token.trim() : ''
    const expiresAtMs =
      typeof tokJson?.expires_at === 'string' ? Date.parse(tokJson.expires_at) : Number.NaN
    if (!mintedToken || !Number.isFinite(expiresAtMs)) {
      throw new Error('Invalid GitHub App installation token response')
    }

    return {
      token: mintedToken,
      expiresAtMs
    }
  }

  // Dev / local test mode: verify exact full owner/repo match in accessible dev catalog
  const seeds = config.devRepos ?? DEFAULT_DEV_REPOS
  const expectedFull = `${owner}/${repoName}`.toLowerCase()
  const matched = seeds.find((s) => {
    const normalized = (s.fullName.includes('/') ? s.fullName : `${user.githubLogin}/${s.fullName}`)
      .trim()
      .toLowerCase()
    return normalized === expectedFull
  })
  if (!matched) {
    throw new Error(`Repository '${trimmed}' is not accessible`)
  }
  return {
    token: `ghs_dev_${repoName}_${randomToken(16)}`,
    expiresAtMs: nowMs + oneHourMs,
    ...(matched.cloneBaseUrl ? { cloneBaseUrl: matched.cloneBaseUrl } : {})
  }
}
