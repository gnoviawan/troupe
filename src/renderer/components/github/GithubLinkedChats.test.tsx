import { render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import type { ProjectChatLiveState } from '@/components/sidebar/project-chat-row'
import type { GithubChatLink } from '@/stores/github-chat-links-store'
import { GithubLinkedChats } from './GithubLinkedChats'

const liveStates = vi.hoisted(() => new Map<string, ProjectChatLiveState>())

vi.mock('@/components/shell/use-project-chats', () => ({
  useChatLiveState: (sessionId: string) => ({
    liveState: liveStates.get(sessionId) ?? 'idle',
    statusWord: null,
    signals: {}
  })
}))
vi.mock('@/lib/open-agent-chat', () => ({ openAgentChatInOwnProject: vi.fn() }))

const REPO = { host: 'github.com', owner: 'acme', name: 'app' }

function link(sessionId: string, action: GithubChatLink['action'], headSha?: string) {
  return {
    link: {
      sessionId,
      action,
      itemId: 'github.com/acme/app#15',
      item: { repo: REPO, kind: 'pr' as const, number: 15 },
      createdAt: '2026-10-30T10:00:00Z',
      ...(headSha ? { headSha } : {})
    },
    title: `Chat ${sessionId}`
  }
}

describe('GithubLinkedChats', () => {
  it("shows each chat's live state the way its tab does, and nothing when idle", () => {
    liveStates.set('run', 'running').set('ask', 'needs-you').set('done', 'done')
    render(
      <GithubLinkedChats
        chats={[
          link('run', 'start'),
          link('ask', 'ask'),
          link('done', 'fix_ci'),
          link('idle', 'review', 'abcdef1234567')
        ]}
      />
    )
    const rows = screen.getAllByRole('button')
    expect(within(rows[0]).getByText('Running')).toBeInTheDocument()
    expect(within(rows[1]).getByText('Needs you')).toBeInTheDocument()
    expect(within(rows[2]).getByText('New activity')).toBeInTheDocument()
    expect(rows[3].textContent).toBe('Reviewabcdef1Chat idleOpen')
  })

  it('names Start as Start working', () => {
    render(<GithubLinkedChats chats={[link('s', 'start')]} />)
    expect(screen.getByRole('button').textContent).toContain('Start working')
  })
})
