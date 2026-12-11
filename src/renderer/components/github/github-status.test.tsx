import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import {
  AVATAR_RETRY_MS,
  avatarRecentlyFailed,
  GithubAvatar,
  githubAvatarUrl,
  githubProfileUrl,
  noteAvatarFailure
} from './github-status'

describe('githubAvatarUrl', () => {
  it('loads a github.com user avatar at twice the drawn size', () => {
    expect(githubAvatarUrl('ana', 'github.com', 20)).toBe(
      'https://avatars.githubusercontent.com/ana?s=40&v=4'
    )
  })

  it("loads nothing for a bot: its login without [bot] is another account's", () => {
    expect(githubAvatarUrl('renovate[bot]', 'github.com', 20)).toBeNull()
  })

  it('sends no Enterprise login to the public avatar CDN', () => {
    expect(githubAvatarUrl('ana', 'git.corp.example', 20)).toBeNull()
  })

  it('loads nothing for an empty (deleted) login', () => {
    expect(githubAvatarUrl('', 'github.com', 20)).toBeNull()
  })
})

describe('githubProfileUrl', () => {
  it('links github.com users and apps', () => {
    expect(githubProfileUrl('ana')).toBe('https://github.com/ana')
    expect(githubProfileUrl('dependabot[bot]')).toBe('https://github.com/apps/dependabot')
  })

  it('links an Enterprise user on their own host, and an Enterprise bot nowhere', () => {
    expect(githubProfileUrl('ana', 'git.corp.example')).toBe('https://git.corp.example/ana')
    expect(githubProfileUrl('ci[bot]', 'git.corp.example')).toBeNull()
  })
})

describe('avatar failure cache', () => {
  it('holds off a failed login, then lets it retry once the entry expires', () => {
    const t0 = 1_000_000
    noteAvatarFailure('offline-user', t0)
    expect(avatarRecentlyFailed('offline-user', t0 + 1)).toBe(true)
    expect(avatarRecentlyFailed('offline-user', t0 + AVATAR_RETRY_MS - 1)).toBe(true)
    expect(avatarRecentlyFailed('offline-user', t0 + AVATAR_RETRY_MS)).toBe(false)
    // Expired entries are dropped, so a later check does not resurrect them.
    expect(avatarRecentlyFailed('offline-user', t0 + 1)).toBe(false)
  })
})

describe('bot flag from the producer', () => {
  it('links a suffix-less bot login to its app page, not a user profile', () => {
    expect(githubProfileUrl('coderabbit', 'github.com', true)).toBe(
      'https://github.com/apps/coderabbit'
    )
    expect(githubProfileUrl('coderabbit', 'github.com', false)).toBe(
      'https://github.com/coderabbit'
    )
  })
})

describe('GithubAvatar', () => {
  it('loads no public avatar for a bot flagged by the producer, even without [bot]', () => {
    const { container } = render(<GithubAvatar login="coderabbit" isBot />)
    expect(container.querySelector('img')).toBeNull()
    expect(container.querySelector('svg')).not.toBeNull()
  })

  it('loads the github.com avatar for a user', () => {
    const { container } = render(<GithubAvatar login="ana" />)
    expect(container.querySelector('img')?.getAttribute('src')).toContain(
      'avatars.githubusercontent.com/ana'
    )
  })
})
