import { renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const { chatOpenAsked, openInOwnProject, openNoProjectChat, openHistorySession } = vi.hoisted(
  () => ({
    chatOpenAsked: vi.fn(),
    openInOwnProject: vi.fn(),
    openNoProjectChat: vi.fn(),
    openHistorySession: vi.fn(async () => undefined)
  })
)

vi.mock('@/lib/chat-open-timing', () => ({ chatOpenAsked }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('@/lib/no-project-chat', () => ({ openNoProjectChat }))
vi.mock('@/lib/open-agent-chat', () => ({ openAgentChatInOwnProject: openInOwnProject }))
vi.mock('@/stores/acp-store', () => ({
  useAcpStore: (select: (state: unknown) => unknown) => select({ openHistorySession })
}))

import type { ProjectChatEntry } from '@/components/sidebar/project-chat-row'
import { useChatCardActions } from './use-chat-card-actions'

describe('useChatCardActions', () => {
  beforeEach(() => vi.clearAllMocks())

  it.each([
    ['quick', true, 0],
    ['project', false, 1]
  ])('times the open of a %s chat', (_kind, quick, projectOpens) => {
    openNoProjectChat.mockReturnValue(quick)
    const { result } = renderHook(() => useChatCardActions())
    result.current.onOpen({ id: 'chat-1' } as ProjectChatEntry)

    expect(chatOpenAsked).toHaveBeenCalledWith('chat-1')
    expect(openInOwnProject).toHaveBeenCalledTimes(projectOpens)
  })
})
